//! Opt-in RFC 6238 (SHA-1, 6 digits, 30 seconds), encrypted enrollment, single-use proofs.
use super::*;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::{Aead, Payload}};
use argon2::password_hash::rand_core::RngCore;
use hmac::{Hmac, Mac};
use sha1::Sha1;
use subtle::ConstantTimeEq;
use std::time::{SystemTime, UNIX_EPOCH};

fn hex(bytes:&[u8])->String { bytes.iter().map(|b|format!("{b:02x}")).collect::<Vec<_>>().join("") }
fn unhex(s:&str)->Option<Vec<u8>> {
    if s.len()%2!=0 || !s.bytes().all(|b|b.is_ascii_hexdigit()){return None;}
    (0..s.len()).step_by(2).map(|i|u8::from_str_radix(&s[i..i+2],16).ok()).collect()
}
pub(crate) fn configured_key()->Result<Option<[u8;32]>, &'static str> {
    let raw=std::env::var("VELORA_MFA_KEY").unwrap_or_default();
    if raw.is_empty(){return Ok(None);}
    let key:[u8;32]=unhex(&raw).and_then(|b|b.try_into().ok()).ok_or("VELORA_MFA_KEY must be 64 hex characters")?;
    if key.iter().all(|b|*b==0){return Err("VELORA_MFA_KEY must not be all zero");} Ok(Some(key))
}
fn unavailable()->ApiError{ApiError(StatusCode::SERVICE_UNAVAILABLE,"mfa_unavailable")}
fn denied()->ApiError{ApiError(StatusCode::FORBIDDEN,"mfa_invalid")}
fn key(app:&App)->Api<&[u8;32]>{app.mfa_key.as_ref().ok_or_else(unavailable)}
fn aad(u:Uuid,id:Uuid)->Vec<u8>{let mut a=b"velora:totp:v1:".to_vec();a.extend(u.as_bytes());a.extend(id.as_bytes());a}
fn seal(k:&[u8;32],u:Uuid,id:Uuid,seed:&[u8;20])->Api<Vec<u8>>{
    let mut nonce=[0u8;12];OsRng.fill_bytes(&mut nonce);
    let cipher=Aes256Gcm::new_from_slice(k).map_err(|_|unavailable())?;
    let mut out=nonce.to_vec();out.extend(cipher.encrypt(Nonce::from_slice(&nonce),Payload{msg:seed,aad:&aad(u,id)}).map_err(|_|unavailable())?);Ok(out)
}
fn open(k:&[u8;32],u:Uuid,id:Uuid,blob:&[u8])->Api<[u8;20]>{
    if blob.len()!=48{return Err(unavailable());}
    let cipher=Aes256Gcm::new_from_slice(k).map_err(|_|unavailable())?;
    cipher.decrypt(Nonce::from_slice(&blob[..12]),Payload{msg:&blob[12..],aad:&aad(u,id)}).ok().and_then(|b|b.try_into().ok()).ok_or_else(unavailable)
}
fn base32(seed:&[u8])->String {
    const ALPHABET:&[u8]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out=String::new();let (mut acc,mut bits)=(0u32,0u32);
    for &byte in seed{acc=(acc<<8)|u32::from(byte);bits+=8;while bits>=5{bits-=5;out.push(ALPHABET[((acc>>bits)&31) as usize] as char);}}
    if bits>0{out.push(ALPHABET[((acc<<(5-bits))&31) as usize] as char);}out
}
fn code(seed:&[u8],counter:u64)->String {
    let mut mac=<Hmac<Sha1> as Mac>::new_from_slice(seed).expect("HMAC accepts any key length");mac.update(&counter.to_be_bytes());
    let digest=mac.finalize().into_bytes();let i=(digest[19]&15) as usize;
    let n=u32::from_be_bytes([digest[i],digest[i+1],digest[i+2],digest[i+3]])&0x7fff_ffff;
    format!("{:06}",n%1_000_000)
}
fn matches_code(seed:&[u8],proof:&str,now:u64)->Option<i64>{
    if proof.len()!=6||!proof.bytes().all(|b|b.is_ascii_digit()){return None;}
    let c=now/30;
    [c.saturating_add(1),c,c.saturating_sub(1)].into_iter().find(|&n|bool::from(code(seed,n).as_bytes().ct_eq(proof.as_bytes()))).and_then(|n|i64::try_from(n).ok())
}
fn now()->Api<u64>{SystemTime::now().duration_since(UNIX_EPOCH).map(|x|x.as_secs()).map_err(|_|unavailable())}
fn recovery_digest(s:&str)->Option<Vec<u8>>{
    let normalized=s.trim().to_ascii_lowercase();
    if normalized.len()!=32||!normalized.bytes().all(|b|b.is_ascii_hexdigit()){return None;}
    Some(hash_token(&format!("velora:recovery:v1:{normalized}")))
}
fn recovery_codes()->(Vec<String>,Vec<String>){
    let mut codes=Vec::new();let mut hashes=Vec::new();
    while codes.len()<8{let mut b=[0u8;16];OsRng.fill_bytes(&mut b);let c=hex(&b);if codes.contains(&c){continue;}hashes.push(hex(&recovery_digest(&c).expect("valid generated code")));codes.push(c);} (codes,hashes)
}
#[derive(Default)]
pub(crate) struct Proof{pub id:Option<Uuid>,pub counter:Option<i64>,pub recovery:Option<Vec<u8>>}
fn material(v:&Value)->Api<(Uuid,Vec<u8>)>{
    let id=v["id"].as_str().and_then(|s|Uuid::parse_str(s).ok()).ok_or_else(unavailable)?;
    let blob=v["sealed"].as_str().and_then(unhex).ok_or_else(unavailable)?;Ok((id,blob))
}
pub(crate) async fn proof(app:&App,u:Uuid,provided:Option<&str>)->Api<Proof>{
    let v:Option<Value>=sqlx::query_scalar("SELECT mfa_material($1)").bind(u).fetch_one(&app.db).await?;
    let Some(v)=v else{return Ok(Proof::default());};
    let (id,blob)=material(&v)?;
    // Fail closed on missing/wrong key even when using a recovery code. A key-loss runbook is required.
    let seed=open(key(app)?,u,id,&blob)?;
    let supplied=provided.filter(|s|!s.trim().is_empty()).ok_or(ApiError(StatusCode::FORBIDDEN,"mfa_required"))?;
    if supplied.len()>32{return Err(denied());}
    if let Some(counter)=matches_code(&seed,supplied.trim(),now()?){return Ok(Proof{id:Some(id),counter:Some(counter),recovery:None});}
    if let Some(digest)=recovery_digest(supplied){return Ok(Proof{id:Some(id),counter:None,recovery:Some(digest)});}
    Err(denied())
}
async fn password(app:&App,u:Uuid,p:String)->Api<String>{
    if p.is_empty()||p.len()>128{return Err(bad("invalid_action"));}
    let old:String=sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1").bind(u).fetch_one(&app.db).await?;
    let observed=old.clone();let permit=app.password_slots.clone().try_acquire_owned().map_err(|_|ApiError(StatusCode::TOO_MANY_REQUESTS,"busy"))?;
    let ok=tokio::task::spawn_blocking(move||{let _permit=permit;PasswordHash::new(&observed).ok().is_some_and(|h|Argon2::default().verify_password(p.as_bytes(),&h).is_ok())}).await.map_err(|_|unavailable())?;
    if !ok{return Err(ApiError(StatusCode::FORBIDDEN,"password_incorrect"));}Ok(old)
}
pub(crate) async fn status(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;throttle(&app,&format!("mfa:status:{u}"),30).await?;
    let mut v:Value=sqlx::query_scalar::<_,Option<Value>>("SELECT mfa_status($1)").bind(access::session_hash(&h)?).fetch_one(&app.db).await?.ok_or_else(unauthorized)?;
    v["configured"]=json!(app.mfa_key.is_some());Ok(Json(v))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Begin{password:String}
pub(crate) async fn begin(State(app):State<App>,h:HeaderMap,Json(b):Json<Begin>)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;throttle(&app,&format!("mfa:begin:{u}"),5).await?;
    let expected=password(&app,u,b.password).await?;let id=Uuid::new_v4();let mut seed=[0u8;20];OsRng.fill_bytes(&mut seed);
    let blob=seal(key(&app)?,u,id,&seed)?;
    let ok:bool=sqlx::query_scalar("SELECT mfa_begin($1,$2,$3,$4)").bind(access::session_hash(&h)?).bind(expected).bind(id).bind(blob).fetch_one(&app.db).await?;
    if !ok{return Err(conflict("mfa_state_changed"));}
    let username:String=sqlx::query_scalar("SELECT username FROM users WHERE id=$1").bind(u).fetch_one(&app.db).await?;
    let secret=base32(&seed);let uri=format!("otpauth://totp/Velora:{username}?secret={secret}&issuer=Velora&algorithm=SHA1&digits=6&period=30");
    Ok(Json(json!({"secret":secret,"uri":uri,"expires_in":600})))
}
pub(crate) async fn cancel(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;throttle(&app,&format!("mfa:cancel:{u}"),10).await?;
    let ok:bool=sqlx::query_scalar("SELECT mfa_cancel($1)").bind(access::session_hash(&h)?).fetch_one(&app.db).await?;
    if !ok{return Err(unauthorized());}Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirm{code:String}
pub(crate) async fn confirm(State(app):State<App>,h:HeaderMap,Json(b):Json<Confirm>)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;throttle(&app,&format!("mfa:confirm:{u}"),5).await?;let session=access::session_hash(&h)?;
    let v:Option<Value>=sqlx::query_scalar("SELECT mfa_pending_material($1)").bind(&session).fetch_one(&app.db).await?;
    let (id,blob)=material(&v.ok_or_else(||conflict("mfa_state_changed"))?)?;
    let seed=open(key(&app)?,u,id,&blob)?;let c=matches_code(&seed,b.code.trim(),now()?).ok_or_else(denied)?;
    let (codes,hashes)=recovery_codes();
    let ok:bool=sqlx::query_scalar("SELECT mfa_activate($1,$2,$3,$4)").bind(session).bind(id).bind(c).bind(hashes).fetch_one(&app.db).await?;
    if !ok{return Err(conflict("mfa_state_changed"));}Ok(Json(json!({"recovery_codes":codes,"reauthenticate":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change{password:String,code:String,action:String}
pub(crate) async fn change(State(app):State<App>,h:HeaderMap,Json(b):Json<Change>)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;throttle(&app,&format!("mfa:change:{u}"),5).await?;
    if !matches!(b.action.as_str(),"disable"|"rotate"){return Err(bad("invalid_action"));}
    let expected=password(&app,u,b.password).await?;let p=proof(&app,u,Some(&b.code)).await?;
    if p.id.is_none(){return Err(conflict("mfa_state_changed"));}
    let (codes,hashes)=if b.action=="rotate"{recovery_codes()}else{(vec![],vec![])};
    let ok:bool=sqlx::query_scalar("SELECT mfa_change($1,$2,$3,$4,$5,$6,$7)").bind(access::session_hash(&h)?).bind(expected).bind(p.id).bind(p.counter).bind(p.recovery).bind(&b.action).bind(hashes).fetch_one(&app.db).await?;
    if !ok{return Err(denied());}Ok(Json(json!({"recovery_codes":codes,"reauthenticate":true})))
}
pub(crate) async fn js()->impl IntoResponse{([(header::CONTENT_TYPE,"application/javascript; charset=utf-8")],include_str!("../../web/mfa.js"))}

#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn rfc6238_sha1(){let s=b"12345678901234567890";for(t,want)in [(59,"287082"),(1111111109,"081804"),(1111111111,"050471"),(1234567890,"005924"),(2000000000,"279037"),(20000000000,"353130")]{assert_eq!(code(s,t/30),want);}}
 #[test] fn base32_vectors(){assert_eq!(base32(b"foobar"),"MZXW6YTBOI");assert_eq!(base32(b"f"),"MY");assert_eq!(base32(b""),"");}
 #[test] fn drift_and_format(){let s=b"12345678901234567890";assert_eq!(matches_code(s,&code(s,100),3030),Some(100));assert_eq!(matches_code(s,&code(s,100),2970),Some(100));assert!(matches_code(s,&code(s,100),3060).is_none());assert!(matches_code(s,"１２３４５６",3000).is_none());}
 #[test] fn cipher_context(){let k=[7;32];let s=[8;20];let u=Uuid::new_v4();let id=Uuid::new_v4();let mut b=seal(&k,u,id,&s).unwrap();assert_eq!(open(&k,u,id,&b).unwrap(),s);assert!(open(&k,Uuid::new_v4(),id,&b).is_err());assert!(open(&k,u,Uuid::new_v4(),&b).is_err());assert!(open(&[9;32],u,id,&b).is_err());b[20]^=1;assert!(open(&k,u,id,&b).is_err());}
 #[test] fn recovery_format(){let(c,d)=recovery_codes();assert_eq!(c.len(),8);assert_eq!(d.len(),8);for(i,x)in c.iter().enumerate(){assert_eq!(hex(&recovery_digest(&x.to_ascii_uppercase()).unwrap()),d[i]);assert_ne!(*x,d[i]);}assert!(recovery_digest("123456").is_none());}
}
