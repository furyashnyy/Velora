//! SQLite-backed read models. No fabricated reservations or FX data.
use super::*;
use crate::personal::{actor,value};
use serde_json::Value;
async fn read(pool:&SqlitePool,token:&[u8],query:&str)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;let v=value(&mut tx,query,&u).await?;tx.commit().await?;Ok(v)}
pub async fn accounts(pool:&SqlitePool,token:&[u8])->Result<Value>{read(pool,token,include_str!("../queries/accounts_network.sql")).await}
pub async fn history(pool:&SqlitePool,token:&[u8])->Result<Value>{read(pool,token,include_str!("../queries/history.sql")).await}
pub async fn receipt(pool:&SqlitePool,token:&[u8],journal:Uuid,account:Uuid)->Result<Value>{
    let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;
    let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/receipt.sql")).bind(u).bind(journal.to_string()).bind(account.to_string()).fetch_optional(&mut *tx).await?;
    tx.commit().await?;serde_json::from_str(&raw.ok_or(Error::NotFound)?).map_err(|_|Error::Invalid)
}
pub async fn recipient(pool:&SqlitePool,token:&[u8],account:Uuid)->Result<Value>{
    let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;
    let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/recipient.sql")).bind(u).bind(account.to_string()).fetch_optional(&mut *tx).await?;
    tx.commit().await?;serde_json::from_str(&raw.ok_or(Error::RecipientUnavailable)?).map_err(|_|Error::Invalid)
}
pub async fn catalog(pool:&SqlitePool)->Result<Value>{let raw:String=sqlx::query_scalar(include_str!("../queries/catalog.sql")).fetch_one(pool).await?;serde_json::from_str(&raw).map_err(|_|Error::Invalid)}
