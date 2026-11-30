-- Device keys are terminal-scoped, not bank session tokens. Revocation is permanent.
CREATE TABLE terminal_credentials(id TEXT PRIMARY KEY NOT NULL,terminal_id TEXT NOT NULL REFERENCES payment_terminals(id),token_hash BLOB NOT NULL UNIQUE CHECK(length(token_hash)=32),issued_by TEXT NOT NULL REFERENCES users(id),issued_at INTEGER NOT NULL DEFAULT(unixepoch()),expires_at INTEGER NOT NULL DEFAULT(unixepoch()+2592000),revoked_at INTEGER,CHECK(expires_at=issued_at+2592000),CHECK(revoked_at IS NULL OR revoked_at>=issued_at)) STRICT;
CREATE UNIQUE INDEX terminal_one_credential ON terminal_credentials(terminal_id) WHERE revoked_at IS NULL;
CREATE TABLE terminal_device_events(id TEXT PRIMARY KEY NOT NULL,credential_id TEXT NOT NULL REFERENCES terminal_credentials(id),action TEXT NOT NULL CHECK(action IN ('issued','revoked','created','capture','cancel')),payment_id TEXT REFERENCES payment_intents(id),created_at INTEGER NOT NULL DEFAULT(unixepoch()),CHECK((action IN ('issued','revoked'))=(payment_id IS NULL))) STRICT;
CREATE TRIGGER terminal_credential_insert BEFORE INSERT ON terminal_credentials BEGIN
 SELECT CASE WHEN NEW.revoked_at IS NOT NULL OR NOT EXISTS(SELECT 1 FROM payment_terminals t JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id WHERE t.id=NEW.terminal_id AND c.founder=NEW.issued_by) THEN RAISE(ABORT,'invalid terminal credential') END;
END;
CREATE TRIGGER terminal_credential_update BEFORE UPDATE ON terminal_credentials BEGIN
 SELECT CASE WHEN OLD.revoked_at IS NOT NULL OR NEW.revoked_at IS NULL OR NEW.id<>OLD.id OR NEW.terminal_id<>OLD.terminal_id OR NEW.token_hash<>OLD.token_hash OR NEW.issued_by<>OLD.issued_by OR NEW.issued_at<>OLD.issued_at OR NEW.expires_at<>OLD.expires_at THEN RAISE(ABORT,'immutable terminal credential') END;
END;
CREATE TRIGGER terminal_credential_delete BEFORE DELETE ON terminal_credentials BEGIN SELECT RAISE(ABORT,'immutable terminal credential'); END;
CREATE TRIGGER terminal_device_event_validate BEFORE INSERT ON terminal_device_events BEGIN
 SELECT CASE WHEN NEW.payment_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM terminal_credentials k JOIN payment_intents p ON p.terminal_id=k.terminal_id JOIN payment_actions a ON a.payment_id=p.id WHERE k.id=NEW.credential_id AND p.id=NEW.payment_id AND k.revoked_at IS NULL AND k.expires_at>unixepoch() AND a.action=CASE NEW.action WHEN 'created' THEN 'created' WHEN 'capture' THEN 'captured' ELSE 'cancelled' END AND a.actor=k.issued_by) THEN RAISE(ABORT,'device event scope mismatch') END;
END;
CREATE UNIQUE INDEX terminal_device_audit_once ON terminal_device_events(credential_id,action,COALESCE(payment_id,''));
CREATE TRIGGER terminal_device_event_update BEFORE UPDATE ON terminal_device_events BEGIN SELECT RAISE(ABORT,'immutable device event'); END;
CREATE TRIGGER terminal_device_event_delete BEFORE DELETE ON terminal_device_events BEGIN SELECT RAISE(ABORT,'immutable device event'); END;
-- ATM: only internal vouchers, never physical cash. Stock follows the original capacity model.
INSERT INTO settlement_types VALUES('atm_withdraw'),('atm_deposit');
CREATE TABLE atm_machines(id TEXT PRIMARY KEY NOT NULL,label TEXT NOT NULL,capacity INTEGER NOT NULL CHECK(capacity>0),daily_limit INTEGER NOT NULL CHECK(daily_limit>0),active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1))) STRICT;
INSERT INTO atm_machines VALUES('velora-demo','Velora ATM · демонстрационный',5000000,100000,1);
CREATE TABLE atm_wallets(user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),account_id TEXT NOT NULL UNIQUE REFERENCES accounts(id)) STRICT;
CREATE TABLE atm_moves(id TEXT PRIMARY KEY NOT NULL,actor TEXT NOT NULL REFERENCES users(id),idem TEXT NOT NULL,machine TEXT NOT NULL REFERENCES atm_machines(id),direction TEXT NOT NULL CHECK(direction IN ('withdraw','deposit')),amount INTEGER NOT NULL CHECK(amount BETWEEN 100 AND 100000000 AND amount%100=0),day TEXT NOT NULL DEFAULT(date('now')),created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(actor,idem)) STRICT;
CREATE INDEX atm_moves_actor_time ON atm_moves(actor,created_at DESC);
CREATE INDEX atm_moves_machine ON atm_moves(machine);
CREATE INDEX atm_moves_daily ON atm_moves(actor,day) WHERE direction='withdraw';
CREATE VIEW atm_stock AS SELECT a.*,capacity-COALESCE((SELECT sum(CASE direction WHEN 'withdraw' THEN amount ELSE -amount END) FROM atm_moves WHERE machine=a.id),0) AS stock FROM atm_machines a;
CREATE TRIGGER atm_wallet_validate BEFORE INSERT ON atm_wallets BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND book='velora' AND currency='SIM:VLR' AND kind='fund' AND owner_id IS NULL) OR EXISTS(SELECT 1 FROM companies WHERE account_id=NEW.account_id) OR EXISTS(SELECT 1 FROM payment_intents WHERE hold_account=NEW.account_id) OR EXISTS(SELECT 1 FROM postings WHERE account_id=NEW.account_id) OR NEW.account_id IN ('00000000-0000-4000-8000-000000000004','00000000-0000-4000-8000-000000000005') THEN RAISE(ABORT,'invalid cash wallet') END;
END;
CREATE TRIGGER atm_wallet_update BEFORE UPDATE ON atm_wallets BEGIN SELECT RAISE(ABORT,'immutable cash wallet'); END;
CREATE TRIGGER atm_wallet_delete BEFORE DELETE ON atm_wallets BEGIN SELECT RAISE(ABORT,'immutable cash wallet'); END;
CREATE TRIGGER atm_move_validate BEFORE INSERT ON atm_moves BEGIN
 SELECT CASE WHEN NEW.day<>date('now') OR date(NEW.created_at,'unixepoch') IS NOT NEW.day OR NOT EXISTS(SELECT 1 FROM atm_stock WHERE id=NEW.machine AND active=1) THEN RAISE(ABORT,'atm_unavailable') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM atm_wallets w JOIN accounts a ON a.owner_id=w.user_id AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR' WHERE w.user_id=NEW.actor) THEN RAISE(ABORT,'account_not_found') END;
 SELECT CASE WHEN NEW.direction='withdraw' AND NEW.amount>(SELECT stock FROM atm_stock WHERE id=NEW.machine) THEN RAISE(ABORT,'atm_stock') END;
 SELECT CASE WHEN NEW.direction='withdraw' AND NEW.amount>(SELECT daily_limit FROM atm_machines WHERE id=NEW.machine)-COALESCE((SELECT sum(amount) FROM atm_moves WHERE actor=NEW.actor AND direction='withdraw' AND day=NEW.day),0) THEN RAISE(ABORT,'atm_daily_limit') END;
 SELECT CASE WHEN NEW.direction='deposit' AND NEW.amount>(SELECT capacity-stock FROM atm_stock WHERE id=NEW.machine) THEN RAISE(ABORT,'atm_capacity') END;
END;
CREATE TRIGGER atm_move_apply AFTER INSERT ON atm_moves BEGIN
 INSERT INTO settlement_batches(id,event_type,actor,pairs) SELECT NEW.id,'atm_'||NEW.direction,NEW.actor,json_array(json_object('id',NEW.id,'book','velora','currency','SIM:VLR','debit',CASE NEW.direction WHEN 'withdraw' THEN a.id ELSE w.account_id END,'credit',CASE NEW.direction WHEN 'withdraw' THEN w.account_id ELSE a.id END,'amount',NEW.amount)) FROM atm_wallets w JOIN accounts a ON a.owner_id=w.user_id AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR' WHERE w.user_id=NEW.actor;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'atm_'||NEW.direction,json_object('id',NEW.id,'amount_minor',CAST(NEW.amount AS TEXT),'machine',NEW.machine));
END;
CREATE TRIGGER atm_settlement_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('atm_withdraw','atm_deposit') BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM atm_moves m JOIN atm_wallets w ON w.user_id=m.actor JOIN accounts a ON a.owner_id=m.actor AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR' WHERE m.id=NEW.id AND NEW.actor=m.actor AND NEW.event_type='atm_'||m.direction AND json_array_length(NEW.pairs)=1 AND json_extract(NEW.pairs,'$[0].id')=NEW.id AND json_extract(NEW.pairs,'$[0].debit')=CASE m.direction WHEN 'withdraw' THEN a.id ELSE w.account_id END AND json_extract(NEW.pairs,'$[0].credit')=CASE m.direction WHEN 'withdraw' THEN w.account_id ELSE a.id END AND json_extract(NEW.pairs,'$[0].amount')=m.amount) THEN RAISE(ABORT,'invalid ATM settlement') END;
END;
CREATE TRIGGER atm_move_update BEFORE UPDATE ON atm_moves BEGIN SELECT RAISE(ABORT,'immutable ATM move'); END;
CREATE TRIGGER atm_move_delete BEFORE DELETE ON atm_moves BEGIN SELECT RAISE(ABORT,'immutable ATM move'); END;
