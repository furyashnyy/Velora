-- Synthetic 17-digit card numbers. They do not pass Luhn and are never real PANs.
CREATE TABLE virtual_card_numbers(
 card_id TEXT PRIMARY KEY NOT NULL REFERENCES virtual_cards(id),
 number TEXT UNIQUE NOT NULL CHECK(length(number)=17 AND substr(number,1,1)='0' AND number NOT GLOB '*[^0-9]*')
) STRICT;
-- A view allows backfill and issuance to share exactly the same number generator.
-- materialization evaluates random() once for each generated number.
CREATE VIEW new_virtual_card_number AS
 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<16),
 base(s) AS MATERIALIZED (SELECT printf('0%015d',(random()&9223372036854775807)%1000000000000000))
 SELECT s||((15-sum(CASE WHEN i%2=0 THEN 2*d-9*(d>4) ELSE d END)%10)%10) AS number
 FROM (SELECT i,s,CAST(substr(s,i,1) AS INTEGER) d FROM n CROSS JOIN base);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<16),
 base(card_id,s) AS MATERIALIZED (SELECT id,printf('0%015d',(random()&9223372036854775807)%1000000000000000) FROM virtual_cards)
INSERT INTO virtual_card_numbers(card_id,number)
 SELECT card_id, s||((15-sum(CASE WHEN i%2=0 THEN 2*d-9*(d>4) ELSE d END)%10)%10) FROM
 (SELECT card_id,i,s,CAST(substr(s,i,1) AS INTEGER) d FROM base CROSS JOIN n) GROUP BY card_id,s;
CREATE TRIGGER virtual_card_number_on_issue AFTER INSERT ON virtual_cards BEGIN
 INSERT INTO virtual_card_numbers(card_id,number) SELECT NEW.id, number FROM new_virtual_card_number;
END;
CREATE TRIGGER virtual_card_number_no_update BEFORE UPDATE ON virtual_card_numbers BEGIN SELECT RAISE(ABORT,'immutable synthetic card number'); END;
CREATE TRIGGER virtual_card_number_no_delete BEFORE DELETE ON virtual_card_numbers BEGIN SELECT RAISE(ABORT,'immutable synthetic card number'); END;
-- Velora's licensed card network can issue a card on a VLR deposit in a reserve-backed
-- licensed simulated bank. Non-VLR cards are still backed by Velora's FX wallets.
DROP TRIGGER card_issue_guard;
CREATE TRIGGER card_issue_guard BEFORE INSERT ON virtual_cards BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM accounts a JOIN institutions i ON i.id=a.book JOIN institution_licenses d ON d.institution_id=i.id AND d.kind='deposit' AND d.status='active'
  WHERE a.id=NEW.account_id AND a.owner_id=NEW.owner_id AND a.currency=NEW.currency AND a.kind='deposit'
    AND ((a.book='velora' AND (NEW.network,NEW.currency) IN (('velora','SIM:VLR'),('nova','SIM:NVA'),('elion','SIM:ELN')))
    OR (NEW.network='velora' AND NEW.currency='SIM:VLR' AND i.kind='commercial_bank' AND EXISTS(SELECT 1 FROM bank_reserve_accounts r WHERE r.bank_id=i.id)))) THEN RAISE(ABORT,'account_not_found') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN (SELECT count(*) FROM virtual_cards WHERE owner_id=NEW.owner_id AND status<>'closed')>=5 THEN RAISE(ABORT,'card_limit') END;
 SELECT CASE WHEN NEW.status<>'active' OR NEW.version<>1 OR NEW.expires_at<=NEW.created_at THEN RAISE(ABORT,'invalid_card_status') END;
END;
-- One Velora VLR card can additionally receive in the owner's other existing
-- Velora deposits. Routing is same-currency only; no implicit FX or account opening.
CREATE TABLE virtual_multicurrency_cards(
 card_id TEXT PRIMARY KEY NOT NULL REFERENCES virtual_cards(id)
) STRICT;
CREATE TRIGGER virtual_multicurrency_card_guard BEFORE INSERT ON virtual_multicurrency_cards BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM virtual_cards c JOIN accounts a ON a.id=c.account_id
  WHERE c.id=NEW.card_id AND c.network='velora' AND c.currency='SIM:VLR' AND a.book='velora')
  THEN RAISE(ABORT,'invalid multicurrency card') END;
END;
CREATE TRIGGER virtual_multicurrency_card_no_update BEFORE UPDATE ON virtual_multicurrency_cards BEGIN SELECT RAISE(ABORT,'immutable multicurrency card'); END;
CREATE TRIGGER virtual_multicurrency_card_no_delete BEFORE DELETE ON virtual_multicurrency_cards BEGIN SELECT RAISE(ABORT,'immutable multicurrency card'); END;
CREATE TABLE card_transfer_quotes(
 id TEXT PRIMARY KEY NOT NULL,
 actor TEXT NOT NULL REFERENCES users(id),
 group_id TEXT NOT NULL,
 from_id TEXT NOT NULL REFERENCES accounts(id),
 route_card TEXT NOT NULL REFERENCES virtual_cards(id),
 destination_card TEXT NOT NULL REFERENCES virtual_cards(id),
 destination_account TEXT NOT NULL REFERENCES accounts(id),
 amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
 expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX card_transfer_quote_group ON card_transfer_quotes(group_id);
CREATE INDEX card_transfer_quote_expiry ON card_transfer_quotes(expires_at);
CREATE TABLE card_transfer_receipts(
 id TEXT PRIMARY KEY NOT NULL REFERENCES settlement_batches(id),
 actor TEXT NOT NULL REFERENCES users(id),
 idem TEXT NOT NULL,
 quote_id TEXT UNIQUE NOT NULL,
 from_id TEXT NOT NULL REFERENCES accounts(id),
 to_id TEXT NOT NULL REFERENCES accounts(id),
 amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
 UNIQUE(actor,idem), CHECK(from_id<>to_id)
) STRICT;
CREATE TRIGGER card_transfer_receipt_guard BEFORE INSERT ON card_transfer_receipts BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM settlement_batches b JOIN accounts f ON f.id=NEW.from_id JOIN accounts t ON t.id=NEW.to_id
    WHERE b.id=NEW.id AND b.actor=NEW.actor AND f.owner_id=NEW.actor AND t.owner_id<>NEW.actor
    AND f.kind='deposit' AND t.kind='deposit' AND f.currency=t.currency
    AND b.event_type=CASE WHEN f.book=t.book THEN 'transfer' ELSE 'rtgs' END
    AND json_array_length(b.pairs)=CASE WHEN f.book=t.book THEN 1 ELSE 3 END
    AND json_extract(b.pairs,'$[0].debit')=NEW.from_id AND json_extract(b.pairs,'$[#-1].credit')=NEW.to_id
    AND NOT EXISTS(SELECT 1 FROM json_each(b.pairs) p WHERE json_extract(p.value,'$.amount')<>NEW.amount))
 THEN RAISE(ABORT,'invalid card transfer receipt') END;
END;
CREATE TRIGGER card_transfer_receipt_no_update BEFORE UPDATE ON card_transfer_receipts BEGIN SELECT RAISE(ABORT,'immutable transfer receipt'); END;
CREATE TRIGGER card_transfer_receipt_no_delete BEFORE DELETE ON card_transfer_receipts BEGIN SELECT RAISE(ABORT,'immutable transfer receipt'); END;
INSERT INTO settlement_types VALUES('transfer');
