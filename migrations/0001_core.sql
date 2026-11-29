-- One world, one commercial bank, three fictional currencies. Credit-positive signed postings.
CREATE TABLE currencies (code text PRIMARY KEY CHECK (code ~ '^SIM:[A-Z]{3}$'), name text NOT NULL, decimals smallint NOT NULL DEFAULT 2 CHECK(decimals=2));
CREATE TABLE institutions (id text PRIMARY KEY, name text NOT NULL, kind text NOT NULL CHECK(kind IN ('central_bank','commercial_bank','treasury')), currency text NOT NULL REFERENCES currencies(code));
CREATE TABLE users (id uuid PRIMARY KEY, username text UNIQUE NOT NULL CHECK(username ~ '^[a-z0-9_]{3,32}$'), password_hash text NOT NULL, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE sessions (token_hash bytea PRIMARY KEY, user_id uuid NOT NULL REFERENCES users(id), expires_at timestamptz NOT NULL);
CREATE INDEX sessions_expiry ON sessions(expires_at);
CREATE TABLE accounts (id uuid PRIMARY KEY, book text NOT NULL REFERENCES institutions(id), currency text NOT NULL REFERENCES currencies(code), owner_id uuid REFERENCES users(id), kind text NOT NULL CHECK(kind IN ('deposit','fund','reserve_asset','reserve_liability','equity')), UNIQUE(id,book,currency), UNIQUE(owner_id,book,currency), CHECK ((kind='deposit')=(owner_id IS NOT NULL)));
CREATE TABLE journal (id uuid PRIMARY KEY, book text NOT NULL REFERENCES institutions(id), currency text NOT NULL REFERENCES currencies(code), event_type text NOT NULL CHECK(event_type IN ('genesis','grant','transfer')), correlation uuid NOT NULL, actor uuid REFERENCES users(id), created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(id,book,currency));
CREATE TABLE postings (journal_id uuid NOT NULL, account_id uuid NOT NULL, book text NOT NULL, currency text NOT NULL, amount bigint NOT NULL CHECK(amount<>0 AND amount BETWEEN -1000000000000000 AND 1000000000000000), PRIMARY KEY(journal_id,account_id), FOREIGN KEY(journal_id,book,currency) REFERENCES journal(id,book,currency), FOREIGN KEY(account_id,book,currency) REFERENCES accounts(id,book,currency));
CREATE INDEX postings_account ON postings(account_id);
CREATE TABLE transfers (id uuid PRIMARY KEY, actor uuid NOT NULL REFERENCES users(id), idempotency_key uuid NOT NULL, from_id uuid NOT NULL REFERENCES accounts(id), to_id uuid NOT NULL REFERENCES accounts(id), amount bigint NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000), currency text NOT NULL REFERENCES currencies(code), journal_id uuid UNIQUE NOT NULL REFERENCES journal(id), created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(actor,idempotency_key), CHECK(from_id<>to_id));
CREATE TABLE grants (user_id uuid PRIMARY KEY REFERENCES users(id), journal_id uuid UNIQUE NOT NULL REFERENCES journal(id));
CREATE TABLE settings (key text PRIMARY KEY, value bigint NOT NULL CHECK(value BETWEEN 1 AND 1000000000000));
CREATE TABLE outbox (id uuid PRIMARY KEY, event_type text NOT NULL, payload jsonb NOT NULL, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE auth_attempts (bucket text PRIMARY KEY, window_start timestamptz NOT NULL, attempts integer NOT NULL CHECK(attempts>0));
CREATE VIEW account_balances AS SELECT a.id, a.book, a.currency, a.owner_id, a.kind, COALESCE(sum(p.amount),0)::bigint AS balance FROM accounts a LEFT JOIN postings p ON p.account_id=a.id GROUP BY a.id;
CREATE FUNCTION immutable_ledger() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'immutable ledger'; END $$;
CREATE TRIGGER immutable_journal BEFORE UPDATE OR DELETE ON journal FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE TRIGGER immutable_postings BEFORE UPDATE OR DELETE ON postings FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE FUNCTION check_journal() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE j uuid; total numeric; lines bigint;
BEGIN
 IF TG_TABLE_NAME='journal' THEN j:=NEW.id; ELSE j:=NEW.journal_id; END IF;
 SELECT COALESCE(sum(amount),0),count(*) INTO total,lines FROM postings WHERE journal_id=j;
 IF total<>0 OR lines<>2 THEN RAISE EXCEPTION 'unbalanced journal'; END IF;
 IF EXISTS(SELECT 1 FROM account_balances b JOIN postings p ON p.account_id=b.id WHERE p.journal_id=j AND b.kind IN ('deposit','fund') AND b.balance<0) THEN RAISE EXCEPTION 'negative available balance'; END IF;
 RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER balanced_journal AFTER INSERT ON journal DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_journal();
CREATE CONSTRAINT TRIGGER balanced_postings AFTER INSERT ON postings DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_journal();
-- Runtime writes acquire a transaction-level lock before reading any spendable balance.
-- A narrow two-line journal in this release; future multi-leg settlement will extend it.
CREATE FUNCTION post_pair(j uuid, b text, c text, e text, corr uuid, u uuid, debit uuid, credit uuid, n bigint) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
 IF n<=0 OR debit=credit THEN RAISE EXCEPTION 'invalid posting'; END IF;
 PERFORM pg_advisory_xact_lock(61001);
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(j,b,c,e,corr,u);
 INSERT INTO postings VALUES(j,debit,b,c,-n),(j,credit,b,c,n);
END $$;
