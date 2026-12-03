//! Purpose-bound step-up authentication for passwordless Telegram accounts.
use super::*;
use crate::auth;
use subtle::ConstantTimeEq;
pub(crate) enum Proof{Password(String),Email(Vec<u8>)}
fn valid(p:&str)->bool{matches!(p,"mfa_begin"|"mfa_change"|"delete"|"mini_enable"|"password_set")}
fn digest(t:&[u8],purpose:&str,code:&str)->Vec<u8>{auth::digest(&format!("velora:security:{}:{purpose}:{code}",auth::hex(t)))}
pub async fn issue(pool:&SqlitePool,t:&[u8],purpose:&str)->Result<(String,String)>{
    if !valid(purpose){return Err(Error::Invalid);}
    let u=auth::user_for_token(pool,t).await?;
    auth::rate(pool,&format!("step-up:issue:{u}"),5).await?;
    let code=format!("{:06}",u32::from_le_bytes(auth::random::<4>())%1_000_000);
    let mut tx=writer(pool).await?;
    let email:String=sqlx::query_scalar("SELECT u.email FROM users u JOIN sessions s ON s.user_id=u.id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.telegram_only=1 AND u.email_verified=1 AND u.email IS NOT NULL AND u.deleted_at IS NULL AND (? <> 'password_set' OR (
        u.deletion_due_at IS NULL AND EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u.id)
        AND NOT EXISTS(SELECT 1 FROM admin_suspensions WHERE user_id=u.id)))")
        .bind(t).bind(purpose).fetch_optional(&mut *tx).await?.ok_or(Error::ScopeDenied)?;
    let recent:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM security_email_challenges WHERE token_hash=? AND purpose=? AND created_at>unixepoch()-60)").bind(t).bind(purpose).fetch_one(&mut *tx).await?;
    if recent!=0{return Err(Error::RateLimited);}
    sqlx::query("DELETE FROM security_email_challenges WHERE expires_at<=unixepoch()").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO security_email_challenges(token_hash,purpose,code_hash,expires_at) VALUES(?,?,?,unixepoch()+600) ON CONFLICT(token_hash,purpose) DO UPDATE SET code_hash=excluded.code_hash,expires_at=excluded.expires_at,attempts=0,created_at=unixepoch()").bind(t).bind(purpose).bind(digest(t,purpose,&code)).execute(&mut *tx).await?;
    if purpose=="password_set" {
        sqlx::query("DELETE FROM initial_password_proofs WHERE token_hash=? OR expires_at<=unixepoch()")
            .bind(t).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok((email,code))
}
pub(crate) async fn prepare(pool:&SqlitePool,t:&[u8],u:&str,purpose:&str,credential:String)->Result<Proof>{
    let mode:i64=sqlx::query_scalar("SELECT telegram_only FROM users WHERE id=? AND deleted_at IS NULL").bind(u).fetch_optional(pool).await?.ok_or(Error::Unauthorized)?;
    if mode==0{return Ok(Proof::Password(auth::password_for(pool,u,credential).await?));}
    if !valid(purpose)||credential.len()!=6||!credential.bytes().all(|b|b.is_ascii_digit()){return Err(Error::PasswordIncorrect);}
    let hash=digest(t,purpose,&credential);
    let mut tx=writer(pool).await?;
    let row:Option<(Vec<u8>,i64)>=sqlx::query_as("SELECT code_hash,attempts FROM security_email_challenges WHERE token_hash=? AND purpose=? AND expires_at>unixepoch()").bind(t).bind(purpose).fetch_optional(&mut *tx).await?;
    let (expected,attempts)=row.ok_or(Error::PasswordIncorrect)?;
    if attempts>=5{return Err(Error::RateLimited);}
    if !bool::from(expected.as_slice().ct_eq(hash.as_slice())){
        sqlx::query("UPDATE security_email_challenges SET attempts=attempts+1 WHERE token_hash=? AND purpose=?").bind(t).bind(purpose).execute(&mut *tx).await?;
        tx.commit().await?;return Err(Error::PasswordIncorrect);
    }
    tx.commit().await?;
    Ok(Proof::Email(hash))
}
pub(crate) async fn consume(tx:&mut Transaction<'_,Sqlite>,t:&[u8],u:&str,purpose:&str,proof:&Proof)->Result<()>{
    match proof{
        Proof::Password(h)=>auth::password_still(tx,u,h).await,
        Proof::Email(hash)=>{
            let n=sqlx::query("DELETE FROM security_email_challenges WHERE token_hash=? AND purpose=? AND code_hash=? AND expires_at>unixepoch() AND attempts<5 AND EXISTS(SELECT 1 FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.user_id=? AND s.expires_at>unixepoch() AND u.telegram_only=1 AND u.email_verified=1 AND u.deleted_at IS NULL)").bind(t).bind(purpose).bind(hash).bind(t).bind(u).execute(&mut **tx).await?.rows_affected();
            if n!=1{return Err(Error::PasswordIncorrect);}Ok(())
        }
    }
}
