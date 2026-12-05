-- After email verification, permit only a short-lived, hashed, session-bound setup proof.
CREATE TABLE initial_password_proofs (
 token_hash BLOB PRIMARY KEY NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
 proof_hash BLOB NOT NULL CHECK(length(proof_hash)=32),
 expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX initial_password_proofs_expiry ON initial_password_proofs(expires_at);
