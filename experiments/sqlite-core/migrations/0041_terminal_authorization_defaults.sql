-- Optional merchant-owned estimated amount. This never updates existing invoices.
CREATE TABLE terminal_authorization_defaults (
  terminal_id TEXT PRIMARY KEY NOT NULL REFERENCES payment_terminals(id),
  amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000)
) STRICT;
