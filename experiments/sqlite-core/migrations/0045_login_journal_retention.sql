-- Expire sessions by time or explicit revocation, never by a new login.
DROP TRIGGER session_cap;
CREATE TRIGGER session_expiry_cleanup BEFORE INSERT ON sessions BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+2592000 THEN RAISE(ABORT,'invalid session lifetime') END;
 DELETE FROM sessions WHERE user_id=NEW.user_id AND expires_at<=unixepoch();
END;
DROP TRIGGER mini_session_cap;
CREATE TRIGGER mini_session_expiry_cleanup BEFORE INSERT ON mini_sessions BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+2592000 THEN RAISE(ABORT,'invalid mini lifetime') END;
 DELETE FROM mini_sessions WHERE user_id=NEW.user_id AND expires_at<=unixepoch();
END;

-- Prune successful sign-ins only, never active sessions or other audit rows.
CREATE INDEX session_login_order ON session_events(user_id,created_at DESC,seq DESC) WHERE kind='login';
DELETE FROM session_events WHERE seq IN (
 SELECT seq FROM (SELECT seq,row_number() OVER (PARTITION BY user_id ORDER BY created_at DESC,seq DESC) AS position
  FROM session_events WHERE kind='login') WHERE position>100
);
CREATE TRIGGER session_login_retention AFTER INSERT ON session_events WHEN NEW.kind='login' BEGIN
 DELETE FROM session_events WHERE seq IN (
  SELECT seq FROM session_events WHERE user_id=NEW.user_id AND kind='login'
  ORDER BY created_at DESC,seq DESC LIMIT -1 OFFSET 100
 );
END;
