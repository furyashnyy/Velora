-- A public QR identifies reusable, fixed-price terms, not an account/card or
-- an already authorized invoice. A signed-in payer opens their own intent.
CREATE TABLE control_fast_pay_links_store (
    id TEXT PRIMARY KEY NOT NULL,
    terminal_id TEXT NOT NULL REFERENCES payment_terminals(id),
    actor TEXT NOT NULL REFERENCES users(id),
    create_idem TEXT NOT NULL,
    amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
    description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 120),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    expires_at INTEGER NOT NULL CHECK(expires_at-created_at BETWEEN 60 AND 2678400),
    UNIQUE(actor,create_idem)
) STRICT;
CREATE INDEX control_fast_pay_links_terminal ON control_fast_pay_links_store(terminal_id,expires_at);
CREATE TABLE control_fast_pay_link_revocations (
    link_id TEXT PRIMARY KEY NOT NULL REFERENCES control_fast_pay_links_store(id),
    actor TEXT NOT NULL REFERENCES users(id),
    revoked_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE TABLE control_fast_pay_link_intents (
    payment_id TEXT PRIMARY KEY NOT NULL REFERENCES payment_intents(id),
    link_id TEXT NOT NULL REFERENCES control_fast_pay_links_store(id),
    payer TEXT NOT NULL REFERENCES users(id),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX control_fast_pay_link_intents_payer ON control_fast_pay_link_intents(link_id,payer,created_at DESC);
CREATE TABLE control_fast_pay_link_requests (
    link_id TEXT NOT NULL REFERENCES control_fast_pay_links_store(id),
    payer TEXT NOT NULL REFERENCES users(id),
    idem TEXT NOT NULL,
    payment_id TEXT NOT NULL REFERENCES control_fast_pay_link_intents(payment_id),
    PRIMARY KEY(link_id,payer,idem)
) STRICT;
CREATE VIEW control_fast_pay_links AS
    SELECT l.id,l.terminal_id,c.name AS merchant,t.name AS terminal,l.description,
       'SIM:VLR' AS currency,CAST(l.amount AS TEXT) AS amount_minor,l.created_at,l.expires_at,r.revoked_at,
       CASE WHEN r.link_id IS NOT NULL THEN 'revoked' WHEN l.expires_at<=unixepoch() THEN 'expired'
          WHEN u.deleted_at IS NOT NULL OR u.deletion_requested_at IS NOT NULL
             OR EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)
             OR NOT EXISTS(SELECT 1 FROM institution_licenses WHERE
                     institution_id='velora' AND kind='acquiring' AND status='active') THEN 'unavailable'
          ELSE 'active' END AS status,
       '/pay/fast/'||l.id AS public_path,'/api/v1/pay/fast/'||l.id||'/qr.svg' AS qr_path
    FROM control_fast_pay_links_store l JOIN payment_terminals t ON t.id=l.terminal_id
    JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id
    JOIN users u ON u.id=c.founder LEFT JOIN control_fast_pay_link_revocations r ON r.link_id=l.id;

CREATE TRIGGER control_fast_pay_link_scope BEFORE INSERT ON control_fast_pay_link_intents BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM payment_intents p JOIN control_fast_pay_links l ON l.id=NEW.link_id
    WHERE p.id=NEW.payment_id AND p.status='pending' AND l.status='active'
      AND p.terminal_id=l.terminal_id AND p.amount=CAST(l.amount_minor AS INTEGER)
      AND p.description=l.description
  ) THEN RAISE(ABORT,'invalid static link intent') END;
END;
CREATE TRIGGER control_fast_pay_link_request_scope BEFORE INSERT ON control_fast_pay_link_requests BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM control_fast_pay_link_intents i WHERE i.payment_id=NEW.payment_id
      AND i.link_id=NEW.link_id AND i.payer=NEW.payer
  ) THEN RAISE(ABORT,'invalid static link request') END;
END;
CREATE TRIGGER control_fast_pay_link_authorize BEFORE INSERT ON payment_actions
WHEN NEW.action='authorized' AND EXISTS(SELECT 1 FROM control_fast_pay_link_intents i WHERE i.payment_id=NEW.payment_id)
BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM control_fast_pay_link_intents i JOIN control_fast_pay_links l ON l.id=i.link_id
    WHERE i.payment_id=NEW.payment_id AND i.payer=NEW.actor AND l.status='active'
  ) THEN RAISE(ABORT,'static link unavailable') END;
END;
CREATE TRIGGER control_fast_pay_links_store_no_update BEFORE UPDATE ON control_fast_pay_links_store
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
CREATE TRIGGER control_fast_pay_links_store_no_delete BEFORE DELETE ON control_fast_pay_links_store
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
CREATE TRIGGER control_fast_pay_link_revocations_no_update BEFORE UPDATE ON control_fast_pay_link_revocations
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
CREATE TRIGGER control_fast_pay_link_revocations_no_delete BEFORE DELETE ON control_fast_pay_link_revocations
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
CREATE TRIGGER control_fast_pay_link_intents_no_update BEFORE UPDATE ON control_fast_pay_link_intents
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
CREATE TRIGGER control_fast_pay_link_intents_no_delete BEFORE DELETE ON control_fast_pay_link_intents
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
CREATE TRIGGER control_fast_pay_link_requests_no_update BEFORE UPDATE ON control_fast_pay_link_requests
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
CREATE TRIGGER control_fast_pay_link_requests_no_delete BEFORE DELETE ON control_fast_pay_link_requests
BEGIN SELECT RAISE(ABORT,'immutable Fast Pay link record'); END;
