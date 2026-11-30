//! Telegram Mini App, intentionally separate from banking/owner credentials.
use super::*;
use axum::extract::Path;
use hmac::{Hmac, Mac};
use std::collections::BTreeMap;
use std::time::{SystemTime,UNIX_EPOCH};

type Hmac256=Hmac<Sha256>;
const TTL:u64=300;
const SESSION_TTL:u64=900;

// Only an explicitly configured HTTPS origin on the application's own allowed host.
pub(crate) fn launch_url(app:&App)->Option<String>{
    telegram::bot_token()?;
    let raw=std::env::var("TELEGRAM_MINI_ORIGIN").ok()?;
    let u=url::Url::parse(&raw).ok()?;
    if u.scheme()!="https"||!u.username().is_empty()||u.password().is_some()||u.path()!="/"||u.query().is_some()||u.fragment().is_some(){return None;}
    let host=u.host_str()?;
    let authority=match u.port(){Some(p)=>format!("{host}:{p}"),None=>host.to_owned()};
    if !app.hosts.contains(&authority)||app.bank_host.as_ref().is_some_and(|b|b!=&authority){return None;}
    Some(u.join("/mini").ok()?.to_string())
}
fn decode_mac(s:&str)->Option<Vec<u8>>{
    if s.len()!=64||!s.bytes().all(|b|b.is_ascii_hexdigit()){return None;}
    s.as_bytes().chunks_exact(2).map(|p|u8::from_str_radix(std::str::from_utf8(p).ok()?,16).ok()).collect()
}
fn verify(raw:&str,bot:&str,now:u64)->Option<(i64,Vec<u8>)>{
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
    if date>now.saturating_add(30)||now.saturating_sub(date)>TTL{return None;}
    let user:Value=serde_json::from_str(fields.get("user")?).ok()?;
    let id=user.get("id")?.as_i64().filter(|v|*v>0)?;
    if user.get("is_bot").and_then(Value::as_bool)==Some(true){return None;}
    Some((id,mac))
}
fn enabled(app:&App)->Api<()>{launch_url(app).map(|_|()).ok_or_else(||ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_disabled"))}
fn result(v:Value)->Api<Json<Value>>{match v["error"].as_str(){
    None=>Ok(Json(v)),Some("unauthorized")=>Err(unauthorized()),Some("mini_invalid")=>Err(bad("mini_invalid")),
    Some("mini_not_linked")=>Err(conflict("mini_not_linked")),Some("mini_not_enabled")=>Err(ApiError(StatusCode::FORBIDDEN,"mini_not_enabled")),
    Some("mfa_invalid")=>Err(ApiError(StatusCode::FORBIDDEN,"mfa_invalid")),Some("password_incorrect")=>Err(ApiError(StatusCode::FORBIDDEN,"password_incorrect")),Some("mini_replay")=>Err(conflict("mini_replay")),Some("rate_limited")=>Err(ApiError(StatusCode::TOO_MANY_REQUESTS,"rate_limited")),
    _=>Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error"))}}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Init { init_data:String }
pub(crate) async fn exchange(State(app):State<App>,Json(b):Json<Init>)->Api<Json<Value>>{
    enabled(&app)?;
    let bot=telegram::bot_token().ok_or_else(unauthorized)?;
    let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|unauthorized())?.as_secs();
    let (id,proof)=verify(&b.init_data,&bot,now).ok_or_else(unauthorized)?;
    throttle(&app,&format!("mini:exchange:{id}"),5).await?;
    let t=format!("vmini_{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple());
    let v:Value=sqlx::query_scalar("SELECT mini_exchange($1,$2,$3)").bind(id).bind(proof).bind(hash_token(&t)).fetch_one(&app.db).await?;
    result(v)?;Ok(Json(json!({"token":t,"expires_in":SESSION_TTL,"scope":"mini:read"})))
}
fn mini_hash(h:&HeaderMap)->Api<Vec<u8>>{
    let t=h.get(header::AUTHORIZATION).and_then(|v|v.to_str().ok()).and_then(|s|s.strip_prefix("Bearer ")).filter(|s|s.strip_prefix("vmini_").is_some_and(|r|r.len()==64&&r.bytes().all(|b|b.is_ascii_hexdigit()))).ok_or_else(unauthorized)?;
    Ok(hash_token(t))
}
pub(crate) async fn admin(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    enabled(&app)?;
    let tid:Option<i64>=sqlx::query_scalar("SELECT l.telegram_id FROM mini_sessions s JOIN telegram_links l ON l.user_id=s.user_id WHERE s.token_hash=$1 AND s.expires_at>now()").bind(mini_hash(&h)?).fetch_optional(&app.db).await?;
    let id=tid.ok_or_else(unauthorized)?;
    if !owner::permitted(id){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    throttle(&app,&format!("mini:admin:{id}"),30).await?;
    let mut v:Value=sqlx::query_scalar("SELECT jsonb_build_object('users',(SELECT count(*) FROM users),'sessions',(SELECT count(*) FROM sessions WHERE expires_at>now()),'institutions',(SELECT count(*) FROM institutions),'journals',(SELECT count(*) FROM journal))").fetch_one(&app.db).await?;
    v["maintenance"]=sqlx::query_scalar("SELECT maintenance_status()").fetch_one(&app.db).await?;
    v["admin"]=json!(true);v["simulation"]=json!(true);v["version"]=json!(env!("CARGO_PKG_VERSION"));
    let now:String=sqlx::query_scalar("SELECT to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')").fetch_one(&app.db).await?;
    v["as_of"]=json!(now);
    tracing::info!(telegram_owner_id=id,action="mini_admin","owner read-only console");
    Ok(Json(v))
}
pub(crate) async fn read(State(app):State<App>,Path(view):Path<String>,h:HeaderMap)->Api<Json<Value>>{
    enabled(&app)?;
    if !matches!(view.as_str(),"home"|"history"|"notifications"|"cards"){return Err(bad("mini_invalid"));}
    result(sqlx::query_scalar("SELECT mini_read($1,$2)").bind(mini_hash(&h)?).bind(view).fetch_one(&app.db).await?)
}
pub(crate) async fn logout(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let _:bool=sqlx::query_scalar("SELECT mini_logout($1)").bind(mini_hash(&h)?).fetch_one(&app.db).await?;
    Ok(Json(json!({"ok":true})))
}
pub(crate) async fn settings(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;throttle(&app,&format!("mini:settings:{u}"),30).await?;
    let Json(mut v)=result(sqlx::query_scalar("SELECT mini_settings($1)").bind(access::session_hash(&h)?).fetch_one(&app.db).await?)?;
    v["configured"]=json!(launch_url(&app).is_some());Ok(Json(v))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Consent { action:String,password:Option<String>,code:Option<String> }
pub(crate) async fn consent(State(app):State<App>,h:HeaderMap,Json(b):Json<Consent>)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;throttle(&app,&format!("mini:consent:{u}"),5).await?;
    let expected=match b.action.as_str(){
      "enable"=>{enabled(&app)?;let password=b.password.filter(|s|!s.is_empty()&&s.len()<=128).ok_or_else(||bad("mini_invalid"))?;
        let old:String=sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1").bind(u).fetch_one(&app.db).await?;
        let observed=old.clone();let permit=app.password_slots.clone().try_acquire_owned().map_err(|_|ApiError(StatusCode::TOO_MANY_REQUESTS,"busy"))?;
        let valid=tokio::task::spawn_blocking(move||{let _permit=permit;PasswordHash::new(&observed).ok().is_some_and(|p|Argon2::default().verify_password(password.as_bytes(),&p).is_ok())}).await.map_err(|_|ApiError(StatusCode::INTERNAL_SERVER_ERROR,"auth_error"))?;
        if !valid{return Err(ApiError(StatusCode::FORBIDDEN,"password_incorrect"));}Some(old)
      },"disable"|"revoke" if b.password.is_none()&&b.code.is_none()=>None,_=>return Err(bad("mini_invalid"))};
    let proof=if b.action=="enable"{mfa::proof(&app,u,b.code.as_deref()).await?}else{mfa::Proof::default()};
    let Json(mut v)=result(sqlx::query_scalar("SELECT mfa_mini_consent($1,$2,$3,$4,$5,$6)").bind(access::session_hash(&h)?).bind(b.action).bind(expected).bind(proof.id).bind(proof.counter).bind(proof.recovery).fetch_one(&app.db).await?)?;
    v["configured"]=json!(launch_url(&app).is_some());Ok(Json(v))
}
pub(crate) async fn page()->Html<&'static str>{Html(include_str!("../../web/mini.html"))}
pub(crate) async fn js()->impl IntoResponse{([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/mini.js"))}
pub(crate) async fn css()->impl IntoResponse{([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/mini.css"))}
#[cfg(test)]
mod tests{
 use super::*;
 const BOT:&str="123456:fixture_token_only_not_real";
 const NOW:u64=1700000000;
 const DATA:&str="auth_date=1700000000&query_id=fixture-01&user=%7B%22id%22%3A123456%2C%22first_name%22%3A%22%D0%A2%D0%B5%D1%81%D1%82%22%7D&signature=fixture_signature&hash=62615606ea9a3988d832d1973e4614677a91b583bc005372a4121de9c7c70265";
 #[test]fn official_algorithm_vector(){assert_eq!(verify(DATA,BOT,NOW).unwrap().0,123456);let reversed=DATA.split('&').rev().collect::<Vec<_>>().join("&");assert_eq!(verify(DATA,BOT,NOW),verify(&reversed,BOT,NOW));}
 #[test]fn forged_expired_duplicate(){for bad in [DATA.replace("123456%2C","123457%2C"),format!("{DATA}&auth_date=1700000000"),DATA.replace("%7B","%XX"),DATA.replace("fixture_signature","other")]{assert!(verify(&bad,BOT,NOW).is_none());}assert!(verify(DATA,"wrong",NOW).is_none());assert!(verify(DATA,BOT,NOW+301).is_none());assert!(verify(DATA,BOT,NOW-31).is_none());}
 #[test]fn credential_namespaces(){let mut h=HeaderMap::new();h.insert(header::AUTHORIZATION,format!("Bearer {}","a".repeat(64)).parse().unwrap());assert!(mini_hash(&h).is_err());h.insert(header::AUTHORIZATION,format!("Bearer vmini_{}","a".repeat(64)).parse().unwrap());assert!(mini_hash(&h).is_ok());assert!(access::session_hash(&h).is_err());}
}
