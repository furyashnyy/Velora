#!/usr/bin/env python3
"""Offline operator command; take a consistent SQLite online backup, never overwrite a file."""
import argparse, os, sqlite3, sys
from pathlib import Path

def verify(db):
    if db.execute('PRAGMA integrity_check').fetchall()!=[('ok',)]:raise ValueError('integrity check failed')
    if db.execute('PRAGMA foreign_key_check').fetchone() is not None:raise ValueError('foreign key check failed')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='view' AND name='postings'").fetchone() is None:raise ValueError('not a Velora SQLite database')
    if db.execute('SELECT journal_id FROM postings GROUP BY journal_id,book,currency HAVING sum(amount)<>0 OR count(*)<>2 LIMIT 1').fetchone() is not None:raise ValueError('unbalanced ledger')
    if db.execute("SELECT id FROM account_balances WHERE kind IN ('deposit','fund') AND balance<0 LIMIT 1").fetchone() is not None:raise ValueError('negative spendable balance')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='bank_reserve_accounts'").fetchone():
        if db.execute("SELECT id FROM bank_reserve_report WHERE reserve_minor<0 OR cb_liability_minor<0 OR reserve_minor<>cb_liability_minor LIMIT 1").fetchone():raise ValueError('reserve reconciliation failed')
        if db.execute("SELECT id FROM journal GROUP BY id HAVING count(*)<>1 LIMIT 1").fetchone():raise ValueError('duplicate journal id')
        if db.execute("SELECT n.journal_id FROM personal_posting_notes n WHERE NOT EXISTS(SELECT 1 FROM owned_postings p WHERE p.user_id=n.user_id AND p.journal_id=n.journal_id AND p.account_id=n.account_id) LIMIT 1").fetchone():raise ValueError('orphan posting note')
        card_table=db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='card_transfer_receipts'").fetchone()
        card_absent=" AND NOT EXISTS(SELECT 1 FROM card_transfer_receipts c WHERE c.id=s.id)" if card_table else ""
        if db.execute("SELECT s.id FROM settlement_batches s LEFT JOIN rtgs_transfers t ON t.id=s.id WHERE s.event_type='rtgs' AND t.id IS NULL"+card_absent+" LIMIT 1").fetchone():raise ValueError('orphan RTGS settlement')
        if card_table:
            if db.execute("""SELECT b.id FROM settlement_batches b WHERE b.event_type='transfer' AND NOT EXISTS(SELECT 1 FROM card_transfer_receipts r WHERE r.id=b.id)
                UNION ALL SELECT r.id FROM card_transfer_receipts r JOIN settlement_batches b ON b.id=r.id JOIN accounts f ON f.id=r.from_id JOIN accounts t ON t.id=r.to_id
                WHERE b.actor<>r.actor OR f.owner_id<>r.actor OR t.owner_id=r.actor OR f.currency<>t.currency
                   OR b.event_type<>CASE WHEN f.book=t.book THEN 'transfer' ELSE 'rtgs' END
                   OR json_array_length(b.pairs)<>CASE WHEN f.book=t.book THEN 1 ELSE 3 END
                   OR json_extract(b.pairs,'$[0].debit')<>r.from_id OR json_extract(b.pairs,'$[#-1].credit')<>r.to_id
                   OR EXISTS(SELECT 1 FROM json_each(b.pairs) p WHERE json_extract(p.value,'$.amount')<>r.amount) LIMIT 1""").fetchone():raise ValueError('card transfer ledger mismatch')
            if db.execute("SELECT c.id FROM virtual_cards c LEFT JOIN virtual_card_numbers n ON n.card_id=c.id WHERE n.card_id IS NULL LIMIT 1").fetchone():raise ValueError('missing card number')

    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='companies'").fetchone():
        if db.execute("SELECT c.id FROM companies c LEFT JOIN settlement_batches s ON s.id=c.id AND s.event_type='company_formation' WHERE s.id IS NULL LIMIT 1").fetchone():raise ValueError('unfunded company')
        if db.execute("SELECT s.id FROM settlement_batches s LEFT JOIN company_movements m ON s.id=m.id WHERE s.event_type IN ('company_contribution','company_payment') AND m.id IS NULL LIMIT 1").fetchone():raise ValueError('orphan company movement')
        if db.execute("SELECT c.id FROM virtual_cards c WHERE (SELECT count(*) FROM card_events e WHERE e.card_id=c.id)<>c.version OR NOT EXISTS(SELECT 1 FROM card_events e WHERE e.card_id=c.id AND e.version=c.version AND e.actor=c.owner_id AND e.action=CASE WHEN c.version=1 THEN 'issued' ELSE c.status END) LIMIT 1").fetchone():raise ValueError('card audit mismatch')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='money_requests'").fetchone():
        if db.execute("SELECT r.id FROM money_requests r WHERE (r.status='paid')<>EXISTS(SELECT 1 FROM settlement_batches s WHERE s.id=r.id AND s.event_type='money_request') LIMIT 1").fetchone():raise ValueError('money request settlement mismatch')
        if db.execute("SELECT s.id FROM settlement_batches s LEFT JOIN money_requests r ON r.id=s.id WHERE s.event_type='money_request' AND r.id IS NULL LIMIT 1").fetchone():raise ValueError('orphan request settlement')

    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='view' AND name='control_commission_reconciliation'").fetchone():
        if db.execute("SELECT id FROM control_commission_reconciliation LIMIT 1").fetchone():raise ValueError('commission allocation reconciliation failed')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='view' AND name='control_reconciliation'").fetchone():
        if db.execute("SELECT id FROM control_reconciliation LIMIT 1").fetchone():raise ValueError('control finance reconciliation failed')

    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='payment_intents'").fetchone():
        if db.execute("SELECT m.id FROM merchants m LEFT JOIN settlement_batches s ON s.id=m.id AND s.event_type='merchant_fee' WHERE s.id IS NULL UNION ALL SELECT t.id FROM payment_terminals t LEFT JOIN settlement_batches s ON s.id=t.id AND s.event_type='terminal_fee' WHERE s.id IS NULL LIMIT 1").fetchone():raise ValueError('missing network registration fee')
        if db.execute("SELECT p.id FROM payment_intents p LEFT JOIN payment_actions e ON e.id=p.last_event WHERE e.id IS NULL OR e.payment_id<>p.id OR p.status<>CASE e.action WHEN 'created' THEN 'pending' ELSE e.action END OR NOT EXISTS(SELECT 1 FROM payment_actions c WHERE c.payment_id=p.id AND c.action='created') LIMIT 1").fetchone():raise ValueError('payment state audit mismatch')
        if db.execute("SELECT p.id FROM payment_intents p LEFT JOIN account_balances h ON h.id=p.hold_account WHERE (p.buyer IS NOT NULL)<>EXISTS(SELECT 1 FROM payment_actions e WHERE e.payment_id=p.id AND e.action='authorized' AND e.actor=p.buyer AND e.card_id=p.card_id AND e.id=p.hold_account AND e.expected_amount=p.amount) OR (p.hold_account IS NOT NULL AND (h.id IS NULL OR h.balance<>CASE WHEN p.status='authorized' THEN p.amount ELSE 0 END)) LIMIT 1").fetchone():raise ValueError('payment reserve mismatch')
        if db.execute("SELECT e.id FROM payment_actions e JOIN payment_intents p ON p.id=e.payment_id LEFT JOIN settlement_batches s ON s.id=e.id WHERE (s.id IS NOT NULL)<>(e.action IN ('authorized','captured','refunded') OR (e.action IN ('cancelled','expired') AND p.hold_account IS NOT NULL)) OR (s.id IS NOT NULL AND s.event_type<>CASE e.action WHEN 'authorized' THEN 'payment_hold' WHEN 'captured' THEN 'payment_capture' WHEN 'refunded' THEN 'payment_refund' ELSE 'payment_release' END) LIMIT 1").fetchone():raise ValueError('payment event settlement mismatch')
        if db.execute("SELECT s.id FROM settlement_batches s LEFT JOIN payment_actions e ON e.id=s.id WHERE s.event_type IN ('payment_hold','payment_capture','payment_release','payment_refund') AND e.id IS NULL LIMIT 1").fetchone():raise ValueError('orphan payment settlement')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='atm_moves'").fetchone():
        if db.execute("SELECT m.id FROM atm_moves m LEFT JOIN settlement_batches s ON s.id=m.id AND s.event_type='atm_'||m.direction WHERE s.id IS NULL UNION ALL SELECT s.id FROM settlement_batches s LEFT JOIN atm_moves m ON m.id=s.id WHERE s.event_type IN ('atm_withdraw','atm_deposit') AND m.id IS NULL LIMIT 1").fetchone():raise ValueError('ATM settlement mismatch')
        if db.execute("SELECT id FROM atm_stock WHERE stock<0 OR stock>capacity LIMIT 1").fetchone():raise ValueError('ATM stock mismatch')
        if db.execute("SELECT w.user_id FROM atm_wallets w JOIN account_balances a ON a.id=w.account_id WHERE a.balance<>COALESCE((SELECT sum(CASE direction WHEN 'withdraw' THEN amount ELSE -amount END) FROM atm_moves WHERE actor=w.user_id),0) LIMIT 1").fetchone():raise ValueError('ATM wallet mismatch')

    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='economy_legs'").fetchone():
        if db.execute("SELECT e.operation FROM economy_expected e LEFT JOIN economy_legs l ON l.operation=e.operation AND l.event_type=e.event_type AND l.actor=e.actor AND l.debit=e.debit AND l.credit=e.credit AND l.amount=e.amount WHERE l.id IS NULL UNION ALL SELECT l.operation FROM economy_legs l LEFT JOIN economy_expected e ON l.operation=e.operation AND l.event_type=e.event_type AND l.actor=e.actor AND l.debit=e.debit AND l.credit=e.credit AND l.amount=e.amount WHERE e.operation IS NULL LIMIT 1").fetchone():raise ValueError('economy expected leg mismatch')
        if db.execute("SELECT l.id FROM economy_legs l LEFT JOIN settlement_batches s ON s.id=l.id AND s.event_type=l.event_type AND s.actor=l.actor WHERE s.id IS NULL OR json_array_length(s.pairs)<>1 OR json_extract(s.pairs,'$[0].id')<>l.id OR json_extract(s.pairs,'$[0].debit')<>l.debit OR json_extract(s.pairs,'$[0].credit')<>l.credit OR json_extract(s.pairs,'$[0].amount')<>l.amount LIMIT 1").fetchone():raise ValueError('economy ledger mismatch')
        if db.execute("SELECT s.id FROM settlement_batches s LEFT JOIN economy_legs l ON l.id=s.id WHERE s.event_type IN ('daily_grant','savings_open','savings_interest_hold','savings_close','savings_interest','savings_interest_release','loan_issue','loan_principal','loan_interest','shop_purchase','cashback','job_hold','job_pay','job_release','insurance_premium','insurance_hold','insurance_payout','insurance_release') AND l.id IS NULL LIMIT 1").fetchone():raise ValueError('orphan economy settlement')
        if db.execute("SELECT c.id FROM retail_state c JOIN account_balances a ON a.id=c.position LEFT JOIN account_balances h ON h.id=c.interest_hold WHERE a.balance<>CASE WHEN c.kind='loan' THEN -c.principal_left ELSE c.principal_left END OR (c.kind='saving' AND h.balance<>c.interest_left) LIMIT 1").fetchone():raise ValueError('retail position mismatch')
        if db.execute("SELECT j.id FROM job_state j JOIN account_balances a ON a.id=j.hold WHERE a.balance<>CASE WHEN j.status IN ('open','accepted','submitted') THEN j.reward ELSE 0 END LIMIT 1").fetchone():raise ValueError('job reserve mismatch')
        if db.execute("SELECT p.id FROM protection_state p JOIN account_balances a ON a.id=p.hold WHERE a.balance<>CASE WHEN p.status='active' THEN p.coverage ELSE 0 END LIMIT 1").fetchone():raise ValueError('protection reserve mismatch')
        if db.execute("SELECT l.account_id FROM loan_assets l LEFT JOIN retail_contracts c ON c.position=l.account_id AND c.kind='loan' WHERE c.id IS NULL LIMIT 1").fetchone():raise ValueError('orphan loan position')

    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='bank_journal_links'").fetchone():
        if db.execute("SELECT l.id FROM bank_journal_links l LEFT JOIN settlement_batches s ON s.id=l.id AND s.event_type=l.event_type WHERE s.id IS NULL LIMIT 1").fetchone():raise ValueError('missing bank settlement')
        if db.execute("SELECT a.id FROM bank_applications a JOIN account_balances c ON c.id=a.capital_account JOIN account_balances d ON d.id=a.collateral_account WHERE c.balance<>CASE WHEN a.status='under_review' THEN a.capital ELSE 0 END OR d.balance<>CASE WHEN a.status IN ('under_review','active') THEN a.collateral ELSE 0 END OR (SELECT count(*) FROM bank_journal_links WHERE application=a.id)<>CASE a.status WHEN 'under_review' THEN 3 WHEN 'active' THEN 4 ELSE 5 END OR (a.status='under_review')<>NOT EXISTS(SELECT 1 FROM bank_decisions WHERE application_id=a.id) LIMIT 1").fetchone():raise ValueError('bank escrow or decision mismatch')
        if db.execute("SELECT q.id FROM cb_proposals q JOIN cb_decisions d ON d.proposal=q.id LEFT JOIN settlement_batches s ON s.id=q.id WHERE q.kind IN ('issue','withdraw') AND ((d.decision='approve')<>(s.id IS NOT NULL) OR (s.id IS NOT NULL AND s.event_type<>'cb_'||q.kind)) LIMIT 1").fetchone():raise ValueError('central bank decision settlement mismatch')
        if db.execute("SELECT p.cb FROM cb_policy p LEFT JOIN cb_policy_history h ON h.cb=p.cb AND h.version=p.version WHERE h.cb IS NULL OR h.key_bps<>p.key_bps OR h.deposit_bps<>p.deposit_bps OR h.lending_bps<>p.lending_bps OR h.reserve_bps<>p.reserve_bps LIMIT 1").fetchone():raise ValueError('central bank history mismatch')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='share_issuers'").fetchone():
        if db.execute("SELECT i.company FROM share_issuers i WHERE i.supply<>COALESCE((SELECT sum(units) FROM share_holdings WHERE company=i.company),0) OR NOT EXISTS(SELECT 1 FROM settlement_batches WHERE id=i.operation AND event_type='share_listing_fee') LIMIT 1").fetchone():raise ValueError('share issuance mismatch')
        if db.execute("SELECT company FROM share_available WHERE available<0 LIMIT 1").fetchone():raise ValueError('share reservation mismatch')
        if db.execute("SELECT o.id FROM share_offers o WHERE o.remaining<>o.quantity-COALESCE((SELECT sum(quantity) FROM share_trades WHERE offer=o.id),0) LIMIT 1").fetchone():raise ValueError('share fill mismatch')
        if db.execute("SELECT t.id FROM share_trades t LEFT JOIN settlement_batches s ON s.id=t.id AND s.event_type='share_'||t.kind WHERE s.id IS NULL OR json_extract(s.pairs,'$[0].amount')<>t.total LIMIT 1").fetchone():raise ValueError('share trade settlement mismatch')
        if db.execute("SELECT d.id FROM share_distributions d WHERE d.total<>COALESCE((SELECT sum(amount) FROM share_distribution_lines WHERE distribution=d.id),0) OR EXISTS(SELECT 1 FROM share_distribution_lines l LEFT JOIN settlement_batches s ON s.id=l.journal_id AND s.event_type='share_distribution' WHERE l.distribution=d.id AND (s.id IS NULL OR l.amount<>d.per_unit*l.units OR json_extract(s.pairs,'$[0].amount')<>l.amount)) LIMIT 1").fetchone():raise ValueError('share distribution mismatch')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='fx_reserves'").fetchone():
        if db.execute("SELECT r.currency FROM fx_reserves r JOIN account_balances a ON a.id=r.asset JOIN account_balances l ON l.id=r.liability WHERE a.balance+l.balance<>0 OR a.balance>0 OR l.balance<0 LIMIT 1").fetchone():raise ValueError('foreign reserve mismatch')
        if db.execute("SELECT o.id FROM fx_orders o JOIN fx_markets m ON m.id=o.market JOIN account_balances a ON a.id=o.hold WHERE a.balance<>CASE WHEN o.status='open' THEN o.remaining*CASE o.side WHEN 'buy' THEN o.price ELSE m.lot_minor END ELSE 0 END OR o.remaining<>o.lots-COALESCE((SELECT sum(lots) FROM fx_trades WHERE maker=o.id OR taker=o.id),0) LIMIT 1").fetchone():raise ValueError('FX hold or fill mismatch')
        if db.execute("SELECT t.id FROM fx_trades t LEFT JOIN settlement_batches s ON s.id=t.id AND s.event_type='fx_trade' JOIN fx_markets m ON m.id=t.market WHERE s.id IS NULL OR json_extract(s.pairs,'$[0].amount')<>t.lots*m.lot_minor OR json_extract(s.pairs,'$[1].amount')<>t.lots*t.price LIMIT 1").fetchone():raise ValueError('FX trade settlement mismatch')

def backup(source,destination):
    source=Path(source).resolve(strict=True);destination=Path(destination)
    if not source.is_file() or source==destination.resolve():raise ValueError('invalid source or destination')
    # Only create a fresh, private file; do not overwrite database or backups.
    fd=os.open(destination,os.O_CREAT|os.O_EXCL|os.O_WRONLY,0o600);os.close(fd)
    try:
        src=sqlite3.connect(source.as_uri()+'?mode=ro',uri=True,timeout=5)
        try:
            dst=sqlite3.connect(destination,timeout=5)
            try:
                src.backup(dst,pages=128,sleep=0.05);verify(dst)
                dst.execute('PRAGMA journal_mode=DELETE')
            finally:dst.close()
        finally:src.close()
        with destination.open('rb') as f:os.fsync(f.fileno())
    except BaseException:
        destination.unlink(missing_ok=True);raise

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('source',type=Path);p.add_argument('destination',type=Path);a=p.parse_args()
    try:backup(a.source,a.destination)
    except (OSError,ValueError,sqlite3.Error):print('FAIL: SQLite backup could not be created or verified',file=sys.stderr);return 1
    print('PASS: consistent SQLite backup; integrity, foreign keys and ledger verified');return 0
if __name__=='__main__':sys.exit(main())
