-- Webhook delivery metadata is separate from the immutable payment ledger.
CREATE TABLE pay_webhook_targets (
 terminal_id TEXT PRIMARY KEY NOT NULL,
 version TEXT,
 return_url TEXT,
 CHECK(version IS NOT NULL OR return_url IS NOT NULL)
) STRICT;
CREATE TABLE pay_checkout_returns (
 payment_id TEXT PRIMARY KEY NOT NULL REFERENCES payment_intents(id),
 return_url TEXT NOT NULL
) STRICT;
CREATE TABLE pay_webhook_events (
 id TEXT PRIMARY KEY NOT NULL REFERENCES payment_actions(id),
 terminal_id TEXT NOT NULL,
 version TEXT NOT NULL,
 payload TEXT NOT NULL CHECK(json_valid(payload)),
 created_at INTEGER NOT NULL,
 attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 12),
 next_attempt_at INTEGER NOT NULL DEFAULT(unixepoch()),
 lease_until INTEGER NOT NULL DEFAULT 0,
 delivered_at INTEGER
) STRICT;
CREATE INDEX pay_webhook_due ON pay_webhook_events(terminal_id,version,next_attempt_at,created_at) WHERE delivered_at IS NULL AND attempts<12;
CREATE TRIGGER pay_webhook_enqueue AFTER INSERT ON payment_actions BEGIN
 INSERT INTO pay_checkout_returns(payment_id,return_url)
 SELECT NEW.payment_id,t.return_url FROM payment_intents p
 JOIN pay_webhook_targets t ON t.terminal_id=p.terminal_id
 WHERE p.id=NEW.payment_id AND NEW.action='created' AND t.return_url IS NOT NULL;
 INSERT INTO pay_webhook_events(id,terminal_id,version,payload,created_at)
 SELECT NEW.id,p.terminal_id,t.version,json_object(
 'id',NEW.id,'type','payment.'||NEW.action,'created_at',NEW.created_at,
 'data',json_object('id',p.id,'terminal_id',p.terminal_id,'amount_minor',CAST(p.amount AS TEXT),
 'currency','SIM:VLR','status',CASE WHEN NEW.action='created' THEN 'pending' ELSE NEW.action END)),NEW.created_at
 FROM payment_intents p JOIN pay_webhook_targets t ON t.terminal_id=p.terminal_id
 WHERE p.id=NEW.payment_id AND t.version IS NOT NULL;
END;
