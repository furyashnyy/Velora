-- Optional card-authorization policy for each simulated issuing bank.
CREATE TABLE issuer_authorization_settings (
 bank_id TEXT PRIMARY KEY NOT NULL REFERENCES institutions(id),
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
 hold_seconds INTEGER NOT NULL CHECK(hold_seconds BETWEEN 60 AND 3600 AND hold_seconds%60=0),
 version INTEGER NOT NULL CHECK(version BETWEEN 1 AND 1000000000),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;

CREATE TABLE issuer_authorization_setting_events (
 bank_id TEXT NOT NULL REFERENCES issuer_authorization_settings(bank_id),
 version INTEGER NOT NULL CHECK(version>0),
 actor TEXT REFERENCES users(id),
 telegram_owner INTEGER CHECK(telegram_owner>0),
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
 hold_seconds INTEGER NOT NULL CHECK(hold_seconds BETWEEN 60 AND 3600 AND hold_seconds%60=0),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK((actor IS NOT NULL)<>(telegram_owner IS NOT NULL)),
 PRIMARY KEY(bank_id,version)
) STRICT;

CREATE TRIGGER issuer_authorization_setting_events_no_update
 BEFORE UPDATE ON issuer_authorization_setting_events BEGIN SELECT RAISE(ABORT,'immutable authorization settings event'); END;
CREATE TRIGGER issuer_authorization_setting_events_no_delete
 BEFORE DELETE ON issuer_authorization_setting_events BEGIN SELECT RAISE(ABORT,'immutable authorization settings event'); END;
