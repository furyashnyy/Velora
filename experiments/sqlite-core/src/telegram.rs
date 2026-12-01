//! Telegram linking and Mini App consent/session store. Bot transport still belongs to the HTTP server.
use super::*;
use crate::{auth,personal::{actor,value}};
use serde_json::{Value,json};
use hmac::{Hmac,Mac};
use sha2::Sha256;
use std::{collections::BTreeMap,time::{SystemTime,UNIX_EPOCH}};
type Hmac256=Hmac<Sha256>;
const TTL:u64=300;
fn decode_mac(s:&str)->Option<Vec<u8>>{
    if s.len()!=64||!s.bytes().all(|b|b.is_ascii_hexdigit()){return None;}
    s.as_bytes().chunks_exact(2).map(|p|u8::from_str_radix(std::str::from_utf8(p).ok()?,16).ok()).collect()
}
fn verify(raw:&str,bot:&str,now:u64)->Option<(i64,Vec<u8>)>{verify_with_ttl(raw,bot,now,TTL)}
fn verify_with_ttl(raw:&str,bot:&str,now:u64,max_age:u64)->Option<(i64,Vec<u8>)>{
    if raw.is_empty()||raw.len()>8192{return None;}
    // Reject malformed percent encoding and invalid UTF-8 rather than accepting lossy aliases.
    let bytes=raw.as_bytes();let mut i=0;
    while i<bytes.len(){if bytes[i]==b'%' {if i+2>=bytes.len()||!bytes[i+1].is_ascii_hexdigit()||!bytes[i+2].is_ascii_hexdigit(){return None;}i+=3;}else{i+=1;}}
    let mut fields=BTreeMap::<String,String>::new();
    for (k,v) in url::form_urlencoded::parse(raw.as_bytes()){
        if k.is_empty()||k.len()>64||!k.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')||v.contains('\u{fffd}')||v.contains('\n')||v.contains('\r')||v.contains('\0')||fields.insert(k.into_owned(),v.into_owned()).is_some(){return None;}
    }
    let mac=decode_mac(&fields.remove("hash")?)?;
    let mut key=Hmac256::new_from_slice(b"WebAppData").ok()?;key.update(bot.as_bytes());
    let secret=key.finalize().into_bytes();let mut check=Hmac256::new_from_slice(&secret).ok()?;
    let data=fields.iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>().join("\n");
    check.update(data.as_bytes());check.verify_slice(&mac).ok()?;
    let date=fields.get("auth_date")?.parse::<u64>().ok()?;
    if date>now.saturating_add(30)||now.saturating_sub(date)>max_age{return None;}
    let user:Value=serde_json::from_str(fields.get("user")?).ok()?;
    let id=user.get("id")?.as_i64().filter(|v|*v>0)?;
    if user.get("is_bot").and_then(Value::as_bool)==Some(true){return None;}
    Some((id,mac))
}
fn parse(raw:String)->Result<Value>{serde_json::from_str(&raw).map_err(|_|Error::Invalid)}
pub async fn status(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/telegram_status.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn begin(pool:&SqlitePool,t:&[u8])->Result<Value>{let u=auth::user_for_token(pool,t).await?;auth::rate(pool,&format!("telegram:begin:{u}"),3).await?;let token=auth::hex(&auth::random::<32>());let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}let n:i64=sqlx::query_scalar("SELECT count(*) FROM telegram_links WHERE user_id=?").bind(&u).fetch_one(&mut *tx).await?;if n!=0{return Err(Error::Duplicate);}sqlx::query("INSERT INTO telegram_challenges(user_id,token_hash,expires_at) VALUES(?,?,unixepoch()+300) ON CONFLICT(user_id) DO UPDATE SET token_hash=excluded.token_hash,expires_at=excluded.expires_at,claimed_id=NULL").bind(&u).bind(auth::digest(&token)).execute(&mut *tx).await?;tx.commit().await?;Ok(json!({"command":format!("/link {token}"),"expires_in":300}))}
/// `telegram_id` must originate in the bot's validated private-chat update, never browser input.
pub async fn claim(pool:&SqlitePool,telegram_id:i64,token:&str)->Result<bool>{if telegram_id<=0||token.len()!=64||!token.bytes().all(|b|b.is_ascii_hexdigit()){return Ok(false);}auth::rate(pool,&format!("telegram:link:{telegram_id}"),5).await?;let mut tx=writer(pool).await?;let n=sqlx::query(include_str!("../queries/telegram_claim.sql")).bind(telegram_id).bind(auth::digest(token)).execute(&mut *tx).await?.rows_affected();tx.commit().await?;Ok(n==1)}
pub async fn confirm(pool:&SqlitePool,t:&[u8],telegram_id:i64)->Result<()> {if telegram_id<=0{return Err(Error::Invalid);}let u=auth::user_for_token(pool,t).await?;auth::rate(pool,&format!("telegram:confirm:{u}"),5).await?;let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}let old:Option<i64>=sqlx::query_scalar("SELECT telegram_id FROM telegram_links WHERE user_id=?").bind(&u).fetch_optional(&mut *tx).await?;if old==Some(telegram_id){tx.commit().await?;return Ok(());}let n=sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) SELECT ?,? WHERE EXISTS(SELECT 1 FROM telegram_challenges WHERE user_id=? AND claimed_id=? AND expires_at>unixepoch()) AND NOT EXISTS(SELECT 1 FROM telegram_links WHERE user_id=? OR telegram_id=?)").bind(&u).bind(telegram_id).bind(&u).bind(telegram_id).bind(&u).bind(telegram_id).execute(&mut *tx).await?.rows_affected();if n!=1{return Err(Error::Duplicate);}sqlx::query("DELETE FROM telegram_challenges WHERE user_id=?").bind(&u).execute(&mut *tx).await?;sqlx::query("INSERT INTO telegram_link_events(user_id,event) VALUES(?,'linked')").bind(&u).execute(&mut *tx).await?;sqlx::query("INSERT INTO mini_consents(user_id) VALUES(?) ON CONFLICT DO NOTHING").bind(&u).execute(&mut *tx).await?;event(&mut tx,&u,"enabled").await?;tx.commit().await?;Ok(())}
pub async fn unlink(pool:&SqlitePool,t:&[u8])->Result<()> {let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let passwordless:i64=sqlx::query_scalar("SELECT telegram_only FROM users WHERE id=?").bind(&u).fetch_one(&mut *tx).await?;if passwordless==1{return Err(Error::ScopeDenied);}sqlx::query("DELETE FROM telegram_challenges WHERE user_id=?").bind(&u).execute(&mut *tx).await?;if sqlx::query("DELETE FROM telegram_links WHERE user_id=?").bind(&u).execute(&mut *tx).await?.rows_affected()==1{sqlx::query("INSERT INTO telegram_link_events(user_id,event) VALUES(?,'unlinked')").bind(&u).execute(&mut *tx).await?;}tx.commit().await?;Ok(())}
pub async fn summary(pool:&SqlitePool,telegram_id:i64)->Result<Option<Value>>{auth::rate(pool,&format!("telegram:read:{telegram_id}"),20).await?;let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/telegram_summary.sql")).bind(telegram_id).fetch_optional(pool).await?;raw.map(parse).transpose()}
async fn event(tx:&mut Transaction<'_,Sqlite>,u:&str,kind:&str)->Result<()> {sqlx::query("INSERT INTO mini_access_events(user_id,kind) VALUES(?,?)").bind(u).bind(kind).execute(&mut **tx).await?;Ok(())}
pub async fn settings(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/mini_settings.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn consent(pool:&SqlitePool,t:&[u8],key:Option<&[u8;32]>,action:&str,password:Option<String>,proof:Option<&str>)->Result<Value>{let u=auth::user_for_token(pool,t).await?;auth::rate(pool,&format!("mini:consent:{u}"),5).await?;let expected=match action{"enable"=>Some(crate::reauth::prepare(pool,t,&u,"mini_enable",password.ok_or(Error::Invalid)?).await?),"disable"|"revoke" if password.is_none()&&proof.is_none()=>None,_=>return Err(Error::Invalid)};let mut tx=writer(pool).await?;if actor(&mut tx,t).await?!=u{return Err(Error::Unauthorized);}match action{"enable"=>{crate::reauth::consume(&mut tx,t,&u,"mini_enable",&expected.ok_or(Error::Invalid)?).await?;let n:i64=sqlx::query_scalar("SELECT count(*) FROM telegram_links WHERE user_id=?").bind(&u).fetch_one(&mut *tx).await?;if n==0{return Err(Error::MiniNotLinked);}auth::consume(&mut tx,&u,key,proof).await?;if sqlx::query("INSERT INTO mini_consents(user_id) VALUES(?) ON CONFLICT DO NOTHING").bind(&u).execute(&mut *tx).await?.rows_affected()==1{event(&mut tx,&u,"enabled").await?;}},"disable"=>{let mode:i64=sqlx::query_scalar("SELECT telegram_only FROM users WHERE id=?").bind(&u).fetch_one(&mut *tx).await?;if mode==1{return Err(Error::ScopeDenied);}if sqlx::query("DELETE FROM mini_consents WHERE user_id=?").bind(&u).execute(&mut *tx).await?.rows_affected()==1{event(&mut tx,&u,"disabled").await?;}},"revoke"=>{sqlx::query("DELETE FROM mini_sessions WHERE user_id=?").bind(&u).execute(&mut *tx).await?;event(&mut tx,&u,"revoked").await?;},_=>return Err(Error::Invalid)}let v=value(&mut tx,include_str!("../queries/mini_settings.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub fn verify_init(init_data:&str,bot_token:&str)->Result<(i64,Vec<u8>)>{if bot_token.is_empty(){return Err(Error::Unauthorized);}let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|Error::Unauthorized)?.as_secs();verify(init_data,bot_token,now).ok_or(Error::Unauthorized)}
/// Resume never creates a session. A signed Telegram identity must match the existing bearer.
pub async fn resume(pool:&SqlitePool,token:&str,init_data:&str,bot_token:&str)->Result<Value>{
    if bot_token.is_empty(){return Err(Error::Unauthorized);}
    let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|Error::Unauthorized)?.as_secs();
    let (tid,_)=verify_with_ttl(init_data,bot_token,now,2592000).ok_or(Error::Unauthorized)?;
    auth::rate(pool,&format!("mini:resume:{tid}"),20).await?;
    let row:Option<(i64,i64)>=sqlx::query_as("SELECT l.telegram_id,s.expires_at-unixepoch() FROM mini_sessions s JOIN telegram_links l ON l.user_id=s.user_id JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL").bind(mini_hash(token)?).fetch_optional(pool).await?;
    let (linked,remaining)=row.ok_or(Error::Unauthorized)?;
    if linked!=tid{return Err(Error::Unauthorized);}
    let mut v=email_state(pool,token).await?;
    v["expires_in"]=json!(remaining);
    Ok(v)
}
/// Grant a normal banking session only after signed Telegram identity, verified email and existing MFA.
pub async fn bank_session(pool:&SqlitePool,mini_token:&str,init_data:&str,bot_token:&str,mfa_key:Option<&[u8;32]>,proof:Option<&str>,existing:Option<&str>)->Result<Value>{
    let state=resume(pool,mini_token,init_data,bot_token).await?;
    if state["email_verified"].as_bool()!=Some(true){return Err(Error::ScopeDenied);}
    let u=mini_owner(pool,mini_token).await?;
    auth::rate(pool,&format!("mini:bank:{u}"),8).await?;
    let token=auth::hex(&auth::random::<32>());
    let hash=auth::digest(&token);
    let mini=mini_hash(mini_token)?;
    let mut tx=writer(pool).await?;
    if mini_owner_tx(&mut tx,mini_token).await?!=u{return Err(Error::Unauthorized);}
    let row:Option<(i64,i64)>=sqlx::query_as("SELECT m.expires_at,u.email_verified FROM mini_sessions m JOIN users u ON u.id=m.user_id WHERE m.token_hash=? AND m.expires_at>unixepoch() AND u.deleted_at IS NULL").bind(&mini).fetch_optional(&mut *tx).await?;
    let (parent_expiry,verified)=row.ok_or(Error::Unauthorized)?;
    if verified!=1{return Err(Error::ScopeDenied);}
    if let Some(saved)=existing.filter(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_hexdigit())){
        let remaining:Option<i64>=sqlx::query_scalar("SELECT s.expires_at-unixepoch() FROM sessions s JOIN mini_bank_sessions b ON b.token_hash=s.token_hash WHERE b.mini_token_hash=? AND s.token_hash=? AND s.user_id=? AND s.expires_at>unixepoch() AND s.expires_at<=?").bind(&mini).bind(auth::digest(saved)).bind(&u).bind(parent_expiry).fetch_optional(&mut *tx).await?;
        if let Some(seconds)=remaining{tx.commit().await?;return Ok(json!({"token":saved,"expires_in":seconds}));}
    }
    auth::consume(&mut tx,&u,mfa_key,proof).await?;
    let now:i64=sqlx::query_scalar("SELECT unixepoch()").fetch_one(&mut *tx).await?;
    let expiry=parent_expiry.min(now+auth::web_session_ttl());
    if expiry<=now{return Err(Error::Unauthorized);}
    sqlx::query("DELETE FROM sessions WHERE token_hash IN (SELECT token_hash FROM mini_bank_sessions WHERE mini_token_hash=?)").bind(&mini).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO sessions VALUES(?,?,?)").bind(&hash).bind(&u).bind(expiry).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO mini_bank_sessions(token_hash,mini_token_hash) VALUES(?,?)").bind(&hash).bind(&mini).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"token":token,"expires_in":expiry-now}))
}
pub async fn exchange(pool:&SqlitePool,init_data:&str,bot_token:&str)->Result<Value>{let (tid,proof)=verify_init(init_data,bot_token)?;auth::rate(pool,&format!("mini:exchange:{tid}"),5).await?;let mut tx=writer(pool).await?;let linked:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM telegram_links WHERE telegram_id=?)").bind(tid).fetch_one(&mut *tx).await?;if linked==0{return Err(Error::MiniNotLinked);}let u:String=sqlx::query_scalar("SELECT l.user_id FROM telegram_links l JOIN mini_consents c ON c.user_id=l.user_id JOIN users u ON u.id=l.user_id AND u.deleted_at IS NULL WHERE l.telegram_id=?").bind(tid).fetch_optional(&mut *tx).await?.ok_or(Error::MiniNotEnabled)?;if sqlx::query("INSERT INTO mini_proofs VALUES(?,unixepoch()+600) ON CONFLICT DO NOTHING").bind(proof).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::MiniReplay);}let token=format!("vmini_{}",auth::hex(&auth::random::<32>()));sqlx::query("INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+?)").bind(auth::digest(&token)).bind(&u).bind(auth::mini_session_ttl()).execute(&mut *tx).await?;event(&mut tx,&u,"exchanged").await?;tx.commit().await?;Ok(json!({"token":token,"expires_in":auth::mini_session_ttl(),"scope":"mini:read"}))}
/// New Telegram-only account. One Telegram identity can own exactly one Velora account.
pub async fn register_telegram(pool:&SqlitePool,init_data:&str,bot_token:&str,username:&str)->Result<Value>{
    let (tid,proof)=verify_init(init_data,bot_token)?;
    auth::rate(pool,&format!("mini:register:{tid}"),3).await?;
    let name=username.trim();
    if !(3..=32).contains(&name.len())||!name.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_'){return Err(Error::Invalid);}
    let secret=format!("velora-tg-{}",auth::hex(&auth::random::<24>()));
    let hash=auth::hash_password(secret).await?;
    let token=format!("vmini_{}",auth::hex(&auth::random::<32>()));
    let mut tx=writer(pool).await?;
    let linked:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM telegram_links WHERE telegram_id=?)").bind(tid).fetch_one(&mut *tx).await?;
    if linked!=0{return Err(Error::Duplicate);}
    if sqlx::query("INSERT INTO mini_proofs VALUES(?,unixepoch()+600) ON CONFLICT DO NOTHING").bind(proof).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::MiniReplay);}
    let web_placeholder=auth::digest(&auth::hex(&auth::random::<32>()));
    let reg=super::register_in_tx(&mut tx,name,&hash,&web_placeholder).await?;
    sqlx::query("UPDATE users SET telegram_only=1 WHERE id=?").bind(&reg.user_id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(&reg.user_id).execute(&mut *tx).await?;
    let n=sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) SELECT ?,? WHERE NOT EXISTS(SELECT 1 FROM telegram_links WHERE user_id=? OR telegram_id=?)").bind(&reg.user_id).bind(tid).bind(&reg.user_id).bind(tid).execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(Error::Duplicate);}
    sqlx::query("INSERT INTO telegram_link_events(user_id,event) VALUES(?,'linked')").bind(&reg.user_id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO mini_consents(user_id) VALUES(?)").bind(&reg.user_id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+?)").bind(auth::digest(&token)).bind(&reg.user_id).bind(auth::mini_session_ttl()).execute(&mut *tx).await?;
    event(&mut tx,&reg.user_id,"exchanged").await?;
    tx.commit().await?;
    Ok(json!({"token":token,"expires_in":auth::mini_session_ttl(),"scope":"mini:read"}))
}
/// Owner-only console session. Authorization (env allowlist) is checked by the HTTP layer.
pub async fn owner_session(pool:&SqlitePool,telegram_id:i64)->Result<Value>{
    if telegram_id<=0{return Err(Error::Invalid);}
    auth::rate(pool,&format!("mini:owner:{telegram_id}"),6).await?;
    let token=format!("vown_{}",auth::hex(&auth::random::<32>()));
    let mut tx=writer(pool).await?;
    sqlx::query("DELETE FROM owner_sessions WHERE expires_at<=unixepoch()").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO owner_sessions(token_hash,telegram_id,expires_at) VALUES(?,?,unixepoch()+900)").bind(auth::digest(&token)).bind(telegram_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"token":token,"expires_in":900,"scope":"owner:read"}))
}
/// Exchange fresh, signed Telegram WebApp data for a separate short-lived
/// administration session. The HTTP layer must verify the configured allowlist.
pub async fn owner_exchange(pool:&SqlitePool, init_data:&str, bot_token:&str, expected_id:i64)->Result<Value>{
    let (id,proof)=verify_init(init_data,bot_token)?;
    if id!=expected_id || id<=0 {return Err(Error::Unauthorized);}
    auth::rate(pool,&format!("mini:owner:{id}"),6).await?;
    let token=format!("vown_{}",auth::hex(&auth::random::<32>()));
    let proof=auth::digest(&format!("owner:{}",auth::hex(&proof)));
    let mut tx=writer(pool).await?;
    if sqlx::query("INSERT INTO mini_proofs VALUES(?,unixepoch()+600) ON CONFLICT DO NOTHING").bind(proof).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::MiniReplay);}
    sqlx::query("DELETE FROM owner_sessions WHERE expires_at<=unixepoch()").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO owner_sessions(token_hash,telegram_id,expires_at) VALUES(?,?,unixepoch()+900)").bind(auth::digest(&token)).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"token":token,"expires_in":900,"scope":"owner:admin"}))
}
pub async fn owner_identity(pool:&SqlitePool,token:&str)->Result<i64>{
    if token.len()!=69||!token.starts_with("vown_")||!token[5..].bytes().all(|b|b.is_ascii_hexdigit()){return Err(Error::Unauthorized);}
    sqlx::query_scalar("SELECT telegram_id FROM owner_sessions WHERE token_hash=? AND expires_at>unixepoch()").bind(auth::digest(token)).fetch_optional(pool).await?.ok_or(Error::Unauthorized)
}
pub async fn owner_logout(pool:&SqlitePool,token:&str)->Result<bool>{
    if token.len()!=69||!token.starts_with("vown_"){return Ok(false);}
    let mut tx=writer(pool).await?;
    let n=sqlx::query("DELETE FROM owner_sessions WHERE token_hash=?").bind(auth::digest(token)).execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;Ok(n==1)
}
fn mini_hash(token:&str)->Result<Vec<u8>>{if token.len()!=70||!token.starts_with("vmini_")||!token[6..].bytes().all(|b|b.is_ascii_hexdigit()){return Err(Error::Unauthorized);}Ok(auth::digest(token))}
pub async fn read(pool:&SqlitePool,token:&str,view:&str)->Result<Value>{let h=mini_hash(token)?;let mut tx=writer(pool).await?;let u:String=sqlx::query_scalar("SELECT user_id FROM mini_sessions WHERE token_hash=? AND expires_at>unixepoch()").bind(h).fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;let n:i64=sqlx::query_scalar(include_str!("../queries/throttle.sql")).bind(format!("mini:read:{u}")).fetch_one(&mut *tx).await?;if n>60{tx.commit().await?;return Err(Error::RateLimited);}let mut v=match view{"home"=>{let mut v=value(&mut tx,include_str!("../queries/accounts_network.sql"),&u).await?;v["unread"]=value(&mut tx,include_str!("../queries/inbox_snapshot.sql"),&u).await?["unread"].clone();v},"cards"=>value(&mut tx,include_str!("../queries/mini_cards.sql"),&u).await?,"history"=>value(&mut tx,include_str!("../queries/mini_history.sql"),&u).await?,"notifications"=>{let mut v=value(&mut tx,include_str!("../queries/inbox_snapshot.sql"),&u).await?;if let Some(items)=v["items"].as_array_mut(){for x in items{if let Some(o)=x.as_object_mut(){o.remove("ticket");o.remove("event_id");}}}v},_=>return Err(Error::Invalid)};v["simulation"]=json!(true);let row:(Option<String>,i64)=sqlx::query_as("SELECT email,email_verified FROM users WHERE id=? AND deleted_at IS NULL").bind(&u).fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;v["email"]=json!(row.0);v["email_verified"]=json!(row.1==1);let now:String=sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')").fetch_one(&mut *tx).await?;v["as_of"]=json!(now);tx.commit().await?;Ok(v)}
const MINI_OWNER_SQL:&str="SELECT s.user_id FROM mini_sessions s JOIN telegram_links l ON l.user_id=s.user_id JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL";
async fn mini_owner(pool:&SqlitePool,token:&str)->Result<String>{
    sqlx::query_scalar(MINI_OWNER_SQL).bind(mini_hash(token)?).fetch_optional(pool).await?.ok_or(Error::Unauthorized)
}
async fn mini_owner_tx(tx:&mut Transaction<'_,Sqlite>,token:&str)->Result<String>{
    sqlx::query_scalar(MINI_OWNER_SQL).bind(mini_hash(token)?).fetch_optional(&mut **tx).await?.ok_or(Error::Unauthorized)
}
fn attachment_hash(user:&str,email:&str,code:&str)->Vec<u8>{
    auth::digest(&format!("velora:mini:attach:{user}:{email}:{code}"))
}
pub async fn email_state(pool:&SqlitePool,token:&str)->Result<Value>{
    let u=mini_owner(pool,token).await?;
    let row:(Option<String>,i64,Option<i64>)=sqlx::query_as("SELECT CASE WHEN u.email_verified=1 THEN u.email ELSE COALESCE(c.email,u.email) END,u.email_verified,CASE WHEN c.delivered_at IS NOT NULL THEN c.expires_at-unixepoch() ELSE NULL END FROM users u LEFT JOIN mini_email_challenges c ON c.user_id=u.id AND c.expires_at>unixepoch() WHERE u.id=? AND u.deleted_at IS NULL")
        .bind(&u).fetch_optional(pool).await?.ok_or(Error::Unauthorized)?;
    Ok(json!({"email":row.0,"email_verified":row.1==1,"challenge_expires_in":row.2}))
}
pub async fn attach_email(pool:&SqlitePool,token:&str,email:&str)->Result<(Value,String)>{
    let u=mini_owner(pool,token).await?;
    let email=super::email_auth::normalize_email(email).ok_or(Error::Invalid)?;
    auth::rate(pool,&format!("mini:email:{u}"),5).await?;
    auth::rate(pool,&format!("mini:address:{email}"),5).await?;
    let code=format!("{:06}",u32::from_le_bytes(auth::random::<4>())%1_000_000);
    let mut tx=writer(pool).await?;
    if mini_owner_tx(&mut tx,token).await?!=u{return Err(Error::Unauthorized);}
    let verified:i64=sqlx::query_scalar("SELECT email_verified FROM users WHERE id=?").bind(&u).fetch_one(&mut *tx).await?;
    if verified!=0{return Err(Error::Unauthorized);}
    let taken:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email=? AND id<>?)").bind(&email).bind(&u).fetch_one(&mut *tx).await?;
    if taken!=0{return Err(Error::EmailUnavailable);}
    let recent:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mini_email_challenges WHERE user_id=? AND created_at>unixepoch()-60)").bind(&u).fetch_one(&mut *tx).await?;
    if recent!=0{return Err(Error::RateLimited);}
    sqlx::query("INSERT INTO mini_email_challenges(user_id,email,code_hash,expires_at) VALUES(?,?,?,unixepoch()+900) ON CONFLICT(user_id) DO UPDATE SET email=excluded.email,code_hash=excluded.code_hash,expires_at=excluded.expires_at,attempts=0,created_at=unixepoch(),delivered_at=NULL")
        .bind(&u).bind(&email).bind(attachment_hash(&u,&email,&code)).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok((json!({"email":email,"email_verified":false,"expires_in":900}),code))
}
/// Complete only the exact pending challenge submitted to SMTP. Never mark a newer code.
pub async fn finish_email_delivery(pool:&SqlitePool,token:&str,email:&str,code:&str,accepted:bool)->Result<bool>{
    let u=mini_owner(pool,token).await?;
    let email=super::email_auth::normalize_email(email).ok_or(Error::Invalid)?;
    let hash=attachment_hash(&u,&email,code);
    let mut tx=writer(pool).await?;
    if mini_owner_tx(&mut tx,token).await?!=u{return Err(Error::Unauthorized);}
    let n=if accepted {
        sqlx::query("UPDATE mini_email_challenges SET delivered_at=unixepoch(),expires_at=unixepoch()+900 WHERE user_id=? AND email=? AND code_hash=? AND delivered_at IS NULL AND expires_at>unixepoch()")
            .bind(&u).bind(&email).bind(&hash).execute(&mut *tx).await?.rows_affected()
    }else{
        sqlx::query("DELETE FROM mini_email_challenges WHERE user_id=? AND email=? AND code_hash=? AND delivered_at IS NULL")
            .bind(&u).bind(&email).bind(&hash).execute(&mut *tx).await?.rows_affected()
    };
    tx.commit().await?;
    Ok(n==1)
}
pub async fn confirm_email(pool:&SqlitePool,token:&str,email:&str,code:&str)->Result<Value>{
    let u=mini_owner(pool,token).await?;
    let email=super::email_auth::normalize_email(email).ok_or(Error::Invalid)?;
    if code.len()!=6||!code.bytes().all(|b|b.is_ascii_digit()){return Err(Error::Invalid);}
    auth::rate(pool,&format!("mini:confirm:{u}"),10).await?;
    let mut tx=writer(pool).await?;
    if mini_owner_tx(&mut tx,token).await?!=u{return Err(Error::Unauthorized);}
    let row:Option<(Vec<u8>,i64)>=sqlx::query_as("SELECT code_hash,attempts FROM mini_email_challenges WHERE user_id=? AND email=? AND delivered_at IS NOT NULL AND expires_at>unixepoch()").bind(&u).bind(&email).fetch_optional(&mut *tx).await?;
    let (hash,attempts)=row.ok_or(Error::Invalid)?;
    if attempts>=5{return Err(Error::RateLimited);}
    if hash!=attachment_hash(&u,&email,code){
        sqlx::query("UPDATE mini_email_challenges SET attempts=attempts+1 WHERE user_id=?").bind(&u).execute(&mut *tx).await?;
        tx.commit().await?;
        return Err(Error::Invalid);
    }
    let taken:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email=? AND id<>?)").bind(&email).bind(&u).fetch_one(&mut *tx).await?;
    if taken!=0{return Err(Error::EmailUnavailable);}
    if sqlx::query("UPDATE users SET email=?,email_verified=1 WHERE id=? AND deleted_at IS NULL AND email_verified=0").bind(&email).bind(&u).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::Unauthorized);}
    sqlx::query("DELETE FROM mini_email_challenges WHERE user_id=?").bind(&u).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"ok":true,"email":email,"email_verified":true}))
}

pub async fn logout(pool:&SqlitePool,token:&str)->Result<bool>{let mut tx=writer(pool).await?;let u:Option<String>=sqlx::query_scalar("DELETE FROM mini_sessions WHERE token_hash=? RETURNING user_id").bind(mini_hash(token)?).fetch_optional(&mut *tx).await?;if let Some(u)=u{event(&mut tx,&u,"logout").await?;tx.commit().await?;Ok(true)}else{tx.commit().await?;Ok(false)}}
pub async fn cleanup(pool:&SqlitePool)->Result<()>{let mut tx=writer(pool).await?;let r=cleanup_tx(&mut tx).await?;tx.commit().await?;Ok(r)}
pub(crate) async fn cleanup_tx(tx:&mut Transaction<'_,Sqlite>)->Result<()>{for q in ["DELETE FROM mini_email_challenges WHERE expires_at<=unixepoch()","DELETE FROM telegram_challenges WHERE expires_at<=unixepoch()","DELETE FROM mini_sessions WHERE expires_at<=unixepoch()","DELETE FROM owner_sessions WHERE expires_at<=unixepoch()","DELETE FROM mini_proofs WHERE expires_at<=unixepoch()","DELETE FROM mini_access_events WHERE created_at<unixepoch()-2592000"]{sqlx::query(q).execute(&mut **tx).await?;}Ok(())}

/// Finish a web login from a short-lived, verified OIDC grant created by the HTTP callback.
pub async fn oidc_login(pool:&SqlitePool,grant:&str,key:Option<&[u8;32]>,proof:Option<&str>)->Result<Value>{
    if grant.len()!=64||!grant.bytes().all(|b|b.is_ascii_hexdigit()){return Err(Error::Unauthorized);}
    let hash=auth::digest(grant);
    let u:String=sqlx::query_scalar("SELECT l.user_id FROM telegram_oidc_grants g JOIN telegram_links l ON l.telegram_id=g.telegram_id JOIN users u ON u.id=l.user_id WHERE g.token_hash=? AND g.expires_at>unixepoch() AND u.email_verified=1 AND u.deleted_at IS NULL").bind(&hash).fetch_optional(pool).await?.ok_or(Error::Unauthorized)?;
    auth::rate(pool,&format!("oidc:finish:{u}"),8).await?;
    let token=auth::hex(&auth::random::<32>());
    let mut tx=writer(pool).await?;
    let actual:Option<String>=sqlx::query_scalar("SELECT l.user_id FROM telegram_oidc_grants g JOIN telegram_links l ON l.telegram_id=g.telegram_id JOIN users u ON u.id=l.user_id WHERE g.token_hash=? AND g.expires_at>unixepoch() AND u.email_verified=1 AND u.deleted_at IS NULL").bind(&hash).fetch_optional(&mut *tx).await?;
    if actual.as_deref()!=Some(u.as_str()){return Err(Error::Unauthorized);}
    auth::consume(&mut tx,&u,key,proof).await?;
    if sqlx::query("DELETE FROM telegram_oidc_grants WHERE token_hash=?").bind(&hash).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::Unauthorized);}
    sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+?)").bind(auth::digest(&token)).bind(&u).bind(auth::web_session_ttl()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"token":token,"expires_in":auth::web_session_ttl()}))
}
