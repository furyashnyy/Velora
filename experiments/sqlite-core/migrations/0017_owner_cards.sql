-- Owner-only read console sessions: not tied to a customer account.
CREATE TABLE owner_sessions(
 token_hash BLOB PRIMARY KEY NOT NULL CHECK(length(token_hash)=32),
 telegram_id INTEGER NOT NULL CHECK(telegram_id>0),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX owner_sessions_expiry ON owner_sessions(expires_at);

-- Card metadata: payment system and its settlement currency.
ALTER TABLE virtual_cards ADD COLUMN network TEXT NOT NULL DEFAULT 'velora';
ALTER TABLE virtual_cards ADD COLUMN currency TEXT NOT NULL DEFAULT 'SIM:VLR';

DROP TRIGGER card_issue_guard;
CREATE TRIGGER card_issue_guard BEFORE INSERT ON virtual_cards BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND owner_id=NEW.owner_id AND book='velora' AND currency=NEW.currency AND kind='deposit') THEN RAISE(ABORT,'account_not_found') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN (SELECT count(*) FROM virtual_cards WHERE owner_id=NEW.owner_id AND status<>'closed')>=5 THEN RAISE(ABORT,'card_limit') END;
 SELECT CASE WHEN NEW.status<>'active' OR NEW.version<>1 OR NEW.expires_at<=NEW.created_at THEN RAISE(ABORT,'invalid_card_status') END;
END;
CREATE INDEX virtual_cards_owner_created ON virtual_cards(owner_id,created_at DESC);
