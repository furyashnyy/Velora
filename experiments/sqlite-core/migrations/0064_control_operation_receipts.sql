-- Operation replay and mutation/audit share one write transaction. No personal
-- record data, auth secrets, or step-up credentials belong in response_json.
CREATE TABLE control_operation_receipts(
  actor_id TEXT NOT NULL REFERENCES users(id),
  idem TEXT NOT NULL CHECK(length(idem)=36),
  section TEXT NOT NULL CHECK(length(section) BETWEEN 1 AND 64),
  resource_id TEXT NOT NULL CHECK(length(resource_id) BETWEEN 1 AND 128),
  action TEXT NOT NULL CHECK(length(action) BETWEEN 1 AND 64),
  request_hash BLOB NOT NULL CHECK(length(request_hash)=32),
  response_json TEXT NOT NULL CHECK(length(response_json)<=8192 AND json_valid(response_json)),
  committed_at INTEGER NOT NULL DEFAULT (unixepoch()),
  PRIMARY KEY(actor_id,idem)
) STRICT;

CREATE TRIGGER control_operation_receipts_no_update
BEFORE UPDATE ON control_operation_receipts BEGIN
  SELECT RAISE(ABORT,'immutable control operation');
END;

CREATE TRIGGER control_operation_receipts_no_delete
BEFORE DELETE ON control_operation_receipts BEGIN
  SELECT RAISE(ABORT,'immutable control operation');
END;
