-- A shop controls new estimated authorizations without rewriting any existing invoice.
CREATE TABLE merchant_authorization_settings (
  merchant_id TEXT PRIMARY KEY NOT NULL REFERENCES merchants(id),
  enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
  amount_minor INTEGER CHECK(amount_minor BETWEEN 1 AND 1000000000000),
  version INTEGER NOT NULL CHECK(version >= 1),
  updated_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;

CREATE TABLE merchant_authorization_events (
  merchant_id TEXT NOT NULL REFERENCES merchants(id),
  version INTEGER NOT NULL CHECK(version >= 1),
  actor TEXT NOT NULL REFERENCES users(id),
  enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
  amount_minor INTEGER CHECK(amount_minor BETWEEN 1 AND 1000000000000),
  created_at INTEGER NOT NULL DEFAULT(unixepoch()),
  PRIMARY KEY (merchant_id, version)
) STRICT;

CREATE TRIGGER merchant_authorization_events_no_update
BEFORE UPDATE ON merchant_authorization_events
BEGIN
  SELECT RAISE(ABORT,'immutable merchant authorization event');
END;
CREATE TRIGGER merchant_authorization_events_no_delete
BEFORE DELETE ON merchant_authorization_events
BEGIN
  SELECT RAISE(ABORT,'immutable merchant authorization event');
END;

CREATE TRIGGER merchant_authorization_new_invoice
BEFORE INSERT ON payment_intents
WHEN NEW.card_authorization=1 AND EXISTS (
  SELECT 1 FROM payment_terminals t
  JOIN merchant_authorization_settings s ON s.merchant_id=t.merchant_id
  WHERE t.id=NEW.terminal_id AND s.enabled=0
)
BEGIN
  SELECT RAISE(ABORT,'merchant_card_authorization_disabled');
END;
