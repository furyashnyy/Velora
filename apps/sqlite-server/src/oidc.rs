use super::*;
use axum::{extract::Query,response::Redirect};
use base64::{Engine as _,engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature::{RsaPublicKeyComponents,RSA_PKCS1_2048_8192_SHA256};
const ISSUER:&str="https://oauth.telegram.org";
const STATE_COOKIE:&str="__Host-velora_oidc_state";
const GRANT_COOKIE:&str="__Host-velora_oidc_grant";
struct Config { id:String,secret:String,redirect:String }
fn config(app:&App)->Option<Config>{
    let id=std::env::var("TELEGRAM_OIDC_CLIENT_ID").ok()?;
    let secret=std::env::var("TELEGRAM_OIDC_CLIENT_SECRET").ok()?;
    let redirect=std::env::var("TELEGRAM_OIDC_REDIRECT_URI").ok()?;
    let u=url::Url::parse(&redirect).ok()?;
    let host=u.host_str()?;
    let authority=match u.port(){Some(p)=>format!("{host}:{p}"),None=>host.to_owned()};
    if id.parse::<i64>().ok()?<=0||secret.is_empty()||u.scheme()!="https"||!u.username().is_empty()||u.password().is_some()||u.path()!="/auth/telegram/callback"||u.query().is_some()||u.fragment().is_some()||!app.hosts.contains(&authority)||app.bank_host.as_ref().is_some_and(|b|b!=&authority){return None;}
    Some(Config{id,secret,redirect})
}
pub(crate) fn enabled(app:&App)->bool{config(app).is_some()}
fn random()->String{format!("{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple())}
fn digest(s:&str)->Vec<u8>{Sha256::digest(s.as_bytes()).to_vec()}
fn client()->Api<reqwest::Client>{reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|ApiError(StatusCode::SERVICE_UNAVAILABLE,"telegram_unavailable"))}
fn failure()->Response{let mut res=Redirect::to("/bank?telegram=error").into_response();browser::set_cookie(res.headers_mut(),STATE_COOKIE,"",0);browser::set_cookie(res.headers_mut(),GRANT_COOKIE,"",0);res}
pub(crate) async fn start(State(app):State<App>,h:HeaderMap)->Api<Response>{
    let cfg=config(&app).ok_or_else(||ApiError(StatusCode::SERVICE_UNAVAILABLE,"telegram_unavailable"))?;
    let host=h.get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("");
    let expected=url::Url::parse(&cfg.redirect).map_err(|_|bad("invalid_action"))?;
    let origin=expected.origin().ascii_serialization();
    if origin!=format!("https://{host}"){return Err(bad("invalid_action"));}
    throttle(&app,"oidc:start:global",120).await?;
    let state=random();let verifier=random();let nonce=random();
    let mut tx=app.db.begin().await?;
    sqlx::query("DELETE FROM telegram_oidc_states WHERE expires_at<=unixepoch()").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM telegram_oidc_grants WHERE expires_at<=unixepoch()").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO telegram_oidc_states VALUES(?,?,?,unixepoch()+300)").bind(digest(&state)).bind(&verifier).bind(&nonce).execute(&mut *tx).await?;
    tx.commit().await?;
    let mut url=url::Url::parse("https://oauth.telegram.org/auth").map_err(|_|bad("invalid_action"))?;
    url.query_pairs_mut().append_pair("client_id",&cfg.id).append_pair("redirect_uri",&cfg.redirect).append_pair("response_type","code").append_pair("scope","openid profile").append_pair("state",&state).append_pair("nonce",&nonce).append_pair("code_challenge",&URL_SAFE_NO_PAD.encode(digest(&verifier))).append_pair("code_challenge_method","S256");
    let mut res=Redirect::to(url.as_str()).into_response();
    browser::set_cookie(res.headers_mut(),STATE_COOKIE,&state,300);
    browser::set_cookie(res.headers_mut(),GRANT_COOKIE,"",0);
    Ok(res)
}
#[derive(Deserialize)]pub(crate) struct Callback{code:Option<String>,state:Option<String>}
async fn verified_id(http:&reqwest::Client,cfg:&Config,jwt:&str,nonce:&str)->Option<i64>{
    if jwt.len()>16384{return None;}
    let parts:Vec<&str>=jwt.split('.').collect();if parts.len()!=3{return None;}
    let header:Value=serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).ok()?).ok()?;
    if header["alg"].as_str()!=Some("RS256"){return None;}
    let kid=header["kid"].as_str()?;
    let jwks:Value=http.get("https://oauth.telegram.org/.well-known/jwks.json").send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    let key=jwks["keys"].as_array()?.iter().find(|k|k["kid"].as_str()==Some(kid)&&k["kty"].as_str()==Some("RSA")&&k["alg"].as_str().is_none_or(|a|a=="RS256")&&k["use"].as_str().is_none_or(|a|a=="sig"))?;
    let n=URL_SAFE_NO_PAD.decode(key["n"].as_str()?).ok()?;let e=URL_SAFE_NO_PAD.decode(key["e"].as_str()?).ok()?;
    let signed=format!("{}.{}",parts[0],parts[1]);let sig=URL_SAFE_NO_PAD.decode(parts[2]).ok()?;
    RsaPublicKeyComponents{n:&n,e:&e}.verify(&RSA_PKCS1_2048_8192_SHA256,signed.as_bytes(),&sig).ok()?;
    let c:Value=serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).ok()?).ok()?;
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let aud=c["aud"].as_str()==Some(cfg.id.as_str())||c["aud"].as_array().is_some_and(|v|v.len()==1&&v[0].as_str()==Some(cfg.id.as_str()));
    if !aud||c["iss"].as_str()!=Some(ISSUER)||c["nonce"].as_str()!=Some(nonce)||c["sub"].as_str().is_none_or(|v|v.is_empty())||c["exp"].as_i64()?<=now||c["iat"].as_i64()?>now+30||c["iat"].as_i64()?<now-600||c["nbf"].as_i64().is_some_and(|v|v>now+30){return None;}
    c["id"].as_i64().filter(|v|*v>0)
}
async fn callback_inner(app:&App,h:&HeaderMap,b:Callback)->Api<Response>{
    let cfg=config(app).ok_or_else(||bad("oidc_config"))?;
    let state=b.state.filter(|v|v.len()==64&&v.bytes().all(|x|x.is_ascii_hexdigit())).ok_or_else(||bad("oidc_state_format"))?;
    if browser::cookie(h,STATE_COOKIE)!=Some(state.as_str()){return Err(bad("oidc_state_cookie"));}
    let code=b.code.filter(|v|!v.is_empty()&&v.len()<=4096).ok_or_else(||bad("oidc_code_missing"))?;
    let (verifier,nonce):(String,String)=sqlx::query_as("DELETE FROM telegram_oidc_states WHERE state_hash=? AND expires_at>unixepoch() RETURNING verifier,nonce").bind(digest(&state)).fetch_optional(&app.db).await?.ok_or_else(||bad("oidc_state_expired"))?;
    let http=client()?;
    let tokens:Value=http.post("https://oauth.telegram.org/token").basic_auth(&cfg.id,Some(&cfg.secret)).form(&[("grant_type","authorization_code"),("code",code.as_str()),("redirect_uri",cfg.redirect.as_str()),("client_id",cfg.id.as_str()),("code_verifier",verifier.as_str())]).send().await.map_err(|_|bad("oidc_exchange_network"))?.error_for_status().map_err(|_|bad("oidc_exchange_status"))?.json().await.map_err(|_|bad("oidc_exchange_response"))?;
    let jwt=tokens["id_token"].as_str().ok_or_else(||bad("oidc_token_missing"))?;
    let id=verified_id(&http,&cfg,jwt,&nonce).await.ok_or_else(||bad("oidc_token_verification"))?;
    let grant=random();
    let n=sqlx::query("INSERT INTO telegram_oidc_grants(token_hash,telegram_id,expires_at) SELECT ?,l.telegram_id,unixepoch()+300 FROM telegram_links l JOIN users u ON u.id=l.user_id WHERE l.telegram_id=? AND u.deleted_at IS NULL AND u.email_verified=1").bind(digest(&grant)).bind(id).execute(&app.db).await?.rows_affected();
    if n!=1{return Err(bad("oidc_account_unavailable"));}
    let mut res=Redirect::to("/bank?telegram=ready").into_response();
    browser::set_cookie(res.headers_mut(),STATE_COOKIE,"",0);
    browser::set_cookie(res.headers_mut(),GRANT_COOKIE,&grant,300);
    Ok(res)
}
pub(crate) async fn callback(State(app):State<App>,h:HeaderMap,Query(b):Query<Callback>)->Response{
    match callback_inner(&app,&h,b).await{Ok(res)=>res,Err(e)=>{
        tracing::warn!(event="oidc_callback_rejected",stage=e.1,"Telegram sign-in was not completed");
        failure()
    }}
}
#[derive(Deserialize)]#[serde(deny_unknown_fields)]pub(crate) struct Finish{code:Option<String>}
pub(crate) async fn finish(State(app):State<App>,h:HeaderMap,Json(b):Json<Finish>)->Api<Response>{
    config(&app).ok_or_else(unauthorized)?;
    let grant=browser::cookie(&h,GRANT_COOKIE).ok_or_else(unauthorized)?;
    let data=core::telegram::oidc_login(&app.db,grant,app.mfa_key.as_ref(),b.code.as_deref()).await?;
    let token=data["token"].as_str().ok_or_else(unauthorized)?;
    let age=data["expires_in"].as_i64().ok_or_else(unauthorized)?;
    let mut res=Json(json!({"ok":true})).into_response();
    browser::set_cookie(res.headers_mut(),browser::SESSION,token,age);
    browser::set_cookie(res.headers_mut(),GRANT_COOKIE,"",0);
    Ok(res)
}
