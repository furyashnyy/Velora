//! Transactional SQLite domain layer. HTTP integration lives in apps/sqlite-server.
use sqlx::{Sqlite, SqlitePool, Transaction, sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous}};
use std::{path::Path, time::Duration};
use uuid::Uuid;
pub mod personal;
pub mod reads;
pub mod security;
pub mod auth;
pub mod email_auth;
pub mod reauth;
pub mod account;
pub mod support;
pub mod telegram;
pub mod inbox;
pub mod settlement;
pub mod business;
pub mod card_transfers;
pub mod card_cvv;
pub mod currency_burn;
pub mod requests;
pub mod network;
pub mod payment_fees;
pub mod atm;
pub mod devices;
pub mod terminal_authorization;
pub mod economy;
pub mod institutions;
pub mod issuer_authorization;
pub mod merchant_authorization;
pub mod control_finance;
pub mod fast_pay_control;
pub mod shares;
pub mod fx;
pub mod maintenance;

const FUND: &str = "00000000-0000-4000-8000-000000000004";
#[derive(Debug)]
pub enum Error { Db(sqlx::Error), Migration(sqlx::migrate::MigrateError), Invalid, Unauthorized, UsernameUnavailable, LicenseUnavailable, InsufficientFunds, AccountNotFound, RecipientUnavailable, IdempotencyConflict, NotFound, Limit, RateLimited, Duplicate, MfaRequired, MfaInvalid, MfaUnavailable, PasswordIncorrect, MfaStateChanged, ConfirmationMismatch, EmailUnavailable, CurrentSession, MiniNotLinked, MiniNotEnabled, MiniReplay, ScopeDenied, Final, InsufficientBankReserves, PreauthorizationDisabled, TariffChanged, CardVersionChanged, CardUnavailable, CredentialChanged, AtmStock, AtmCapacity, InsufficientCash }
impl From<sqlx::Error> for Error { fn from(e: sqlx::Error) -> Self { Self::Db(e) } }
impl From<sqlx::migrate::MigrateError> for Error { fn from(e: sqlx::migrate::MigrateError) -> Self { Self::Migration(e) } }
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, PartialEq, Eq)]
pub struct Registration { pub user_id: String, pub account_id: String }
#[derive(Debug, PartialEq, Eq)]
pub struct Transfer { pub id: String, pub replayed: bool }
fn id() -> String { Uuid::new_v4().to_string() }

pub async fn open(path: &Path) -> Result<SqlitePool> { open_database(path,true).await }
/// Open an existing Velora database without silently creating a new one.
pub async fn open_existing(path:&Path)->Result<SqlitePool>{open_database(path,false).await}
async fn open_database(path:&Path,create:bool)->Result<SqlitePool>{
    // Use a private local volume, never an NFS share. Each connection enforces FKs.
    let opts=SqliteConnectOptions::new().filename(path).create_if_missing(create).foreign_keys(true).pragma("recursive_triggers", "ON")
        .journal_mode(SqliteJournalMode::Wal).synchronous(SqliteSynchronous::Full).busy_timeout(Duration::from_secs(5));
    let pool=SqlitePoolOptions::new().max_connections(2).connect_with(opts).await?;
    if !create {let n:i64=sqlx::query_scalar("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('writer_gate','_sqlx_migrations','users','accounts')").fetch_one(&pool).await?;if n!=4{pool.close().await;return Err(Error::Invalid);}}
    sqlx::migrate!("./migrations").run(&pool).await?;
    card_cvv::init_key(&pool).await?;
    Ok(pool)
}
async fn writer(pool: &SqlitePool) -> Result<Transaction<'_, Sqlite>> {
    let mut tx=pool.begin().await?;
    // The first statement is a write, avoiding read-to-write upgrade races.
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;
    Ok(tx)
}
async fn licensed(tx: &mut Transaction<'_,Sqlite>) -> Result<()> {
    let active:i64=sqlx::query_scalar("SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active'").fetch_one(&mut **tx).await?;
    if active!=1 {return Err(Error::LicenseUnavailable);} Ok(())
}
/// Caller must supply a real Argon2id password hash and a random, hashed session token.
/// HTTP authentication, throttling and MFA are still part of the unported server.
pub async fn register(pool: &SqlitePool, username: &str, password_hash: &str, token_hash: &[u8]) -> Result<Registration> {
    let mut tx=writer(pool).await?;
    let reg=register_in_tx(&mut tx,username,password_hash,token_hash).await?;
    tx.commit().await?;
    Ok(reg)
}
pub(crate) async fn register_in_tx(tx:&mut Transaction<'_,Sqlite>,username:&str,password_hash:&str,token_hash:&[u8])->Result<Registration>{
    if !(3..=32).contains(&username.len()) || !username.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_') || !password_hash.starts_with("$argon2id$") || password_hash.len()>256 || token_hash.len()!=32 {return Err(Error::Invalid);}
    licensed(tx).await?;
    let exists:i64=sqlx::query_scalar("SELECT count(*) FROM users WHERE username=?").bind(username).fetch_one(&mut **tx).await?;
    if exists!=0 {return Err(Error::UsernameUnavailable);}
    let amount:i64=sqlx::query_scalar("SELECT value FROM settings WHERE key='starter_grant_minor'").fetch_one(&mut **tx).await?;
    let funds:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?").bind(FUND).fetch_one(&mut **tx).await?;
    if funds<amount {return Err(Error::InsufficientFunds);}
    let u=id(); let a=id(); let j=id();
    sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?,?)").bind(&u).bind(username).bind(password_hash).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO accounts(id,book,currency,owner_id,kind) VALUES(?,'velora','SIM:VLR',?,'deposit')").bind(&a).bind(&u).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO ledger_pairs(id,book,currency,event_type,correlation,actor,debit,credit,amount) VALUES(?,'velora','SIM:VLR','grant',?,?,?,?,?)").bind(&j).bind(&j).bind(&u).bind(FUND).bind(&a).bind(amount).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO grants VALUES(?,?)").bind(&u).bind(&j).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO outbox(id,event_type,payload) VALUES(?,'grant',json_object('user_id',?,'journal_id',?))").bind(&j).bind(&u).bind(&j).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+?)").bind(token_hash).bind(&u).bind(auth::web_session_ttl()).execute(&mut **tx).await?;
    Ok(Registration{user_id:u,account_id:a})
}
pub async fn transfer(pool: &SqlitePool, token_hash: &[u8], key: Uuid, from: Uuid, to: Uuid, amount: i64) -> Result<Transfer> {
    if token_hash.len()!=32 || from==to || !(1..=1_000_000_000_000).contains(&amount) {return Err(Error::Invalid);}
    let (key,src,dst)=(key.to_string(),from.to_string(),to.to_string());
    let mut tx=writer(pool).await?;
    let actor:String=sqlx::query_scalar("SELECT user_id FROM sessions WHERE token_hash=? AND expires_at>unixepoch()").bind(token_hash).fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;
    let prior:Option<(String,String,String,i64)>=sqlx::query_as("SELECT id,from_id,to_id,amount FROM transfers WHERE actor=? AND idempotency_key=?").bind(&actor).bind(&key).fetch_optional(&mut *tx).await?;
    if let Some((id,f,t,n))=prior {if f!=src||t!=dst||n!=amount {return Err(Error::IdempotencyConflict);} tx.commit().await?;return Ok(Transfer{id,replayed:true});}
    licensed(&mut tx).await?;
    let balance:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=? AND owner_id=? AND kind='deposit' AND book='velora' AND currency='SIM:VLR'").bind(&src).bind(&actor).fetch_optional(&mut *tx).await?.ok_or(Error::AccountNotFound)?;
    if balance<amount {return Err(Error::InsufficientFunds);}
    let dest:i64=sqlx::query_scalar("SELECT count(*) FROM accounts WHERE id=? AND kind='deposit' AND book='velora' AND currency='SIM:VLR'").bind(&dst).fetch_one(&mut *tx).await?;
    if dest!=1 {return Err(Error::RecipientUnavailable);}
    let tid=id();let jid=id();
    sqlx::query("INSERT INTO ledger_pairs(id,book,currency,event_type,correlation,actor,debit,credit,amount) VALUES(?,'velora','SIM:VLR','transfer',?,?,?,?,?)").bind(&jid).bind(&tid).bind(&actor).bind(&src).bind(&dst).bind(amount).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO transfers VALUES(?,?,?,?,?,?,?)").bind(&tid).bind(&actor).bind(&key).bind(&src).bind(&dst).bind(amount).bind(&jid).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO outbox(id,event_type,payload) VALUES(?,'transfer',json_object('transfer_id',?,'journal_id',?))").bind(&jid).bind(&tid).bind(&jid).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Transfer{id:tid,replayed:false})
}
pub async fn logout(pool: &SqlitePool, token_hash: &[u8]) -> Result<bool> {
    let mut tx=writer(pool).await?;
    let rows=sqlx::query("DELETE FROM sessions WHERE token_hash=? AND expires_at>unixepoch()").bind(token_hash).execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;Ok(rows==1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn transactional_registration_and_replay() {
        let dir=std::env::temp_dir().join(format!("velora-sqlite-{}",id()));
        std::fs::create_dir(&dir).unwrap();
        let path=dir.join("test.sqlite3");
        let pool=open(&path).await.unwrap();
        let a=register(&pool,"alice","$argon2id$fixture",&[1;32]).await.unwrap();
        let b=register(&pool,"bob","$argon2id$fixture",&[2;32]).await.unwrap();
        let src=Uuid::parse_str(&a.account_id).unwrap();let dst=Uuid::parse_str(&b.account_id).unwrap();
        let key=Uuid::new_v4();
        let t=transfer(&pool,&[1;32],key,src,dst,75000).await.unwrap();
        assert!(!t.replayed);
        assert_eq!(transfer(&pool,&[1;32],key,src,dst,75000).await.unwrap(),Transfer{id:t.id,replayed:true});
        assert!(matches!(transfer(&pool,&[1;32],key,src,dst,75001).await,Err(Error::IdempotencyConflict)));
        assert!(matches!(transfer(&pool,&[1;32],Uuid::new_v4(),src,dst,25001).await,Err(Error::InsufficientFunds)));
        assert!(logout(&pool,&[1;32]).await.unwrap());
        assert!(matches!(transfer(&pool,&[1;32],Uuid::new_v4(),src,dst,1).await,Err(Error::Unauthorized)));
        pool.close().await;
        let pool=open(&path).await.unwrap();
        let n:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?").bind(a.account_id).fetch_one(&pool).await.unwrap();
        assert_eq!(n,25000);
        pool.close().await;std::fs::remove_dir_all(dir).unwrap();
    }
}
