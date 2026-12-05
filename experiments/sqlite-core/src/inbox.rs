//! Notifications are projections of committed postings and support messages.
use super::*;
use crate::personal::{actor,value};
use serde_json::Value;
pub async fn snapshot(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/inbox_snapshot.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn mark(pool:&SqlitePool,t:&[u8],event:Option<&str>)->Result<()> {let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;if let Some(e)=event{if e.len()>100{return Err(Error::Invalid);}let n:i64=sqlx::query_scalar("SELECT count(*) FROM inbox_events WHERE recipient=? AND event_id=? AND created_at>=unixepoch()-2592000").bind(&u).bind(e).fetch_one(&mut *tx).await?;if n==0{return Err(Error::NotFound);}}sqlx::query(include_str!("../queries/inbox_mark.sql")).bind(&u).bind(event).execute(&mut *tx).await?;tx.commit().await?;Ok(())}

/// Preferences are account-owned and independent of credentials and one-time codes.
async fn campaign_preferences_tx(tx:&mut Transaction<'_,Sqlite>,uid:&str)->Result<Value>{
    let rows: Vec<(String,Option<String>,bool)> = sqlx::query_as(
        "WITH channels(channel) AS (VALUES('email'),('telegram')) SELECT c.channel,b.epoch,g.grant_id IS NOT NULL FROM channels c LEFT JOIN campaign_channel_bindings b ON b.channel=c.channel AND b.user_id=? LEFT JOIN current_campaign_grants g ON g.user_id=b.user_id AND g.channel=b.channel ORDER BY c.channel")
        .bind(uid).fetch_all(&mut **tx).await?;
    Ok(serde_json::json!({"channels": rows.into_iter().map(|(channel,epoch,enabled)| serde_json::json!({"channel":channel,"available":epoch.is_some(),"version":epoch,"enabled":enabled})).collect::<Vec<_>>()}))
}
pub async fn campaign_preferences(pool:&SqlitePool,token:&[u8])->Result<Value>{
    let mut tx=pool.begin().await?;
    let uid=actor(&mut tx,token).await?;
    let data=campaign_preferences_tx(&mut tx,&uid).await?;
    tx.commit().await?; Ok(data)
}
pub async fn set_campaign_preference(pool:&SqlitePool,token:&[u8],channel:&str,enabled:bool,version:&str)->Result<Value>{
    if !matches!(channel,"email"|"telegram") || version.len()!=32 || !version.bytes().all(|b|b.is_ascii_hexdigit()){return Err(Error::Invalid);}
    let mut tx=writer(pool).await?;
    let uid=actor(&mut tx,token).await?;
    let bound:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM campaign_channel_bindings b JOIN users u ON u.id=b.user_id WHERE b.user_id=? AND b.channel=? AND b.epoch=? AND u.deleted_at IS NULL AND (u.deletion_requested_at IS NULL OR ?=0) AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=u.id))")
        .bind(&uid).bind(channel).bind(version).bind(enabled).fetch_one(&mut *tx).await?;
    if !bound {return Err(Error::CredentialChanged);}
    if enabled {
        sqlx::query("INSERT INTO campaign_channel_consents(user_id,channel,grant_id,binding_epoch) VALUES(?,?,?,?) ON CONFLICT(user_id,channel) DO NOTHING")
            .bind(&uid).bind(channel).bind(uuid::Uuid::new_v4().to_string()).bind(version).execute(&mut *tx).await?;
    } else {
        sqlx::query("DELETE FROM campaign_channel_consents WHERE user_id=? AND channel=?")
            .bind(&uid).bind(channel).execute(&mut *tx).await?;
    }
    let data=campaign_preferences_tx(&mut tx,&uid).await?;
    tx.commit().await?; Ok(data)
}
