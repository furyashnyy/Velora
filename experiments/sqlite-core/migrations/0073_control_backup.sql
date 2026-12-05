-- Strict metadata only. The directory is configured outside SQLite; no path is stored.
CREATE TABLE control_backups (
 id TEXT PRIMARY KEY NOT NULL,
 requested_by TEXT NOT NULL REFERENCES users(id),
 directory_id TEXT NOT NULL CHECK(length(directory_id) BETWEEN 3 AND 48),
 file_id TEXT CHECK(length(file_id) BETWEEN 3 AND 48),
 state TEXT NOT NULL DEFAULT 'queued' CHECK(state IN ('queued','running','ready','failed','expired','retired','unmanaged')),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch()),
 finished_at INTEGER,
 bytes INTEGER CHECK(bytes IS NULL OR bytes>=0),
 error_class TEXT CHECK(error_class IS NULL OR error_class IN ('storage_unavailable','snapshot_failed','interrupted','storage_changed','retention_unavailable')),
 CHECK((state IN ('queued','running'))=(finished_at IS NULL)),
 CHECK(state<>'ready' OR (file_id IS NOT NULL AND bytes IS NOT NULL AND error_class IS NULL))
) STRICT;
CREATE UNIQUE INDEX control_backup_one_active ON control_backups((1)) WHERE state IN ('queued','running');
CREATE INDEX control_backup_retention_candidates ON control_backups(directory_id,finished_at DESC,id) WHERE state='ready';
CREATE INDEX control_backup_rate ON control_backups(created_at DESC);
