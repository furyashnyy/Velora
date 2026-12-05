//! Authentication and MFA on SQLite. No public raw proof/step-up bypass.
use super::*;
use crate::personal::actor;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::{Aead, Payload}};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::{SaltString, rand_core::{OsRng,RngCore}}};
use hmac::{Hmac,Mac};
use sha1::Sha1;
use sha2::{Sha256,Digest};
use subtle::ConstantTimeEq;
use serde_json::{Value,json};
use std::{time::{SystemTime,UNIX_EPOCH},sync::{Arc,OnceLock}};
use tokio::sync::{Semaphore,OwnedSemaphorePermit};
fn password_permit()->Result<OwnedSemaphorePermit>{static S:OnceLock<Arc<Semaphore>>=OnceLock::new(); S.get_or_init(||Arc::new(Semaphore::new(std::env::var("VELORA_PASSWORD_SLOTS").ok().and_then(|v|v.parse::<usize>().ok()).filter(|v|(1..=16).contains(v)).unwrap_or(1)))).clone().try_acquire_owned().map_err(|_|Error::RateLimited)}

type Tx<'a> = Transaction<'a,Sqlite>;
pub(crate) fn hex(b:&[u8])->String{b.iter().map(|n|format!("{n:02x}")).collect::<Vec<_>>().join("")}
pub(crate) fn random<const N:usize>()->[u8;N]{let mut b=[0;N];OsRng.fill_bytes(&mut b);b}
pub(crate) fn digest(s:&str)->Vec<u8>{Sha256::digest(s.as_bytes()).to_vec()}
fn counter()->Result<u64>{Ok(SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|Error::MfaUnavailable)?.as_secs()/30)}
fn aad(u:&str,f:&str)->Result<Vec<u8>>{let mut b=b"velora:totp:v1:".to_vec();b.extend(Uuid::parse_str(u).map_err(|_|Error::MfaUnavailable)?.as_bytes());b.extend(Uuid::parse_str(f).map_err(|_|Error::MfaUnavailable)?.as_bytes());Ok(b)}
fn cipher(k:Option<&[u8;32]>)->Result<Aes256Gcm>{let k=k.filter(|v|v.iter().any(|b|*b!=0)).ok_or(Error::MfaUnavailable)?;Aes256Gcm::new_from_slice(k).map_err(|_|Error::MfaUnavailable)}
fn seal(k:Option<&[u8;32]>,u:&str,f:&str,seed:&[u8;20])->Result<Vec<u8>>{let nonce=random::<12>();let mut out=nonce.to_vec();out.extend(cipher(k)?.encrypt(Nonce::from_slice(&nonce),Payload{msg:seed,aad:&aad(u,f)?}).map_err(|_|Error::MfaUnavailable)?);Ok(out)}
fn unseal(k:Option<&[u8;32]>,u:&str,f:&str,b:&[u8])->Result<[u8;20]>{if b.len()!=48{return Err(Error::MfaUnavailable);}cipher(k)?.decrypt(Nonce::from_slice(&b[..12]),Payload{msg:&b[12..],aad:&aad(u,f)?}).ok().and_then(|b|b.try_into().ok()).ok_or(Error::MfaUnavailable)}
fn base32(seed:&[u8])->String{let mut out=String::new();let(mut acc,mut bits)=(0u32,0);for &b in seed{acc=(acc<<8)|u32::from(b);bits+=8;while bits>=5{bits-=5;out.push(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[((acc>>bits)&31)as usize] as char);}}if bits>0{out.push(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[((acc<<(5-bits))&31)as usize] as char);}out}
fn code(seed:&[u8],c:u64)->String{let mut mac=<Hmac<Sha1> as Mac>::new_from_slice(seed).expect("HMAC supports arbitrary keys");mac.update(&c.to_be_bytes());let b=mac.finalize().into_bytes();let i=(b[19]&15)as usize;format!("{:06}",(u32::from_be_bytes([b[i],b[i+1],b[i+2],b[i+3]])&0x7fff_ffff)%1_000_000)}
fn matched(seed:&[u8],s:&str)->Result<Option<i64>>{if s.len()!=6||!s.bytes().all(|b|b.is_ascii_digit()){return Ok(None);}let c=counter()?;Ok([c.saturating_add(1),c,c.saturating_sub(1)].into_iter().find(|n|bool::from(code(seed,*n).as_bytes().ct_eq(s.as_bytes()))).and_then(|n|i64::try_from(n).ok()))}
fn recovery_digest(s:&str)->Option<Vec<u8>>{let s=s.trim().to_ascii_lowercase();if s.len()!=32||!s.bytes().all(|b|b.is_ascii_hexdigit()){return None;}Some(digest(&format!("velora:recovery:v1:{s}")))}
fn valid_password(s:&str)->bool{(12..=128).contains(&s.len())}
pub(crate) async fn hash_password(p:String)->Result<String>{if !valid_password(&p){return Err(Error::Invalid);}let permit=password_permit()?;tokio::task::spawn_blocking(move||{let _permit=permit;Argon2::default().hash_password(p.as_bytes(),&SaltString::generate(&mut OsRng)).map(|h|h.to_string())}).await.map_err(|_|Error::Invalid)?.map_err(|_|Error::Invalid)}
async fn verify_password(p:String,h:Option<String>)->Result<String>{if p.len()>128{return Err(Error::Unauthorized);}let permit=password_permit()?;tokio::task::spawn_blocking(move||{let _permit=permit;match h{Some(h)=>{let ok=PasswordHash::new(&h).ok().is_some_and(|ph|Argon2::default().verify_password(p.as_bytes(),&ph).is_ok());if ok{Ok(h)}else{Err(Error::Unauthorized)}},None=>{let _=Argon2::default().hash_password(p.as_bytes(),&SaltString::generate(&mut OsRng));Err(Error::Unauthorized)}}}).await.map_err(|_|Error::Unauthorized)?}
pub(crate) async fn password_for(pool:&SqlitePool,u:&str,p:String)->Result<String>{let h:Option<String>=sqlx::query_scalar("SELECT password_hash FROM users WHERE id=? AND telegram_only=0 AND deleted_at IS NULL").bind(u).fetch_optional(pool).await?;verify_password(p,h).await.map_err(|e|if matches!(&e,Error::Unauthorized){Error::PasswordIncorrect}else{e})}
pub(crate) async fn password_still(tx:&mut Tx<'_>,u:&str,h:&str)->Result<()> {let ok:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND password_hash=? AND telegram_only=0 AND deleted_at IS NULL)").bind(u).bind(h).fetch_one(&mut **tx).await?;if ok!=1{return Err(Error::Unauthorized);}Ok(())}
pub(crate) async fn user_for_token(pool:&SqlitePool,t:&[u8])->Result<String>{if t.len()!=32{return Err(Error::Unauthorized);}sqlx::query_scalar("SELECT user_id FROM sessions WHERE token_hash=? AND expires_at>unixepoch()").bind(t).fetch_optional(pool).await?.ok_or(Error::Unauthorized)}
pub(crate) async fn rate(pool:&SqlitePool,k:&str,n:i64)->Result<()> {if !security::throttle(pool,k,n).await?{return Err(Error::RateLimited);}Ok(())}
async fn event(tx:&mut Tx<'_>,u:&str,k:&str)->Result<()> {sqlx::query("INSERT INTO mfa_events(user_id,kind) VALUES(?,?)").bind(u).bind(k).execute(&mut **tx).await?;Ok(())}
async fn invalidate(tx:&mut Tx<'_>,u:&str)->Result<()> {sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(u).execute(&mut **tx).await?;sqlx::query("UPDATE developer_keys SET revoked_at=unixepoch() WHERE user_id=? AND revoked_at IS NULL").bind(u).execute(&mut **tx).await?;sqlx::query("DELETE FROM mini_sessions WHERE user_id=?").bind(u).execute(&mut **tx).await?;sqlx::query("DELETE FROM mini_consents WHERE user_id=? AND EXISTS(SELECT 1 FROM users WHERE id=? AND telegram_only=0)").bind(u).bind(u).execute(&mut **tx).await?;Ok(())}
pub(crate) async fn consume(tx:&mut Tx<'_>,u:&str,k:Option<&[u8;32]>,provided:Option<&str>)->Result<bool>{let f:Option<(String,Vec<u8>)>=sqlx::query_as("SELECT id,sealed FROM mfa_factors WHERE user_id=?").bind(u).fetch_optional(&mut **tx).await?;let Some((fid,blob))=f else{return Ok(false);};let seed=unseal(k,u,&fid,&blob)?;let s=provided.filter(|s|!s.trim().is_empty()).ok_or(Error::MfaRequired)?.trim();if s.len()>32{return Err(Error::MfaInvalid);}
 if let Some(c)=matched(&seed,s)?{if sqlx::query(include_str!("../queries/mfa_consume_counter.sql")).bind(c).bind(u).bind(&fid).execute(&mut **tx).await?.rows_affected()==1{return Ok(true);}}
 else if let Some(d)=recovery_digest(s){if sqlx::query(include_str!("../queries/mfa_consume_recovery.sql")).bind(&fid).bind(d).bind(u).execute(&mut **tx).await?.rows_affected()==1{event(tx,u,"recovery_used").await?;return Ok(true);}}
 Err(Error::MfaInvalid)
}

/// Single-use password validation proof; password and verifier are never returned over HTTP.
#[doc(hidden)]
pub struct ControlPasswordProof {
    user_id: String,
    password_hash: String,
}

/// Validate an existing password outside the SQLite writer, then bind it to the caller's account.
pub async fn prepare_control_password(
    pool: &SqlitePool,
    user_id: &str,
    password: String,
) -> Result<ControlPasswordProof> {
    let password_hash = password_for(pool, user_id, password).await?;
    Ok(ControlPasswordProof { user_id: user_id.to_owned(), password_hash })
}

/// Recheck eligibility in the writer and consume a fresh TOTP using the existing anti-replay counter.
/// Recovery or email codes and Telegram-only accounts are not accepted here.
pub async fn consume_control_password_and_totp(
    tx: &mut Transaction<'_, Sqlite>,
    token_hash: &[u8],
    user_id: &str,
    key: Option<&[u8; 32]>,
    proof: ControlPasswordProof,
    code: &str,
) -> Result<String> {
    if proof.user_id != user_id || actor(tx, token_hash).await? != user_id {
        return Err(Error::Unauthorized);
    }
    consume_control_totp(tx,user_id,key,proof,code).await
}

/// Consume a fresh TOTP for an existing, verified Telegram-linked control account.
/// The caller must supply a Telegram ID verified from a signed, fresh Mini App launch;
/// this helper rechecks account identity, password, and linkage in the writer.
pub async fn consume_control_mini_totp(
    tx: &mut Transaction<'_, Sqlite>,
    telegram_id: i64,
    user_id: &str,
    key: Option<&[u8; 32]>,
    proof: ControlPasswordProof,
    code: &str,
) -> Result<String> {
    if proof.user_id != user_id || telegram_id <= 0 {
        return Err(Error::Unauthorized);
    }
    let linked: i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM telegram_links l
        JOIN users u ON u.id=l.user_id JOIN mini_consents c ON c.user_id=u.id
        WHERE l.telegram_id=? AND u.id=? AND u.email IS NOT NULL AND u.email_verified=1
        AND u.telegram_only=0 AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
        AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id))")
        .bind(telegram_id).bind(user_id).fetch_one(&mut **tx).await?;
    if linked != 1 { return Err(Error::Unauthorized); }
    consume_control_totp(tx,user_id,key,proof,code).await
}

async fn consume_control_totp(
    tx:&mut Transaction<'_, Sqlite>, user_id:&str, key:Option<&[u8;32]>,
    proof: ControlPasswordProof, code:&str,
) -> Result<String> {
    password_still(tx, user_id, &proof.password_hash).await?;
    if code.len()!=6 || !code.bytes().all(|b|b.is_ascii_digit()) { return Err(Error::MfaInvalid); }
    if !consume(tx, user_id, key, Some(code)).await? { return Err(Error::MfaRequired); }
    Ok(sqlx::query_scalar("SELECT id FROM mfa_factors WHERE user_id=?")
        .bind(user_id).fetch_one(&mut **tx).await?)
}

async fn new_recovery(tx:&mut Tx<'_>,fid:&str)->Result<Vec<String>>{let mut codes=Vec::new();while codes.len()<8{let s=hex(&random::<16>());if codes.contains(&s){continue;}sqlx::query("INSERT INTO mfa_recovery VALUES(?,?)").bind(fid).bind(recovery_digest(&s).ok_or(Error::Invalid)?).execute(&mut **tx).await?;codes.push(s);}Ok(codes)}
/// High-level registration: hash passwords and generate token inside trusted Rust.
/// Bounded, absolute session lifetime; the SQLite migration enforces the same upper limit.
pub(crate) fn session_ttl(key:&str)->i64 { std::env::var(key).ok().and_then(|v|v.parse::<i64>().ok()).filter(|v|(900..=2592000).contains(v)).unwrap_or(604800) }
pub(crate) fn web_session_ttl()->i64 { session_ttl("VELORA_WEB_SESSION_TTL_SECONDS") }
pub(crate) fn mini_session_ttl()->i64 { session_ttl("VELORA_MINI_SESSION_TTL_SECONDS") }
pub async fn register_user(pool:&SqlitePool,name:&str,password:String)->Result<Value>{rate(pool,"register:global",20).await?;let h=hash_password(password).await?;let token=hex(&random::<32>());super::register(pool,name,&h,&digest(&token)).await?;Ok(json!({"token":token,"expires_in":web_session_ttl()}))}
pub async fn login(pool:&SqlitePool,k:Option<&[u8;32]>,name:&str,password:String,proof:Option<&str>)->Result<Value>{rate(pool,"login-global",120).await?;if !(3..=32).contains(&name.len())||!name.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_'){return Err(Error::Unauthorized);}rate(pool,&format!("login:{name}"),8).await?;let row:Option<(String,String)>=sqlx::query_as("SELECT id,password_hash FROM users WHERE username=? AND telegram_only=0 AND deleted_at IS NULL AND (email IS NULL OR email_verified=1)").bind(name).fetch_optional(pool).await?;let h=verify_password(password,row.as_ref().map(|r|r.1.clone())).await?;let u=row.ok_or(Error::Unauthorized)?.0;let token=hex(&random::<32>());let mut tx=writer(pool).await?;password_still(&mut tx,&u,&h).await?;consume(&mut tx,&u,k,proof).await?;sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+?)").bind(digest(&token)).bind(&u).bind(web_session_ttl()).execute(&mut *tx).await?;tx.commit().await?;Ok(json!({"token":token,"expires_in":web_session_ttl()}))}
pub async fn status(pool:&SqlitePool,t:&[u8])->Result<Value>{let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/mfa_status.sql")).bind(t).fetch_optional(pool).await?;serde_json::from_str(&raw.ok_or(Error::Unauthorized)?).map_err(|_|Error::Invalid)}
pub async fn begin(pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,password:String)->Result<Value>{let u=user_for_token(pool,t).await?;rate(pool,&format!("mfa:begin:{u}"),5).await?;let h=crate::reauth::prepare(pool,t,&u,"mfa_begin",password).await?;let fid=id();let seed=random::<20>();let sealed=seal(k,&u,&fid,&seed)?;let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}crate::reauth::consume(&mut tx,t,&u,"mfa_begin",&h).await?;let n:i64=sqlx::query_scalar("SELECT count(*) FROM mfa_factors WHERE user_id=?").bind(&u).fetch_one(&mut *tx).await?;if n!=0{return Err(Error::MfaStateChanged);}sqlx::query("INSERT INTO mfa_pending VALUES(?,?,?,?,unixepoch()+600) ON CONFLICT(user_id) DO UPDATE SET id=excluded.id,token_hash=excluded.token_hash,sealed=excluded.sealed,expires_at=excluded.expires_at").bind(&u).bind(&fid).bind(t).bind(sealed).execute(&mut *tx).await?;let username:String=sqlx::query_scalar("SELECT username FROM users WHERE id=?").bind(&u).fetch_one(&mut *tx).await?;tx.commit().await?;let secret=base32(&seed);let uri=format!("otpauth://totp/Velora:{username}?secret={secret}&issuer=Velora&algorithm=SHA1&digits=6&period=30");Ok(json!({"secret":secret,"uri":uri,"expires_in":600}))}
pub async fn cancel(pool:&SqlitePool,t:&[u8])->Result<()> {let u=user_for_token(pool,t).await?;rate(pool,&format!("mfa:cancel:{u}"),10).await?;let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}sqlx::query("DELETE FROM mfa_pending WHERE token_hash=?").bind(t).execute(&mut *tx).await?;tx.commit().await?;Ok(())}
pub async fn activate(pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,proof:&str)->Result<Vec<String>>{let u=user_for_token(pool,t).await?;rate(pool,&format!("mfa:confirm:{u}"),5).await?;let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}let p:Option<(String,Vec<u8>)>=sqlx::query_as("SELECT id,sealed FROM mfa_pending WHERE user_id=? AND token_hash=? AND expires_at>unixepoch()").bind(&u).bind(t).fetch_optional(&mut *tx).await?;let (fid,blob)=p.ok_or(Error::MfaStateChanged)?;let c=matched(&unseal(k,&u,&fid,&blob)?,proof.trim())?.ok_or(Error::MfaInvalid)?;let n=sqlx::query("INSERT INTO mfa_factors(user_id,id,sealed,last_counter) SELECT ?,?,?,? WHERE ? BETWEEN unixepoch()/30-1 AND unixepoch()/30+1 AND NOT EXISTS(SELECT 1 FROM mfa_factors WHERE user_id=?)").bind(&u).bind(&fid).bind(blob).bind(c).bind(c).bind(&u).execute(&mut *tx).await?.rows_affected();if n!=1{return Err(Error::MfaInvalid);}let codes=new_recovery(&mut tx,&fid).await?;sqlx::query("DELETE FROM mfa_pending WHERE user_id=?").bind(&u).execute(&mut *tx).await?;event(&mut tx,&u,"enabled").await?;invalidate(&mut tx,&u).await?;tx.commit().await?;Ok(codes)}
pub async fn change(pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,password:String,proof:&str,rotate:bool)->Result<Vec<String>>{let u=user_for_token(pool,t).await?;rate(pool,&format!("mfa:change:{u}"),5).await?;let h=crate::reauth::prepare(pool,t,&u,"mfa_change",password).await?;let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}crate::reauth::consume(&mut tx,t,&u,"mfa_change",&h).await?;if !consume(&mut tx,&u,k,Some(proof)).await?{return Err(Error::MfaStateChanged);}let codes=if rotate{let fid:String=sqlx::query_scalar("SELECT id FROM mfa_factors WHERE user_id=?").bind(&u).fetch_one(&mut *tx).await?;sqlx::query("DELETE FROM mfa_recovery WHERE factor_id=?").bind(&fid).execute(&mut *tx).await?;let codes=new_recovery(&mut tx,&fid).await?;event(&mut tx,&u,"recovery_rotated").await?;codes}else{sqlx::query("DELETE FROM mfa_factors WHERE user_id=?").bind(&u).execute(&mut *tx).await?;event(&mut tx,&u,"disabled").await?;Vec::new()};invalidate(&mut tx,&u).await?;tx.commit().await?;Ok(codes)}
pub async fn change_password(pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,old:String,new:String,proof:Option<&str>)->Result<()> {let u=user_for_token(pool,t).await?;rate(pool,&format!("password:{u}"),5).await?;if old==new{return Err(Error::Invalid);}let h=password_for(pool,&u,old).await?;let replacement=hash_password(new).await?;let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}password_still(&mut tx,&u,&h).await?;consume(&mut tx,&u,k,proof).await?;let sid:String=sqlx::query_scalar("SELECT id FROM session_metadata WHERE token_hash=?").bind(t).fetch_one(&mut *tx).await?;sqlx::query("UPDATE users SET password_hash=? WHERE id=?").bind(replacement).bind(&u).execute(&mut *tx).await?;sqlx::query("INSERT INTO session_events(user_id,session_id,kind) VALUES(?,?,'password_changed')").bind(&u).bind(sid).execute(&mut *tx).await?;tx.commit().await?;Ok(())}
const INITIAL_PASSWORD_ELIGIBLE:&str="telegram_only=1 AND email_verified=1 AND email IS NOT NULL AND deleted_at IS NULL
    AND deletion_due_at IS NULL AND EXISTS(SELECT 1 FROM telegram_links WHERE user_id=users.id)
    AND NOT EXISTS(SELECT 1 FROM admin_suspensions WHERE user_id=users.id)";
async fn initial_password_user(pool:&SqlitePool,t:&[u8])->Result<String>{
    let u=user_for_token(pool,t).await?;
    let eligible=format!("SELECT id FROM users WHERE id=? AND {INITIAL_PASSWORD_ELIGIBLE}");
    sqlx::query_scalar(&eligible).bind(&u).fetch_optional(pool).await?.ok_or(Error::ScopeDenied)
}
fn password_setup_digest(t:&[u8],proof:&str)->Vec<u8>{
    digest(&format!("velora:initial-password:v1:{}:{proof}",hex(t)))
}
/// Exchange the one-time email code for a proof used only to set this session's first password.
pub async fn verify_initial_password(pool:&SqlitePool,t:&[u8],email_code:String)->Result<Value>{
    let u=initial_password_user(pool,t).await?;
    rate(pool,&format!("password-verify:{u}"),8).await?;
    let proof=crate::reauth::prepare(pool,t,&u,"password_set",email_code).await?;
    if !matches!(&proof,crate::reauth::Proof::Email(_)){return Err(Error::ScopeDenied);}
    let credential=hex(&random::<32>());
    let mut tx=writer(pool).await?;
    if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}
    crate::reauth::consume(&mut tx,t,&u,"password_set",&proof).await?;
    let eligible=format!("SELECT id FROM users WHERE id=? AND {INITIAL_PASSWORD_ELIGIBLE}");
    if sqlx::query_scalar::<_,String>(&eligible).bind(&u).fetch_optional(&mut *tx).await?.is_none(){
        return Err(Error::ScopeDenied);
    }
    sqlx::query("INSERT INTO initial_password_proofs(token_hash,proof_hash,expires_at) VALUES(?,?,unixepoch()+300)
        ON CONFLICT(token_hash) DO UPDATE SET proof_hash=excluded.proof_hash,expires_at=excluded.expires_at")
        .bind(t).bind(password_setup_digest(t,&credential)).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"ok":true,"proof":credential,"expires_in":300}))
}
/// Turn an existing, verified Telegram identity into a dual sign-in account.
pub async fn set_initial_password(pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,proof:&str,new:String,mfa_proof:Option<&str>)->Result<()> {
    let u=initial_password_user(pool,t).await?;
    rate(pool,&format!("password-set:{u}"),8).await?;
    if proof.len()!=64||!proof.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){
        return Err(Error::PasswordIncorrect);
    }
    let hash=password_setup_digest(t,proof);
    let ready:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM initial_password_proofs
        WHERE token_hash=? AND proof_hash=? AND expires_at>unixepoch())")
        .bind(t).bind(&hash).fetch_one(pool).await?;
    if ready!=1{return Err(Error::PasswordIncorrect);}
    let replacement=hash_password(new).await?;
    let mut tx=writer(pool).await?;
    if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}
    if sqlx::query("DELETE FROM initial_password_proofs WHERE token_hash=? AND proof_hash=? AND expires_at>unixepoch()")
        .bind(t).bind(hash).execute(&mut *tx).await?.rows_affected()!=1{
        return Err(Error::PasswordIncorrect);
    }
    consume(&mut tx,&u,k,mfa_proof).await?;
    let sid:String=sqlx::query_scalar("SELECT id FROM session_metadata WHERE token_hash=?")
        .bind(t).fetch_one(&mut *tx).await?;
    let update=format!("UPDATE users SET password_hash=?,telegram_only=0 WHERE id=? AND {INITIAL_PASSWORD_ELIGIBLE}");
    if sqlx::query(&update).bind(replacement).bind(&u).execute(&mut *tx).await?.rows_affected()!=1{
        return Err(Error::ScopeDenied);
    }
    sqlx::query("DELETE FROM telegram_oidc_grants WHERE telegram_id IN (SELECT telegram_id FROM telegram_links WHERE user_id=?)")
        .bind(&u).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO session_events(user_id,session_id,kind) VALUES(?,?,'password_changed')")
        .bind(&u).bind(sid).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
pub async fn developer_issue(
    pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,label:&str,scope:&str,proof:Option<&str>,
)->Result<Value> {
    developer_issue_inner(pool,t,k,label,scope,proof,None).await
}

/// A single-use approval is redeemed only by the authenticated key owner with live MFA.
/// The approved scope must equal the request. The key is returned here once; the approval
/// stores only the resulting key's public identifier, never the secret/hash.
pub async fn developer_issue_approved(
    pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,label:&str,scope:&str,proof:Option<&str>,approval:Uuid,
)->Result<Value> {
    developer_issue_inner(pool,t,k,label,scope,proof,Some(approval)).await
}

async fn developer_issue_inner(
    pool:&SqlitePool,t:&[u8],k:Option<&[u8;32]>,label:&str,scope:&str,proof:Option<&str>,approval:Option<Uuid>,
)->Result<Value> {
    if !(1..=48).contains(&label.trim().chars().count()) || label.chars().any(char::is_control) ||
        !matches!(scope,"accounts:read"|"history:read") {
        return Err(Error::Invalid);
    }
    let u=user_for_token(pool,t).await?;
    rate(pool,&format!("dev-key:{u}"),5).await?;
    let mut tx=writer(pool).await?;
    if actor(&mut tx,t).await?!=u {return Err(Error::Unauthorized);}
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM developer_keys WHERE user_id=? AND revoked_at IS NULL AND expires_at>unixepoch()")
        .bind(&u).fetch_one(&mut *tx).await?;
    if n>=5 {return Err(Error::Limit);}
    if let Some(approval)=approval {
        let eligible:i64=sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM developer_key_approvals a JOIN users u ON a.user_id=u.id
             JOIN mfa_factors f ON f.user_id=u.id WHERE a.id=? AND a.user_id=? AND a.scope=?
             AND a.status='pending' AND a.expires_at>unixepoch() AND a.approved_by<>a.user_id
             AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL AND u.telegram_only=0
             AND u.email IS NOT NULL AND u.email_verified=1
             AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id))")
            .bind(approval.to_string()).bind(&u).bind(scope).fetch_one(&mut *tx).await?;
        if eligible!=1 {return Err(Error::ScopeDenied);}
        if !proof.is_some_and(|s|s.len()==6 && s.bytes().all(|b|b.is_ascii_digit())) {
            return Err(Error::MfaRequired);
        }
        if !consume(&mut tx,&u,k,proof).await? {return Err(Error::MfaRequired);}
    } else {
        consume(&mut tx,&u,k,proof).await?;
    }
    let token=format!("vdev_{}",hex(&random::<32>()));
    let kid=id();
    let expires:String=sqlx::query_scalar(
        "INSERT INTO developer_keys(id,user_id,label,scope,token_hash,expires_at) VALUES(?,?,?,?,?,unixepoch()+2592000)
         RETURNING strftime('%Y-%m-%dT%H:%M:%SZ',expires_at,'unixepoch')")
        .bind(&kid).bind(&u).bind(label.trim()).bind(scope).bind(digest(&token)).fetch_one(&mut *tx).await?;
    if let Some(approval)=approval {
        let changed=sqlx::query("UPDATE developer_key_approvals SET status='redeemed',finished_at=unixepoch(),redeemed_key_id=?
            WHERE id=? AND user_id=? AND scope=? AND status='pending' AND expires_at>unixepoch()")
            .bind(&kid).bind(approval.to_string()).bind(&u).bind(scope).execute(&mut *tx).await?.rows_affected();
        if changed!=1 {return Err(Error::ScopeDenied);}
    }
    tx.commit().await?;
    Ok(json!({"id":kid,"key":token,"expires_at":expires}))
}
pub async fn developer_snapshot(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let raw:String=sqlx::query_scalar(include_str!("../queries/developer_snapshot.sql")).bind(u).fetch_one(&mut *tx).await?;tx.commit().await?;serde_json::from_str(&raw).map_err(|_|Error::Invalid)}
pub async fn developer_revoke(pool:&SqlitePool,t:&[u8],kid:Uuid)->Result<()> {let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;if sqlx::query("UPDATE developer_keys SET revoked_at=COALESCE(revoked_at,unixepoch()) WHERE user_id=? AND id=?").bind(u).bind(kid.to_string()).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::NotFound);}tx.commit().await?;Ok(())}
async fn developer_usage(tx:&mut Tx<'_>,kid:&str,endpoint:&str,allowed:bool)->Result<()> {
    sqlx::query("INSERT INTO developer_key_usage(key_id,bucket_start,endpoint,success_count,scope_denied_count,last_seen_at)
        VALUES(?,unixepoch()/3600*3600,?,?,?,unixepoch())
        ON CONFLICT(key_id,bucket_start,endpoint) DO UPDATE SET
          success_count=success_count+excluded.success_count,
          scope_denied_count=scope_denied_count+excluded.scope_denied_count,
          last_seen_at=max(last_seen_at,excluded.last_seen_at)")
        .bind(kid).bind(endpoint).bind(if allowed {1_i64} else {0}).bind(if allowed {0_i64} else {1})
        .execute(&mut **tx).await?;
    Ok(())
}

pub async fn developer_read(pool:&SqlitePool,token:&str,scope:&str)->Result<Value> {
    if token.len()!=69 || !token.starts_with("vdev_") || !token[5..].bytes().all(|b|b.is_ascii_hexdigit()) {
        return Err(Error::Unauthorized);
    }
    let (endpoint,q)=match scope {
        "accounts:read"=>("accounts",include_str!("../queries/developer_accounts.sql")),
        "history:read"=>("history",include_str!("../queries/developer_history.sql")),
        _=>return Err(Error::ScopeDenied),
    };
    rate(pool,"developer_read:global",300).await?;
    let mut tx=writer(pool).await?;
    let (kid,u,granted):(String,String,String)=sqlx::query_as(
        "SELECT k.id,k.user_id,k.scope FROM developer_keys k JOIN users u ON u.id=k.user_id
         WHERE k.token_hash=? AND k.revoked_at IS NULL AND k.expires_at>unixepoch()
         AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
         AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)")
        .bind(digest(token)).fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;
    if granted!=scope {
        developer_usage(&mut tx,&kid,endpoint,false).await?;
        tx.commit().await?;
        return Err(Error::ScopeDenied);
    }
    let raw:String=sqlx::query_scalar(q).bind(u).fetch_one(&mut *tx).await?;
    let data=serde_json::from_str(&raw).map_err(|_|Error::Invalid)?;
    developer_usage(&mut tx,&kid,endpoint,true).await?;
    tx.commit().await?;
    Ok(data)
}
pub(crate) async fn cleanup_tx(tx:&mut Transaction<'_,Sqlite>)->Result<()>{sqlx::query("DELETE FROM initial_password_proofs WHERE expires_at<=unixepoch()").execute(&mut **tx).await?;sqlx::query("DELETE FROM owner_recovery_codes WHERE expires_at<=unixepoch()").execute(&mut **tx).await?;sqlx::query("DELETE FROM mfa_pending WHERE expires_at<=unixepoch()").execute(&mut **tx).await?;sqlx::query("DELETE FROM mfa_events WHERE created_at<unixepoch()-2592000").execute(&mut **tx).await?;sqlx::query("DELETE FROM developer_key_usage WHERE bucket_start < (unixepoch()/3600-167)*3600").execute(&mut **tx).await?;sqlx::query("DELETE FROM developer_keys WHERE expires_at<unixepoch()-2592000").execute(&mut **tx).await?;Ok(())}
#[cfg(test)]mod tests{use super::*;#[test]fn rfc4226(){assert_eq!(code(b"12345678901234567890",0),"755224");assert_eq!(code(b"12345678901234567890",1),"287082");}#[test]fn encrypted_seed_is_bound_to_factor(){let u=id();let f=id();let k=[7;32];let s=[1;20];let b=seal(Some(&k),&u,&f,&s).unwrap();assert_eq!(unseal(Some(&k),&u,&f,&b).unwrap(),s);assert!(unseal(Some(&k),&u,&id(),&b).is_err());assert!(unseal(None,&u,&f,&b).is_err());}}
#[cfg(test)]
mod live_tests {
 use super::*;
 #[tokio::test]
 async fn mfa_enrollment_and_recovery() {
  let dir=std::env::temp_dir().join(format!("velora-mfa-port-{}",id()));std::fs::create_dir(&dir).unwrap();let pool=open(&dir.join("db.sqlite3")).await.unwrap();let key=[9;32];let r=register_user(&pool,"alice","long-password-test".into()).await.unwrap();let t=digest(r["token"].as_str().unwrap());let user=user_for_token(&pool,&t).await.unwrap();begin(&pool,&t,Some(&key),"long-password-test".into()).await.unwrap();let (fid,blob):(String,Vec<u8>)=sqlx::query_as("SELECT id,sealed FROM mfa_pending WHERE user_id=?").bind(&user).fetch_one(&pool).await.unwrap();let seed=unseal(Some(&key),&user,&fid,&blob).unwrap();let c=code(&seed,counter().unwrap());let codes=activate(&pool,&t,Some(&key),&c).await.unwrap();assert_eq!(codes.len(),8);assert!(matches!(status(&pool,&t).await,Err(Error::Unauthorized)));assert!(matches!(login(&pool,Some(&key),"alice","long-password-test".into(),None).await,Err(Error::MfaRequired)));assert!(matches!(login(&pool,None,"alice","long-password-test".into(),Some(&codes[0])).await,Err(Error::MfaUnavailable)));let r=login(&pool,Some(&key),"alice","long-password-test".into(),Some(&codes[0])).await.unwrap();let t=digest(r["token"].as_str().unwrap());assert_eq!(status(&pool,&t).await.unwrap()["recovery_remaining"],7);assert!(matches!(login(&pool,Some(&key),"alice","long-password-test".into(),Some(&codes[0])).await,Err(Error::MfaInvalid)));let new=change(&pool,&t,Some(&key),"long-password-test".into(),&codes[1],true).await.unwrap();assert_eq!(new.len(),8);pool.close().await;std::fs::remove_dir_all(dir).unwrap();
 }
}

#[cfg(test)]
mod control_tests {
    use super::*;

    #[tokio::test]
    async fn control_step_up_rejects_recovery_and_replays() {
        let dir=std::env::temp_dir().join(format!("velora-control-totp-{}",id()));
        std::fs::create_dir(&dir).unwrap();
        let pool=open(&dir.join("db.sqlite3")).await.unwrap();
        let key=[14;32];
        let password = "long-control-test-passphrase";
        let r=register_user(&pool,"control_test",password.into()).await.unwrap();
        let token=digest(r["token"].as_str().unwrap());
        let user=user_for_token(&pool,&token).await.unwrap();
        begin(&pool,&token,Some(&key),password.into()).await.unwrap();
        let (factor_id,blob):(String,Vec<u8>)=sqlx::query_as(
            "SELECT id,sealed FROM mfa_pending WHERE user_id=?",
        ).bind(&user).fetch_one(&pool).await.unwrap();
        let seed=unseal(Some(&key),&user,&factor_id,&blob).unwrap();
        let codes=activate(&pool,&token,Some(&key),&code(&seed,counter().unwrap())).await.unwrap();
        let r=login(&pool,Some(&key),"control_test",password.into(),Some(&codes[0])).await.unwrap();
        let token=digest(r["token"].as_str().unwrap());
        let proof=prepare_control_password(&pool,&user,password.into()).await.unwrap();
        let mut tx=writer(&pool).await.unwrap();
        assert!(matches!(consume_control_password_and_totp(
            &mut tx,&token,&user,Some(&key),proof,&codes[1],
        ).await,Err(Error::MfaInvalid)));
        tx.rollback().await.unwrap();
        let next=code(&seed,counter().unwrap()+1);
        let proof=prepare_control_password(&pool,&user,password.into()).await.unwrap();
        let mut tx=writer(&pool).await.unwrap();
        assert_eq!(consume_control_password_and_totp(
            &mut tx,&token,&user,Some(&key),proof,&next,
        ).await.unwrap(),factor_id);
        tx.commit().await.unwrap();
        let proof=prepare_control_password(&pool,&user,password.into()).await.unwrap();
        let mut tx=writer(&pool).await.unwrap();
        assert!(matches!(consume_control_password_and_totp(
            &mut tx,&token,&user,Some(&key),proof,&next,
        ).await,Err(Error::MfaInvalid)));
        tx.rollback().await.unwrap();
        pool.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod developer_approval_tests {
    use super::*;

    #[tokio::test]
    async fn developer_approval_needs_its_specific_owner_scope_and_fresh_totp() {
        let dir=std::env::temp_dir().join(format!("velora-developer-approval-{}",id()));
        std::fs::create_dir(&dir).unwrap();
        let db=open(&dir.join("test.sqlite")).await.unwrap();
        let key=[21;32];
        let password="never-use-this-password";
        let recipient=register_user(&db,"approval_recipient",password.into()).await.unwrap();
        let token=digest(recipient["token"].as_str().unwrap());
        let user=user_for_token(&db,&token).await.unwrap();
        sqlx::query("UPDATE users SET email='a@example.test',email_verified=1 WHERE id=?")
            .bind(&user).execute(&db).await.unwrap();
        begin(&db,&token,Some(&key),password.into()).await.unwrap();
        let (fid,blob):(String,Vec<u8>)=sqlx::query_as("SELECT id,sealed FROM mfa_pending WHERE user_id=?")
            .bind(&user).fetch_one(&db).await.unwrap();
        let seed=unseal(Some(&key),&user,&fid,&blob).unwrap();
        let recovery=activate(&db,&token,Some(&key),&code(&seed,counter().unwrap())).await.unwrap();
        let active=login(&db,Some(&key),"approval_recipient",password.into(),Some(&recovery[0])).await.unwrap();
        let owner_session=digest(active["token"].as_str().unwrap());
        let bystander=register_user(&db,"approval_bystander",password.into()).await.unwrap();
        let other_session=digest(bystander["token"].as_str().unwrap());
        let approval=Uuid::new_v4();
        let expired=Uuid::new_v4();
        for (id,scope,start,end) in [
            (approval,"accounts:read",0,3600),(expired,"history:read",-200,-1),
        ] {
            sqlx::query("INSERT INTO developer_key_approvals(id,user_id,approved_by,scope,created_at,expires_at)
                VALUES(?,?,'different-author',?,unixepoch()+?,unixepoch()+?)")
                .bind(id.to_string()).bind(&user).bind(scope).bind(start).bind(end).execute(&db).await.unwrap();
        }
        let own=developer_snapshot(&db,&owner_session).await.unwrap();
        assert_eq!(own["approvals"][0]["id"],approval.to_string());
        assert_eq!(own["approvals"].as_array().unwrap().len(),1);
        assert!(developer_snapshot(&db,&other_session).await.unwrap()["approvals"].as_array().unwrap().is_empty());
        let fresh=code(&seed,counter().unwrap()+1);
        assert!(matches!(developer_issue_approved(&db,&other_session,Some(&key),"Other","accounts:read",Some(&fresh),approval).await,Err(Error::ScopeDenied)));
        assert!(matches!(developer_issue_approved(&db,&owner_session,Some(&key),"Own","history:read",Some(&fresh),approval).await,Err(Error::ScopeDenied)));
        assert!(matches!(developer_issue_approved(&db,&owner_session,Some(&key),"Own","history:read",Some(&fresh),expired).await,Err(Error::ScopeDenied)));
        assert!(matches!(developer_issue_approved(&db,&owner_session,Some(&key),"Own","accounts:read",None,approval).await,Err(Error::MfaRequired)));
        let issued=developer_issue_approved(&db,&owner_session,Some(&key),"Own","accounts:read",Some(&fresh),approval).await.unwrap();
        let secret=issued["key"].as_str().unwrap();
        assert!(secret.starts_with("vdev_"));
        assert!(!developer_snapshot(&db,&owner_session).await.unwrap().to_string().contains(secret));
        assert!(matches!(developer_issue_approved(&db,&owner_session,Some(&key),"Own","accounts:read",Some(&fresh),approval).await,Err(Error::ScopeDenied)));
        let row:(String,String)=sqlx::query_as("SELECT status,redeemed_key_id FROM developer_key_approvals WHERE id=?")
            .bind(approval.to_string()).fetch_one(&db).await.unwrap();
        assert_eq!(row,("redeemed".to_owned(),issued["id"].as_str().unwrap().to_owned()));
        assert!(developer_read(&db,secret,"accounts:read").await.is_ok());
        db.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
