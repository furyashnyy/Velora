-- Account deletion: a seven-day frozen hold before anonymization.
ALTER TABLE users ADD COLUMN deletion_requested_at INTEGER;
ALTER TABLE users ADD COLUMN deletion_due_at INTEGER;
ALTER TABLE users ADD COLUMN deleted_at INTEGER;
CREATE INDEX users_deletion_due ON users(deletion_due_at) WHERE deletion_due_at IS NOT NULL;
