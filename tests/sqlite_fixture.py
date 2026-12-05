"""Trusted, test-only SQLite fixtures. No production database or general SQL endpoint."""
import uuid, contextlib, hashlib, importlib.util, os, re, secrets, sqlite3, time
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]

def target():
    raw=os.environ.get('VELORA_DISPOSABLE_SQLITE','')
    nonce=os.environ.get('VELORA_DISPOSABLE_NONCE','')
    if not raw or not re.fullmatch(r'[0-9a-f]{64}',nonce):raise RuntimeError('disposable runner required')
    path=Path(raw)
    if not path.is_absolute() or path.name!='test.sqlite3' or not path.parent.name.startswith('velora-sqlite-qa-') or path.is_symlink() or path.parent.is_symlink():raise RuntimeError('invalid fixture path')
    marker=path.parent/'.disposable'
    if marker.is_symlink() or not marker.is_file() or marker.read_text()!=nonce or not path.is_file():raise RuntimeError('missing disposable marker')
    if os.environ.get('SQLITE_PATH')!=str(path) or os.environ.get('APP_ENV')!='development':raise RuntimeError('fixture environment mismatch')
    if os.name=='posix' and (path.parent.stat().st_mode&0o077 or path.stat().st_mode&0o077):raise RuntimeError('fixture directory/file must be private')
    return path

@contextlib.contextmanager
def connect(write=False):
    db=sqlite3.connect(target().as_uri()+'?mode='+('rw' if write else 'ro'),uri=True,timeout=10)
    try:
        db.execute('PRAGMA foreign_keys=ON');db.execute('PRAGMA recursive_triggers=ON')
        db.execute('BEGIN IMMEDIATE' if write else 'BEGIN')
        yield db
        db.commit()
    except BaseException:
        db.rollback();raise
    finally:db.close()

def role(table,*names):
    if table not in ('regulator_members','support_agents') or not names:raise ValueError('invalid fixture role')
    with connect(True) as db:
        for name in names:
            if db.execute(f'INSERT INTO {table}(user_id) SELECT id FROM users WHERE username=?',(name,)).rowcount!=1:raise RuntimeError('user missing')

def cb_role(cb,role,*names):
    if role not in ('proposer','reviewer'):raise ValueError('invalid role')
    with connect(True) as db:
        for name in names:
            if db.execute('INSERT INTO cb_members(cb,user_id,role) SELECT ?,id,? FROM users WHERE username=?',(cb,role,name)).rowcount!=1:raise RuntimeError('user missing')

def reduced_tariff():
    with connect(True) as db:
        for k,v in [('bank_fee_minor',1000),('bank_capital_minor',2000),('bank_collateral_minor',3000)]:
            if db.execute('UPDATE settings SET value=? WHERE key=?',(v,k)).rowcount!=1:raise RuntimeError('missing tariff')
        db.execute("UPDATE settings SET value=value+1 WHERE key='bank_tariff_version'")

def update_one(q,params):
    with connect(True) as db:
        if db.execute(q,params).rowcount!=1:raise RuntimeError('fixture row missing')

def clock_fixture(db,trigger,statement,params):
    # Only for isolated test data: temporarily remove the immutable time guard
    # within the same writer transaction and restore its exact SQL before commit.
    if trigger not in ('money_request_change_guard','protection_policies_no_update'):raise ValueError('invalid clock guard')
    sql=db.execute("SELECT sql FROM sqlite_schema WHERE type='trigger' AND name=?",(trigger,)).fetchone()
    if sql is None:raise RuntimeError('missing clock guard')
    db.execute('DROP TRIGGER '+trigger)
    if db.execute(statement,params).rowcount!=1:raise RuntimeError('clock fixture row missing')
    db.execute(sql[0])

def expire_request(id):
    with connect(True) as db:clock_fixture(db,'money_request_change_guard',"UPDATE money_requests SET created_at=unixepoch()-604801,expires_at=unixepoch()-1 WHERE id=? AND status='pending'",(id,))
def expire_policy(id):
    with connect(True) as db:
        clock_fixture(db,'protection_policies_no_update','UPDATE protection_policies SET opened_at=opened_at-(expires_at+claim_seconds-unixepoch()+1),expires_at=unixepoch()-claim_seconds-1 WHERE id=?',(id,))
        db.execute("UPDATE maintenance_schedules SET next_run_at=unixepoch()-1 WHERE name='protection'")
def age_login(name):update_one('UPDATE auth_attempts SET window_start=unixepoch()-120 WHERE bucket=?',('login:'+name,))
def expire_link(name):update_one('UPDATE telegram_challenges SET expires_at=unixepoch()-1 WHERE user_id=(SELECT id FROM users WHERE username=?)',(name,))
def claim_link(code,tid):
    with connect(True) as db:return db.execute((ROOT/'experiments/sqlite-core/queries/telegram_claim.sql').read_text(),(tid,hashlib.sha256(code.encode()).digest())).rowcount==1
def link(name,tid):update_one('INSERT INTO telegram_links(user_id,telegram_id) SELECT id,? FROM users WHERE username=?',(tid,name))
def seed_mini(name,token):
    with connect(True) as db:
        u=db.execute('SELECT id FROM users WHERE username=?',(name,)).fetchone()[0]
        db.execute('INSERT INTO mini_consents(user_id) VALUES(?) ON CONFLICT DO NOTHING',(u,))
        db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+900)',(hashlib.sha256(token.encode()).digest(),u))
def mini_count(name):
    with connect() as db:return db.execute('SELECT count(*) FROM mini_sessions WHERE user_id=(SELECT id FROM users WHERE username=?)',(name,)).fetchone()[0]
def balance(id):
    with connect() as db:return db.execute('SELECT balance FROM account_balances WHERE id=?',(id,)).fetchone()[0]
def ledger():
    spec=importlib.util.spec_from_file_location('fixture_backup',ROOT/'scripts/sqlite-backup.py');m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
    with connect() as db:m.verify(db)
def payment_runs():
    with connect() as db:return db.execute("SELECT count(*) FROM maintenance_runs WHERE name='payments' AND outcome='ok'").fetchone()[0]
def schedule_payments():
    with connect(True) as db:
        before=db.execute("SELECT count(*) FROM maintenance_runs WHERE name='payments' AND outcome='ok'").fetchone()[0]
        db.execute('UPDATE maintenance_schedules SET next_run_at=unixepoch()+3600')
        db.execute("UPDATE maintenance_schedules SET next_run_at=unixepoch()-1,failures=0 WHERE name='payments'")
        return before
def payment_cooldown():
    with connect() as db:return db.execute("SELECT next_run_at>unixepoch() FROM maintenance_schedules WHERE name='payments'").fetchone()[0]==1
def wait_for(predicate,seconds=30):
    until=time.monotonic()+seconds
    while time.monotonic()<until:
        if predicate():return
        time.sleep(.15)
    raise AssertionError('condition timeout')

def legacy_shop_receipt(account, product, quantity=1):
    """Seed an existing demo receipt using the original atomic journal triggers."""
    with connect(True) as db:
        label, version, price = db.execute(
            'SELECT label,version,price FROM shop_products WHERE id=?', (product,)
        ).fetchone()
        receipt = str(uuid.uuid4())
        changed = db.execute(
            'INSERT INTO shop_purchases(id,actor,idem,product,product_label,version,quantity,unit_price,source) '
            "SELECT ?,owner_id,?,?,?,?,?,?,id FROM accounts WHERE id=? AND kind='deposit'",
            (receipt, str(uuid.uuid4()), product, label, version, quantity, price, account)
        ).rowcount
        if changed != 1:
            raise RuntimeError('fixture deposit missing')
        return receipt, version, price

def legacy_purchase_policy(receipt):
    """Seed an existing demo policy using the original premium/hold triggers."""
    with connect(True) as db:
        src, owner, ver, premium, coverage, days = db.execute(
            'SELECT s.source,q.owner_id,q.term_version,q.premium,q.coverage,q.days '
            'FROM protection_quotes q JOIN shop_purchases s ON s.id=q.purchase WHERE q.purchase=?', (receipt,)
        ).fetchone()
        policy, hold = (str(uuid.uuid4()) for _ in range(2))
        db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')", (hold,))
        db.execute(
            "INSERT INTO protection_policies(id,owner_id,purchase,hold,source,term_version,premium,coverage,opened_at,expires_at,claim_seconds) "
            "VALUES(?,?,?,?,?,?,?,?,unixepoch(),unixepoch()+?*86400,(SELECT value FROM settings WHERE key='protection_claim_seconds'))",
            (policy,owner,receipt,hold,src,ver,premium,coverage,days),
        )
        return policy, ver, premium, coverage
