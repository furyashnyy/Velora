//! Email-first authentication: registration, verification, login and reset.
use super::*;
use crate::auth;
use serde_json::{Value,json};

const CODE_TTL: i64 = 900;

pub fn normalize_email(s: &str) -> Option<String> {
    let e = s.trim().to_ascii_lowercase();
    if e.len() < 6 || e.len() > 254 || !e.is_ascii() { return None; }
    let (local, domain) = e.split_once('@')?;
    if local.is_empty() || local.len() > 64 || domain.len() < 4 || !domain.contains('.') { return None; }
    if domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") { return None; }
    if local.starts_with('.')||local.ends_with('.')||local.contains("..")||!local.bytes().all(|b|b.is_ascii_alphanumeric()||b".!#$%&'*+-=?^_`{|}~".contains(&b)){return None;}
    if !domain.split('.').all(|label|!label.is_empty()&&label.len()<=63&&!label.starts_with('-')&&!label.ends_with('-')&&label.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')){return None;}
    Some(e)
}

/// Mailbox-bound invitation lookup only. This digest is not a credential and
/// never authorizes registration, login or verification.
pub fn invitation_email_hash(email:&str) -> Option<Vec<u8>> {
    let address=normalize_email(email)?;
    Some(auth::digest(&format!("velora:control-invitation:v1:{address}")))
}

fn code_hash(email: &str, purpose: &str, code: &str) -> Vec<u8> {
    auth::digest(&format!("velora:email:{purpose}:{email}:{code}"))
}

fn fresh_code() -> String {
    let n = u32::from_le_bytes(auth::random::<4>()) % 1_000_000;
    format!("{n:06}")
}

async fn issue_code(pool: &SqlitePool, email: &str, purpose: &str) -> Result<String> {
    let code = fresh_code();
    let id = id();
    let mut tx = writer(pool).await?;
    let recent:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM email_codes WHERE email=? AND purpose=? AND created_at>unixepoch()-60)").bind(email).bind(purpose).fetch_one(&mut *tx).await?;
    if recent!=0{return Err(Error::RateLimited);}
    sqlx::query("DELETE FROM email_codes WHERE email=? AND purpose=?").bind(email).bind(purpose).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM email_codes WHERE expires_at<=unixepoch()").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO email_codes(id,email,purpose,code_hash,expires_at) VALUES(?,?,?,?,unixepoch()+?)")
        .bind(&id).bind(email).bind(purpose).bind(code_hash(email, purpose, &code)).bind(CODE_TTL)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(code)
}

async fn consume_code(tx: &mut Transaction<'_,Sqlite>, email: &str, purpose: &str, code: &str) -> Result<bool> {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) { return Err(Error::Invalid); }
    let row: Option<(String, Vec<u8>, i64)> = sqlx::query_as("SELECT id,code_hash,attempts FROM email_codes WHERE email=? AND purpose=? AND expires_at>unixepoch() ORDER BY created_at DESC LIMIT 1")
        .bind(email).bind(purpose).fetch_optional(&mut **tx).await?;
    let (id, hash, attempts) = row.ok_or(Error::Invalid)?;
    if attempts >= 5 { return Err(Error::RateLimited); }
    if hash != code_hash(email, purpose, code) {
        sqlx::query("UPDATE email_codes SET attempts=attempts+1 WHERE id=?").bind(&id).execute(&mut **tx).await?;
        return Ok(false);
    }
    sqlx::query("DELETE FROM email_codes WHERE id=?").bind(&id).execute(&mut **tx).await?;
    Ok(true)
}

fn username_base(email: &str) -> String {
    let local = email.split('@').next().unwrap_or("user");
    let clean: String = local.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    let base = if clean.len() >= 3 { clean } else { format!("user{clean}") };
    base.chars().take(24).collect()
}

/// Create an unverified account and return the public payload plus the
/// verification code. The caller delivers the code over SMTP.
pub async fn register(pool: &SqlitePool, email: &str, password: String) -> Result<(Value, String)> {
    let email = normalize_email(email).ok_or(Error::Invalid)?;
    if password.len() < 12 || password.len() > 128 { return Err(Error::Invalid); }
    auth::rate(pool, "email:register:global", 20).await?;
    auth::rate(pool,&format!("email:register:{email}"),5).await?;
    let existing:Option<(String,i64,i64)>=sqlx::query_as("SELECT id,email_verified,telegram_only FROM users WHERE email=? AND deleted_at IS NULL").bind(&email).fetch_optional(pool).await?;
    if let Some((uid,verified,telegram_only))=existing {
        if verified!=0||telegram_only!=0||auth::password_for(pool,&uid,password.clone()).await.is_err(){return Err(Error::EmailUnavailable);}
        let code=issue_code(pool,&email,"verify").await?;
        return Ok((json!({"verification_required":true,"email":email,"expires_in":CODE_TTL}),code));
    }
    let hash = auth::hash_password(password).await?;
    let base = username_base(&email);
    let mut created = None;
    let mut tx=writer(pool).await?;
    let taken:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email=?)").bind(&email).fetch_one(&mut *tx).await?;
    if taken!=0{return Err(Error::EmailUnavailable);}
    for attempt in 0..6 {
        let candidate = if attempt == 0 { base.clone() } else { format!("{}_{}", base, attempt) };
        let placeholder = auth::hex(&auth::random::<32>());
        match super::register_in_tx(&mut tx, &candidate, &hash, &auth::digest(&placeholder)).await {
            Ok(r) => { created = Some(r.user_id); break; }
            Err(Error::UsernameUnavailable) => continue,
            Err(e) => return Err(e),
        }
    }
    let uid = created.ok_or(Error::UsernameUnavailable)?;
    if sqlx::query("UPDATE users SET email=? WHERE id=? AND email IS NULL").bind(&email).bind(&uid).execute(&mut *tx).await?.rows_affected() != 1 {
        return Err(Error::Duplicate);
    }
    sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(&uid).execute(&mut *tx).await?;
    tx.commit().await?;
    let code = issue_code(pool, &email, "verify").await?;
    Ok((json!({"verification_required": true, "email": email, "expires_in": CODE_TTL}), code))
}

pub async fn verify(pool: &SqlitePool, email: &str, code: &str) -> Result<Value> {
    let email = normalize_email(email).ok_or(Error::Invalid)?;
    auth::rate(pool, &format!("email:verify:{email}"), 10).await?;
    let token = auth::hex(&auth::random::<32>());
    let mut tx = writer(pool).await?;
    let uid: String = sqlx::query_scalar("SELECT id FROM users WHERE email=? AND deleted_at IS NULL AND telegram_only=0 AND email_verified=0").bind(&email).fetch_optional(&mut *tx).await?.ok_or(Error::Invalid)?;
    if !consume_code(&mut tx,&email,"verify",code).await?{tx.commit().await?;return Err(Error::Invalid);}
    let reverify:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM admin_email_reverify WHERE user_id=? AND email=?)").bind(&uid).bind(&email).fetch_one(&mut *tx).await?;
    sqlx::query("UPDATE users SET email_verified=1 WHERE id=?").bind(&uid).execute(&mut *tx).await?;
    if reverify!=0{tx.commit().await?;return Ok(json!({"verified":true,"login_required":true}));}
    let invite_hash=invitation_email_hash(&email).ok_or(Error::Invalid)?;
    sqlx::query("UPDATE control_user_invitations SET status='accepted',completed_at=unixepoch(),accepted_user_id=?
        WHERE email_hash=? AND status='pending' AND expires_at>unixepoch()")
        .bind(&uid).bind(invite_hash).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+?)").bind(auth::digest(&token)).bind(&uid).bind(auth::web_session_ttl()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"token": token, "expires_in": auth::web_session_ttl()}))
}

pub async fn login(pool: &SqlitePool, key: Option<&[u8; 32]>, email: &str, password: String, proof: Option<&str>) -> Result<Value> {
    let email = normalize_email(email).ok_or(Error::Unauthorized)?;
    auth::rate(pool, "login-global", 120).await?;
    auth::rate(pool, &format!("email:login:{email}"), 8).await?;
    let row: Option<(String, String)> = sqlx::query_as("SELECT id,password_hash FROM users WHERE email=? AND deleted_at IS NULL AND email_verified=1 AND telegram_only=0").bind(&email).fetch_optional(pool).await?;
    let (uid, _) = row.ok_or(Error::Unauthorized)?;
    let hash = auth::password_for(pool, &uid, password).await?;
    let token = auth::hex(&auth::random::<32>());
    let mut tx = writer(pool).await?;
    auth::password_still(&mut tx, &uid, &hash).await?;
    let still:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND email=? AND email_verified=1)").bind(&uid).bind(&email).fetch_one(&mut *tx).await?;
    if still==0{return Err(Error::Unauthorized);}
    auth::consume(&mut tx, &uid, key, proof).await?;
    sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+?)").bind(auth::digest(&token)).bind(&uid).bind(auth::web_session_ttl()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"token": token, "expires_in": auth::web_session_ttl()}))
}

/// Return a reset code when the address belongs to an account. Callers must
/// answer the same way for unknown addresses to avoid account enumeration.
pub async fn forgot(pool: &SqlitePool, email: &str) -> Result<Option<String>> {
    let email = normalize_email(email).ok_or(Error::Invalid)?;
    auth::rate(pool, &format!("email:forgot:{email}"), 5).await?;
    let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email=? AND deleted_at IS NULL AND email_verified=1 AND telegram_only=0").bind(&email).fetch_one(pool).await?;
    if exists == 0 { return Ok(None); }
    Ok(Some(issue_code(pool, &email, "reset").await?))
}

pub async fn reset(pool: &SqlitePool, email: &str, code: &str, password: String) -> Result<()> {
    let email = normalize_email(email).ok_or(Error::Invalid)?;
    if password.len() < 12 || password.len() > 128 { return Err(Error::Invalid); }
    auth::rate(pool, &format!("email:reset:{email}"), 5).await?;
    let hash = auth::hash_password(password).await?;
    let mut tx = writer(pool).await?;
    let uid: String = sqlx::query_scalar("SELECT id FROM users WHERE email=? AND deleted_at IS NULL AND email_verified=1 AND telegram_only=0").bind(&email).fetch_optional(&mut *tx).await?.ok_or(Error::Invalid)?;
    if !consume_code(&mut tx,&email,"reset",code).await?{tx.commit().await?;return Err(Error::Invalid);}
    if sqlx::query("UPDATE users SET password_hash=? WHERE id=? AND email=? AND email_verified=1 AND telegram_only=0 AND deleted_at IS NULL").bind(hash).bind(&uid).bind(&email).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::Invalid);}
    sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(&uid).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM email_codes WHERE email=?").bind(&email).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod control_invitation_test {
    use super::*;

    #[tokio::test]
    async fn invitations_are_only_consumed_when_the_matching_mailbox_verifies() {
        let dir = std::env::temp_dir().join(format!("velora-control-invite-{}", id()));
        std::fs::create_dir(&dir).unwrap();
        let db=open(&dir.join("test.sqlite")).await.unwrap();
        for (row,email,age,ends) in [("active","first@example.test",1,3600),("late","late@example.test",90,-1)] {
            sqlx::query("INSERT INTO control_user_invitations(id,email_hash,email_label,created_by,created_at,expires_at)
                VALUES(?,?,?,'synthetic-owner',unixepoch()-?,unixepoch()+?)")
                .bind(row).bind(invitation_email_hash(email).unwrap()).bind("x***@example.test")
                .bind(age).bind(ends).execute(&db).await.unwrap();
        }
        let pass="synthetic-invite-password";
        let (_,code)=register(&db,"Other@Example.Test",pass.into()).await.unwrap();
        verify(&db,"other@example.test",&code).await.unwrap();
        let (_,code)=register(&db,"First@Example.Test",pass.into()).await.unwrap();
        let wrong=if code=="000000" {"000001"} else {"000000"};
        assert!(verify(&db,"first@example.test",wrong).await.is_err());
        let initial:String=sqlx::query_scalar("SELECT status FROM control_user_invitations WHERE id='active'")
            .fetch_one(&db).await.unwrap();
        assert_eq!(initial,"pending");
        verify(&db,"first@example.test",&code).await.unwrap();
        assert!(verify(&db,"first@example.test",&code).await.is_err());
        let (status,assigned):(String,String)=sqlx::query_as(
            "SELECT status,accepted_user_id FROM control_user_invitations WHERE id='active'")
            .fetch_one(&db).await.unwrap();
        let actual:String=sqlx::query_scalar("SELECT id FROM users WHERE email='first@example.test' AND email_verified=1")
            .fetch_one(&db).await.unwrap();
        assert_eq!((status,assigned),("accepted".to_string(),actual));
        let (_,code)=register(&db,"late@example.test",pass.into()).await.unwrap();
        verify(&db,"late@example.test",&code).await.unwrap();
        let late:Option<String>=sqlx::query_scalar("SELECT accepted_user_id FROM control_user_invitations WHERE id='late'")
            .fetch_one(&db).await.unwrap();
        assert!(late.is_none());
        db.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
