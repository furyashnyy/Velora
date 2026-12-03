//! Session management for the SQLite port. Login/MFA issuance is NOT exposed here.
use super::*;
use crate::personal::actor;
use serde_json::{Value,json};
pub async fn sessions(pool:&SqlitePool,token:&[u8])->Result<Value>{
    let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;
    let raw:String=sqlx::query_scalar(include_str!("../queries/session_snapshot.sql")).bind(&u).bind(token).fetch_one(&mut *tx).await?;
    let has_others:bool=sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE user_id=?1 AND token_hash<>?2 AND expires_at>unixepoch())
          OR EXISTS(SELECT 1 FROM mini_sessions m WHERE m.user_id=?1 AND m.expires_at>unixepoch()
           AND NOT EXISTS(SELECT 1 FROM mini_bank_sessions b WHERE b.token_hash=?2 AND b.mini_token_hash=m.token_hash))"
    ).bind(&u).bind(token).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    let mut out:Value=serde_json::from_str(&raw).map_err(|_|Error::Invalid)?;
    out["has_others"]=json!(has_others);
    Ok(out)
}
/// Five successful logins per page, independently of the active sessions.
pub async fn login_history(pool:&SqlitePool,token:&[u8],before:Option<(i64,i64)>)->Result<Value>{
    let mut tx=pool.begin().await?;
    let u=actor(&mut tx,token).await?;
    let mut rows:Vec<(i64,i64,String,String)>=sqlx::query_as(
        "SELECT created_at,seq,session_id,strftime('%Y-%m-%dT%H:%M:%SZ',created_at,'unixepoch')
         FROM session_events WHERE user_id=?1 AND kind='login' AND created_at>unixepoch()-2592000
         AND (?2 IS NULL OR (created_at,seq)<(?2,?3))
         ORDER BY created_at DESC,seq DESC LIMIT 6"
    ).bind(u).bind(before.map(|c|c.0)).bind(before.map(|c|c.1)).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let more=rows.len()>5;
    rows.truncate(5);
    let next=if more{rows.last().map(|(t,s,_,_)|format!("{t}:{s}"))}else{None};
    let items:Vec<_>=rows.into_iter().map(|(_,_,id,at)|json!({"session_id":id,"kind":"login","created_at":at})).collect();
    Ok(json!({"items":items,"next_cursor":next}))
}
pub async fn revoke(pool:&SqlitePool,token:&[u8],target:Uuid)->Result<u64>{
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;let target=target.to_string();
    let current:String=sqlx::query_scalar("SELECT id FROM session_metadata WHERE token_hash=?").bind(token).fetch_one(&mut *tx).await?;
    if current==target{return Err(Error::CurrentSession);}
    let target_hash:Vec<u8>=sqlx::query_scalar(
        "SELECT s.token_hash FROM sessions s JOIN session_metadata m ON m.token_hash=s.token_hash
         WHERE s.user_id=? AND s.token_hash<>? AND s.expires_at>unixepoch() AND m.id=?"
    ).bind(&u).bind(token).bind(target).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
    sqlx::query("DELETE FROM mini_sessions WHERE user_id=? AND token_hash IN (SELECT mini_token_hash FROM mini_bank_sessions WHERE token_hash=?)")
        .bind(&u).bind(&target_hash).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=? AND token_hash=?").bind(u).bind(target_hash).execute(&mut *tx).await?;
    tx.commit().await?;Ok(1)
}
pub async fn revoke_others(pool:&SqlitePool,token:&[u8])->Result<u64>{
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id=? AND token_hash<>? AND expires_at>unixepoch()")
        .bind(&u).bind(token).fetch_one(&mut *tx).await?;
    // Clear other Mini parents too, otherwise they could mint a replacement
    // bank session without signing in again. The current bridge stays intact.
    sqlx::query("DELETE FROM mini_sessions WHERE user_id=? AND NOT EXISTS(
        SELECT 1 FROM mini_bank_sessions b WHERE b.token_hash=? AND b.mini_token_hash=mini_sessions.token_hash
    )").bind(&u).bind(token).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=? AND token_hash<>? AND expires_at>unixepoch()")
        .bind(u).bind(token).execute(&mut *tx).await?;
    tx.commit().await?;Ok(n as u64)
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
