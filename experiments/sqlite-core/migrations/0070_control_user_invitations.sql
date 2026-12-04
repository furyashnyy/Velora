-- Invite a mailbox to use the normal, OTP-verified bank registration process.
-- No activation credentials, raw addresses, passwords or codes live in this table.
CREATE TABLE control_user_invitations (
 id TEXT PRIMARY KEY NOT NULL,
 email_hash BLOB NOT NULL CHECK(length(email_hash)=32),
 email_label TEXT NOT NULL CHECK(length(email_label) BETWEEN 6 AND 257),
 created_by TEXT NOT NULL,
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 expires_at INTEGER NOT NULL CHECK(expires_at>created_at AND expires_at<=created_at+259200),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','accepted','expired')),
 completed_at INTEGER,
 accepted_user_id TEXT,
 CHECK((status='pending' AND completed_at IS NULL AND accepted_user_id IS NULL)
    OR (status='expired' AND completed_at IS NOT NULL AND accepted_user_id IS NULL)
    OR (status='accepted' AND completed_at IS NOT NULL AND accepted_user_id IS NOT NULL
       AND completed_at<expires_at))
) STRICT;
CREATE UNIQUE INDEX control_user_invitations_pending_email ON control_user_invitations(email_hash)
 WHERE status='pending';
CREATE INDEX control_user_invitations_created ON control_user_invitations(created_at DESC,id DESC);
CREATE INDEX control_user_invitations_creator ON control_user_invitations(created_by,created_at DESC);
