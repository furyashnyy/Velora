//! Session management for the SQLite port. Login/MFA issuance is NOT exposed here.
use super::*;
use crate::personal::actor;
use serde_json::Value;
pub async fn sessions(pool:&SqlitePool,token:&[u8])->Result<Value>{
    let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;
    let raw:String=sqlx::query_scalar(include_str!("../queries/session_snapshot.sql")).bind(u).bind(token).fetch_one(&mut *tx).await?;
    tx.commit().await?;serde_json::from_str(&raw).map_err(|_|Error::Invalid)
}
pub async fn revoke(pool:&SqlitePool,token:&[u8],target:Uuid)->Result<u64>{
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;let target=target.to_string();
    let current:String=sqlx::query_scalar("SELECT id FROM session_metadata WHERE token_hash=?").bind(token).fetch_one(&mut *tx).await?;
    if current==target{return Err(Error::CurrentSession);}
    let n=sqlx::query("DELETE FROM sessions WHERE user_id=? AND token_hash<>? AND expires_at>unixepoch() AND token_hash IN (SELECT token_hash FROM session_metadata WHERE id=?)").bind(u).bind(token).bind(target).execute(&mut *tx).await?.rows_affected();
    if n==0{return Err(Error::NotFound);}tx.commit().await?;Ok(n)
}
pub async fn revoke_others(pool:&SqlitePool,token:&[u8])->Result<u64>{
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    let n=sqlx::query("DELETE FROM sessions WHERE user_id=? AND token_hash<>? AND expires_at>unixepoch()").bind(u).bind(token).execute(&mut *tx).await?.rows_affected();tx.commit().await?;Ok(n)
}
/// Count attempts even when the caller rejects the request. Bucket must be server-generated.
pub async fn throttle(pool:&SqlitePool,bucket:&str,max:i64)->Result<bool>{
    if bucket.is_empty()||bucket.len()>128||bucket.chars().any(char::is_control)||!(1..=1_000_000).contains(&max){return Err(Error::Invalid);}
    let mut tx=writer(pool).await?;
    let n:i64=sqlx::query_scalar(include_str!("../queries/throttle.sql")).bind(bucket).fetch_one(&mut *tx).await?;tx.commit().await?;Ok(n<=max)
}
pub async fn cleanup(pool:&SqlitePool)->Result<(u64,u64,u64)>{let mut tx=writer(pool).await?;let r=cleanup_tx(&mut tx).await?;tx.commit().await?;Ok(r)}
pub(crate) async fn cleanup_tx(tx:&mut Transaction<'_,Sqlite>)->Result<(u64,u64,u64)>{let sessions=sqlx::query("DELETE FROM sessions WHERE expires_at<=unixepoch()").execute(&mut **tx).await?.rows_affected();
    let events=sqlx::query("DELETE FROM session_events WHERE created_at<unixepoch()-2592000").execute(&mut **tx).await?.rows_affected();
    let attempts=sqlx::query("DELETE FROM auth_attempts WHERE window_start<unixepoch()-86400").execute(&mut **tx).await?.rows_affected();
    Ok((sessions,events,attempts))}
