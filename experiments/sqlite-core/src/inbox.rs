//! Notifications are projections of committed postings and support messages.
use super::*;
use crate::personal::{actor,value};
use serde_json::Value;
pub async fn snapshot(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/inbox_snapshot.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn mark(pool:&SqlitePool,t:&[u8],event:Option<&str>)->Result<()> {let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;if let Some(e)=event{if e.len()>100{return Err(Error::Invalid);}let n:i64=sqlx::query_scalar("SELECT count(*) FROM inbox_events WHERE recipient=? AND event_id=? AND created_at>=unixepoch()-2592000").bind(&u).bind(e).fetch_one(&mut *tx).await?;if n==0{return Err(Error::NotFound);}}sqlx::query(include_str!("../queries/inbox_mark.sql")).bind(&u).bind(event).execute(&mut *tx).await?;tx.commit().await?;Ok(())}
