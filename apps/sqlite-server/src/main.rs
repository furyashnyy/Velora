mod diagnostics;
mod browser;
mod oidc;
mod mfa;
mod account;
mod admin;
mod admin_operations;
mod email;
mod mail;
mod mini;
mod workspace;
mod planning;
mod maintenance;
mod reports;
mod extensions;
mod atm;
mod owner;
mod access;
mod devices;
mod terminal_authorization;
mod engagement;
mod telegram;
mod investments;
mod support;
mod management;
mod issuer_authorization;
mod merchant_authorization;
mod monetary;
mod landing_registry;
mod economy;
mod fx;
mod regulation;
mod companies;
mod products;
mod network;
mod pay_test;
mod pay_hooks;
mod service_hosts;
mod pay_checkout;
use axum::{Router, Json, extract::{State, Request}, http::{HeaderMap, StatusCode, header}, middleware::{self, Next}, response::{IntoResponse, Response, Html}, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use sqlx::{SqlitePool,Sqlite,Transaction};
use std::{sync::Arc,time::Duration,path::Path};
use tokio::sync::Semaphore;
use uuid::Uuid;
use velora_money::parse_amount;
use velora_sqlite_core as core;
#[derive(Clone)]
struct App { db:SqlitePool,hosts:Arc<Vec<String>>,password_slots:Arc<Semaphore>,bank_host:Option<String>,landing_host:Option<String>,services:service_hosts::ServiceHosts,mfa_key:Option<[u8;32]> }
#[derive(Debug)]struct ApiError(StatusCode,&'static str);
type Api<T>=Result<T,ApiError>;
impl IntoResponse for ApiError {fn into_response(self)->Response{let mut r=(self.0,Json(json!({"error":self.1}))).into_response();r.extensions_mut().insert(diagnostics::ErrorCode(self.1));r}}
impl From<sqlx::Error> for ApiError {fn from(e:sqlx::Error)->Self{if let Some(db)=e.as_database_error(){match db.message(){
 "admin_suspended"=>return Self(StatusCode::FORBIDDEN,"account_suspended"),
 "product_limit"=>return Self(StatusCode::CONFLICT,"limit"),
 "recall unavailable"|"recall forbidden"|"recall conflict"=>return Self(StatusCode::FORBIDDEN,"forbidden"),
 "card_unavailable"=>return Self(StatusCode::CONFLICT,"card_unavailable"),
 "merchant_card_authorization_disabled"=>return Self(StatusCode::CONFLICT,"merchant_card_authorization_disabled"),
 "bank reserves"|"reserve reconciliation failed"|"FX reserve reconciliation"=>return Self(StatusCode::CONFLICT,"insufficient_bank_reserves"),
 "bank name taken"|"bank tariff or name"=>return Self(StatusCode::CONFLICT,"bank_name_unavailable"),
 "bank funds or accounts"|"insufficient funds or ledger limit"=>return Self(StatusCode::CONFLICT,"insufficient_funds"),
 "bank decision forbidden or final"|"invalid admin balance correction"=>return Self(StatusCode::CONFLICT,"state_changed"),
 _=>{}
 }}diagnostics::database_error(&e);Self(StatusCode::INTERNAL_SERVER_ERROR,"database_error")}}
impl From<core::Error> for ApiError {fn from(e:core::Error)->Self{use core::Error::*;match e{
Db(e)=>Self::from(e),Migration(_)=>{tracing::error!(event="database_migration_error","Migration operation failed");Self(StatusCode::INTERNAL_SERVER_ERROR,"database_error")},Invalid=>bad("invalid_action"),Unauthorized=>unauthorized(),UsernameUnavailable=>conflict("username_unavailable"),LicenseUnavailable=>conflict("license_unavailable"),InsufficientFunds=>conflict("insufficient_funds"),AccountNotFound=>Self(StatusCode::NOT_FOUND,"account_not_found"),RecipientUnavailable=>bad("recipient_unavailable"),IdempotencyConflict=>conflict("idempotency_conflict"),NotFound=>Self(StatusCode::NOT_FOUND,"not_found"),Limit=>conflict("limit"),RateLimited=>Self(StatusCode::TOO_MANY_REQUESTS,"rate_limited"),Duplicate=>conflict("already_exists"),MfaRequired=>Self(StatusCode::FORBIDDEN,"mfa_required"),MfaInvalid=>Self(StatusCode::FORBIDDEN,"mfa_invalid"),MfaUnavailable=>Self(StatusCode::SERVICE_UNAVAILABLE,"mfa_unavailable"),PasswordIncorrect=>Self(StatusCode::FORBIDDEN,"password_incorrect"),MfaStateChanged=>conflict("mfa_state_changed"),ConfirmationMismatch=>bad("confirmation_mismatch"),EmailUnavailable=>conflict("email_unavailable"),CurrentSession=>conflict("current_session"),MiniNotLinked=>conflict("mini_not_linked"),MiniNotEnabled=>Self(StatusCode::FORBIDDEN,"mini_not_enabled"),MiniReplay=>conflict("mini_replay"),ScopeDenied=>Self(StatusCode::FORBIDDEN,"forbidden"),Final=>conflict("state_changed"),InsufficientBankReserves=>conflict("insufficient_bank_reserves"),
PreauthorizationDisabled=>conflict("card_authorization_disabled"),
TariffChanged=>conflict("tariff_changed"),CardVersionChanged=>conflict("card_version_changed"),CardUnavailable=>conflict("card_unavailable"),CredentialChanged=>conflict("credential_changed"),AtmStock=>conflict("atm_stock"),AtmCapacity=>conflict("atm_capacity"),InsufficientCash=>conflict("insufficient_cash")}}}
fn bad(c:&'static str)->ApiError{ApiError(StatusCode::BAD_REQUEST,c)}
fn unauthorized()->ApiError{ApiError(StatusCode::UNAUTHORIZED,"unauthorized")}
fn conflict(c:&'static str)->ApiError{ApiError(StatusCode::CONFLICT,c)}
fn ok()->Api<Json<Value>>{Ok(Json(json!({"ok":true})))}
fn bearer(h:&HeaderMap)->Api<&str>{if let Some(value)=h.get(header::AUTHORIZATION){return value.to_str().ok().and_then(|s|s.strip_prefix("Bearer ")).ok_or_else(unauthorized);}browser::session_cookie(h).ok_or_else(unauthorized)}
fn session_hash(h:&HeaderMap)->Api<Vec<u8>>{let s=bearer(h)?;if s.len()!=64||!s.bytes().all(|b|b.is_ascii_hexdigit()){return Err(unauthorized());}Ok(Sha256::digest(s.as_bytes()).to_vec())}
fn idem(h:&HeaderMap)->Api<Uuid>{h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|s|Uuid::parse_str(s).ok()).ok_or_else(||bad("idempotency_key_required"))}
fn amount(s:&str)->Api<i64>{parse_amount(s).ok_or_else(||bad("invalid_amount"))}
fn optional_amount(s:Option<&str>)->Api<Option<i64>>{s.map(amount).transpose()}
fn required<T>(x:Option<T>)->Api<T>{x.ok_or_else(||bad("invalid_action"))}
fn integer(v:&Value,k:&str)->Api<i64>{required(v[k].as_i64())}
fn string<'a>(v:&'a Value,k:&str)->Api<&'a str>{required(v[k].as_str())}
fn uuid_field(v:&Value,k:&str)->Api<Uuid>{Uuid::parse_str(string(v,k)?).map_err(|_|bad("invalid_action"))}
fn decision(s:&str)->Api<bool>{match s{"approve"=>Ok(true),"reject"=>Ok(false),_=>Err(bad("invalid_decision"))}}
fn json_text(s:&str)->Api<Json<Value>>{serde_json::from_str(s).map(Json).map_err(|_|ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error"))}
fn merge(target:&mut Value,source:Value)->Api<()>{let t=target.as_object_mut().ok_or_else(||bad("invalid_projection"))?;let s=source.as_object().ok_or_else(||bad("invalid_projection"))?;for(k,v)in s{t.insert(k.clone(),v.clone());}Ok(())}
fn password_permit(app:&App)->Api<tokio::sync::OwnedSemaphorePermit>{app.password_slots.clone().try_acquire_owned().map_err(|_|ApiError(StatusCode::TOO_MANY_REQUESTS,"busy"))}
async fn actor_tx(tx:&mut Transaction<'_,Sqlite>,t:&[u8])->Api<String>{sqlx::query_scalar("SELECT user_id FROM sessions WHERE token_hash=? AND expires_at>unixepoch()").bind(t).fetch_optional(&mut **tx).await?.ok_or_else(unauthorized)}
async fn actor(app:&App,h:&HeaderMap)->Api<String>{let t=session_hash(h)?;let mut tx=app.db.begin().await?;let u=actor_tx(&mut tx,&t).await?;tx.commit().await?;Ok(u)}
async fn throttle(app:&App,key:&str,max:i64)->Api<()>{if !core::security::throttle(&app.db,key,max).await?{return Err(ApiError(StatusCode::TOO_MANY_REQUESTS,"rate_limited"));}Ok(())}
async fn limit(app:&App,h:&HeaderMap,key:&str,max:i64)->Api<()>{let u=actor(app,h).await?;throttle(app,&format!("{key}:{u}"),max).await}
#[derive(Deserialize)]#[serde(deny_unknown_fields)]struct Credentials{username:String,password:String}
#[derive(Deserialize)]#[serde(deny_unknown_fields)]struct LoginCredentials{username:String,password:String,code:Option<String>}
#[derive(Deserialize)]#[serde(deny_unknown_fields)]struct TransferQuote{from_id:Uuid,card_number:String,amount_minor:String}
#[derive(Deserialize)]#[serde(deny_unknown_fields)]struct Transfer{quote_id:Uuid,#[serde(default)] confirm_burn:bool}
async fn register(State(app):State<App>,Json(c):Json<Credentials>)->Api<Json<Value>>{let _p=password_permit(&app)?;Ok(Json(core::auth::register_user(&app.db,&c.username,c.password).await?))}
async fn login(State(app):State<App>,Json(c):Json<LoginCredentials>)->Api<Json<Value>>{let _p=password_permit(&app)?;Ok(Json(core::auth::login(&app.db,app.mfa_key.as_ref(),&c.username,c.password,c.code.as_deref()).await?))}
async fn logout(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{if !core::logout(&app.db,&session_hash(&h)?).await?{return Err(unauthorized());}ok()}
async fn me(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{Ok(Json(core::reads::accounts(&app.db,&session_hash(&h)?).await?))}
async fn history(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{Ok(Json(core::reads::history(&app.db,&session_hash(&h)?).await?))}
async fn catalog(State(app):State<App>)->Api<Json<Value>>{Ok(Json(core::reads::catalog(&app.db).await?))}
fn currency_burn_enabled()->bool{std::env::var("VELORA_CURRENCY_BURN").is_ok_and(|v|v.trim()=="1")}
async fn transfer_quote(State(app):State<App>,h:HeaderMap,Json(t):Json<TransferQuote>)->Api<Json<Value>>{
    limit(&app,&h,"transfer-quote",12).await?;
    throttle(&app,"transfer-quote:all",300).await?;
    if core::currency_burn::targets(&t.card_number) {
        if !currency_burn_enabled(){return Err(conflict("currency_burn_disabled"));}
        let n=t.amount_minor.parse::<i64>().ok().filter(|n|*n>0&&t.amount_minor.bytes().all(|b|b.is_ascii_digit())).ok_or_else(||bad("invalid_amount"))?;
        return Ok(Json(core::currency_burn::quote(&app.db,&session_hash(&h)?,t.from_id,n).await?));
    }
    Ok(Json(core::card_transfers::quote(&app.db,&session_hash(&h)?,t.from_id,&t.card_number,amount(&t.amount_minor)?).await?))
}
async fn transfer(State(app):State<App>,h:HeaderMap,Json(t):Json<Transfer>)->Api<Json<Value>>{
    limit(&app,&h,"transfer",60).await?;
    if t.confirm_burn {
        if !currency_burn_enabled(){return Err(conflict("currency_burn_disabled"));}
        return Ok(Json(core::currency_burn::confirm(&app.db,&session_hash(&h)?,idem(&h)?,t.quote_id).await?));
    }
    let v=core::card_transfers::send(&app.db,&session_hash(&h)?,idem(&h)?,t.quote_id).await?;
    Ok(Json(json!({"id":v.id,"status":"settled","replayed":v.replayed})))
}
async fn health(State(app): State<App>) -> StatusCode { if sqlx::query_scalar::<_,i32>("SELECT 1").fetch_one(&app.db).await.is_ok() { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE } }
fn render_currency_burn(html:String,enabled:bool)->String {
    let html=html.replace("id=\"transfer-form\"",if enabled{"id=\"transfer-form\" data-currency-burn=\"1\""}else{"id=\"transfer-form\" data-currency-burn=\"0\""});
    if enabled{html.replace("id=\"transfer-burn-shortcut\" hidden","id=\"transfer-burn-shortcut\"")}else{html}
}
fn bank_html(app: &App) -> String {
    let html=include_str!("../../web/bank.html");
    let html=if oidc::enabled(app){html.replace("id=\"oidc-login\" hidden","id=\"oidc-login\"")}else{html.to_owned()};
    let html=if email::recovery_enabled(app){html.replace("id=\"owner-recovery-tab\" hidden","id=\"owner-recovery-tab\"")}else{html};
    let html=render_currency_burn(html,currency_burn_enabled());
    let html=service_hosts::rewrite_links(app,html);
    match &app.landing_host { Some(host)=>html.replace("href=\"/\"",&format!("href=\"https://{host}/\"")), None=>html }
}
async fn landing(State(app): State<App>, headers: HeaderMap) -> Html<String> {
    let host=headers.get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if app.bank_host.as_deref()==Some(host.as_str()) { return Html(bank_html(&app)); }
    let html=service_hosts::rewrite_links(&app,include_str!("../../web/landing.html").to_owned());
    Html(html.replace("<!-- CURRENCY_REGISTRY -->", &landing_registry::render(&app.db).await))
}
async fn bank(State(app): State<App>) -> Html<String> { Html(bank_html(&app)) }
async fn pay_home(State(app):State<App>) -> Html<String> {
    Html(service_hosts::rewrite_links(&app,include_str!("../../web/pay-home.html").to_owned()))
}
async fn pay_test_page(State(app):State<App>) -> Html<String> { Html(service_hosts::rewrite_links(&app,include_str!("../../web/pay-test.html").to_owned())) }
async fn pay_test_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/pay-test.js")) }
async fn terminal_page() -> Html<String> {
    let html=include_str!("../../web/terminal.html");
    if std::env::var("VELORA_TERMINAL_DEV").as_deref()==Ok("1") {
        Html(html.replace("data-terminal-dev=\"false\"", "data-terminal-dev=\"true\""))
    } else { Html(html.to_owned()) }
}
async fn terminal_receipt_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/terminal-receipt.js")) }
async fn terminal_receipt_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/terminal-receipt.css")) }
async fn terminal_devpad_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/terminal-devpad.js")) }
async fn terminal_devpad_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/terminal-devpad.css")) }
async fn terminal_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/terminal.css")) }
async fn terminal_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/terminal.js")) }
async fn auth_ui_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/auth-ui.css")) }
async fn auth_ui_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/auth-ui.js")) }
async fn landing_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/landing.css")) }
async fn interaction_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/interaction.css")) }
async fn css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/style.css")) }
async fn i18n_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/i18n.js")) }
async fn auth_hero() -> impl IntoResponse { ([(header::CONTENT_TYPE, "image/jpeg")], include_bytes!("../../web/auth-hero.jpg").to_vec()) }
async fn mark() -> impl IntoResponse { ([(header::CONTENT_TYPE,"image/svg+xml; charset=utf-8")],include_str!("../../web/velora-mark.svg")) }
async fn extensions_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/extensions.js")) }
async fn atm_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/atm.js")) }
async fn access_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/access.js")) }
async fn js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/bank.js")) }
async fn product_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/products.js")) }
async fn regulation_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/regulation.js")) }
async fn investments_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/investments.js")) }
async fn developers_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/developers.css")) }
async fn developers(State(app): State<App>) -> Html<String> {
    let mut html=service_hosts::rewrite_links(&app,include_str!("../../web/developers.html").to_owned());
    if let Some(url)=service_hosts::bank_url(&app,"/api/v1/catalog"){
        html=html.replace("http://localhost:8080/api/v1/catalog",&url);
    }
    Html(html)
}
async fn openapi(State(app):State<App>) -> Api<Json<Value>> {
    let Json(mut spec)=json_text(include_str!("../../web/api-specification.json"))?;
    if let Some(url)=service_hosts::bank_url(&app,"/api/v1"){spec["servers"]=json!([{"url":url}]);}
    if let Some(paths)=spec.get_mut("paths").and_then(Value::as_object_mut){
        for (path,item) in paths{
            let host=if path.starts_with("/device/"){app.services.terminal.as_deref()}
                else if path.starts_with("/pay/"){app.services.pay.as_deref()}else{None};
            if let Some(host)=host { item["servers"]=json!([{"url":format!("https://{host}/api/v1")}]); }
        }
    }
    Ok(Json(spec))
}
async fn engagement_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/engagement.js")) }
async fn support_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/support.js")) }
async fn management_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/management.js")) }
async fn monetary_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/monetary.js")) }
async fn economy_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/economy.js")) }
async fn fx_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/fx.js")) }
async fn network_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/network.js")) }
async fn frozen(State(app): State<App>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let allowed = matches!(path, "/api/v1/account/deletion/cancel" | "/api/v1/auth/login" | "/api/v1/auth/logout" | "/api/v1/auth/browser/logout" | "/api/v1/auth/browser/session" | "/api/v1/mini/logout");
    let read_only = req.method() == axum::http::Method::GET || req.method() == axum::http::Method::HEAD || req.method() == axum::http::Method::OPTIONS;
    if path.starts_with("/api/v1/") && !allowed && !read_only {
        if let Ok(token) = bearer(req.headers()) {
            if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
                let hash = Sha256::digest(token.as_bytes()).to_vec();
                match sqlx::query_scalar::<_, Option<i64>>("SELECT u.deletion_due_at FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch()").bind(hash).fetch_optional(&app.db).await {
                    Ok(Some(Some(_)))=>return (StatusCode::FORBIDDEN, Json(json!({"error":"account_frozen"}))).into_response(),
                    Err(_)=>return (StatusCode::SERVICE_UNAVAILABLE,Json(json!({"error":"database_error"}))).into_response(),
                    _=>{}
                }
            }
        }
    }
    next.run(req).await
}
async fn policy(State(app): State<App>, req: Request, next: Next) -> Response {
    let host=req.headers().get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if req.uri().path()!="/healthz" && !app.hosts.contains(&host) { return StatusCode::MISDIRECTED_REQUEST.into_response(); }
    if let Some(response)=service_hosts::guard(&app,&host,&req) { return response; }
    let is_mini=matches!(req.uri().path(),"/mini"|"/mini/bank");
    if req.uri().path().starts_with("/api/v1/") && !matches!(*req.method(),axum::http::Method::GET|axum::http::Method::HEAD|axum::http::Method::OPTIONS) && (browser::session_cookie(req.headers()).is_some() && !req.headers().contains_key(header::AUTHORIZATION) || (req.uri().path().starts_with("/api/v1/auth/browser/")||req.uri().path()=="/api/v1/auth/telegram/finish")) && !browser::same_origin(req.headers(),&host){return (StatusCode::FORBIDDEN,Json(json!({"error":"forbidden"}))).into_response();}
    let mut res=next.run(req).await;
    let h=res.headers_mut();
    for (name,value) in [("cache-control","no-store"),("x-content-type-options","nosniff"),("referrer-policy","no-referrer"),("x-frame-options","DENY"),("content-security-policy","default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"),("permissions-policy","camera=(), microphone=(), geolocation=()")]{ h.insert(axum::http::HeaderName::from_static(name),axum::http::HeaderValue::from_static(value)); }
    if is_mini {
        // Telegram Web embeds the Mini App. Other pages and APIs stay frame-denied.
        h.remove("x-frame-options");
        h.insert(header::CONTENT_SECURITY_POLICY,axum::http::HeaderValue::from_static("default-src 'none'; script-src 'self' https://telegram.org/js/telegram-web-app.js; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors https://web.telegram.org; form-action 'none'"));
    }
    res
}
fn healthcheck() -> bool {
    use std::io::{Read,Write};
    let Ok(mut s)=std::net::TcpStream::connect_timeout(&"127.0.0.1:8080".parse().unwrap(),Duration::from_secs(2)) else {return false};
    let _=s.set_read_timeout(Some(Duration::from_secs(3)));
    if s.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").is_err(){return false;}
    let mut response=String::new(); s.read_to_string(&mut response).is_ok() && response.starts_with("HTTP/1.1 200")
}
fn bounded_env(key:&str,default:u32,min:u32,max:u32)->Result<u32,Box<dyn std::error::Error>> {
    match std::env::var(key) {
        Ok(raw)=>raw.parse::<u32>().ok().filter(|v|(*v>=min)&&(*v<=max)).ok_or_else(||format!("invalid {key}").into()),
        Err(std::env::VarError::NotPresent)=>Ok(default),
        Err(_)=>Err(format!("invalid {key}").into()),
    }
}
#[tokio::main]
async fn main()->Result<(),Box<dyn std::error::Error>>{
 if std::env::args().nth(1).as_deref()==Some("--healthcheck"){std::process::exit(if healthcheck(){0}else{1});}
 tracing_subscriber::fmt().with_ansi(false).with_max_level(diagnostics::level()).init();
 if std::env::args().nth(1).as_deref()==Some("--version"){println!("velora-server SQLite candidate {}",env!("CARGO_PKG_VERSION"));return Ok(());}
 let raw=std::env::var("SQLITE_PATH")?;let path=Path::new(&raw);if !path.is_absolute()||path.file_name().is_none(){return Err("SQLITE_PATH must be an absolute file path".into());}
 let env=std::env::var("APP_ENV")?;if env!="development"{return Err("SQLite candidate only: APP_ENV=development required until live parity is verified".into());}
 if std::env::var_os("DATABASE_URL").is_some()||std::env::var_os("MIGRATION_DATABASE_URL").is_some(){return Err("Do not supply PostgreSQL URLs to SQLite candidate".into());}
 let parent=path.parent().ok_or("invalid SQLite path")?;
 if !parent.is_dir(){return Err("create private SQLite parent directory first".into());}
 #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;if std::fs::metadata(parent)?.permissions().mode()&0o077!=0{return Err("SQLite directory must be private (0700)".into());}}
 let init=std::env::args().nth(1).as_deref()==Some("--init");
 if init==path.exists(){return Err(if init{"refusing to initialize existing SQLite file"}else{"SQLite file missing: run --init explicitly"}.into());}
 if std::fs::symlink_metadata(parent)?.file_type().is_symlink(){return Err("SQLite directory cannot be a symlink".into());}
 if init {
   let mut o=std::fs::OpenOptions::new();o.write(true).create_new(true);
   #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;o.mode(0o600);}
   o.open(path)?;
 } else {let m=std::fs::symlink_metadata(path)?;if !m.is_file()||m.len()==0{return Err("not an initialized SQLite database".into());}
   #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;if m.permissions().mode()&0o077!=0{return Err("SQLite file must be private (0600)".into());}}
 }
 let db=if init{core::open(path).await}else{core::open_existing(path).await}.map_err(|e|{
    let phase=if init{"initialization"}else{"migration/open"};
    eprintln!("Velora SQLite {phase} failed: {e:?}");
    "SQLite initialization or migration failed"
 })?;
 if init{db.close().await;return Ok(());}
    let hosts:Vec<String>=std::env::var("ALLOWED_HOSTS")?.split(',').map(|s|s.trim().to_ascii_lowercase()).filter(|s|!s.is_empty()).collect();
    if hosts.is_empty() || hosts.iter().any(|s|!service_hosts::valid_authority(s)) || hosts.iter().collect::<std::collections::BTreeSet<_>>().len()!=hosts.len() { return Err("invalid ALLOWED_HOSTS".into()); }
    let optional_host=|key: &str| -> Result<Option<String>,Box<dyn std::error::Error>> {
        let host=std::env::var(key).unwrap_or_default().trim().to_ascii_lowercase();
        if host.is_empty() { return Ok(None); }
        if !hosts.contains(&host) { return Err(format!("{key} not in ALLOWED_HOSTS").into()); }
        Ok(Some(host))
    };
    let bank_host=optional_host("BANK_HOST")?;
    let landing_host=optional_host("LANDING_HOST")?;
    if bank_host.is_some()!=landing_host.is_some() || (bank_host.is_some() && bank_host==landing_host) {return Err("configure two distinct hosts or neither".into());}
    let services=service_hosts::ServiceHosts{pay:optional_host("PAY_HOST")?,merchant:optional_host("MERCHANT_HOST")?,terminal:optional_host("TERMINAL_HOST")?,developers:optional_host("DEVELOPERS_HOST")?};
    if bank_host.is_none() && [&services.pay,&services.merchant,&services.terminal,&services.developers].into_iter().any(Option::is_some){return Err("dedicated service hosts require BANK_HOST and LANDING_HOST".into());}
    let mut role_hosts=std::collections::BTreeSet::new();
    for host in [&bank_host,&landing_host,&services.pay,&services.merchant,&services.terminal,&services.developers].into_iter().flatten(){
        if !role_hosts.insert(host.as_str()){return Err("bank, landing and service hosts must be distinct".into());}
    }
let password_slots=bounded_env("VELORA_PASSWORD_SLOTS",1,1,8)?;
 let app=App{db,hosts:Arc::new(hosts),password_slots:Arc::new(Semaphore::new(password_slots as usize)),bank_host,landing_host,services,mfa_key:mfa::configured_key()?};
 tracing::info!(event="startup_config",smtp_configured=mail::configured(),mini_configured=mini::launch_url(&app).is_some(),oidc_configured=oidc::enabled(&app),mfa_configured=app.mfa_key.is_some(),http_logging=diagnostics::enabled("VELORA_LOG_HTTP"),navigation_logging=diagnostics::enabled("VELORA_LOG_NAVIGATION"),currency_burn_enabled=currency_burn_enabled(),"Velora runtime configuration");
 let pay_targets=pay_hooks::configure(&app.db).await?;pay_hooks::spawn(app.db.clone(),pay_targets)?;
 telegram::spawn(app.clone());maintenance::spawn(app.db.clone());account::spawn_purge(app.db.clone());
    let router=Router::new()
    .route("/api/v1/diagnostics/page",post(diagnostics::page))
    .route("/api/v1/service-links",get(service_hosts::links))
    .route("/pay",get(pay_home))
    .route("/api/v1/mini/page-event",post(diagnostics::page))
    .route("/assets/mfa.js",get(mfa::js))
    .route("/api/v1/security/step-up",post(email::step_up))
    .route("/api/v1/security/mfa",get(mfa::status))
    .route("/api/v1/security/mfa/begin",post(mfa::begin))
    .route("/api/v1/security/mfa/confirm",post(mfa::confirm))
    .route("/api/v1/security/mfa/cancel",post(mfa::cancel))
    .route("/api/v1/security/mfa/change",post(mfa::change))
    .route("/api/v1/account/deletion",get(account::status).post(account::request))
    .route("/api/v1/account/deletion/cancel",post(account::cancel))
    .route("/auth/telegram/start",get(oidc::start))
    .route("/auth/telegram/callback",get(oidc::callback))
    .route("/api/v1/auth/telegram/finish",post(oidc::finish))
    .route("/api/v1/auth/browser/session",post(browser::adopt))
    .route("/api/v1/auth/browser/logout",post(browser::logout))
    .route("/api/v1/auth/email/register",post(email::register))
    .route("/api/v1/auth/email/verify",post(email::verify))
    .route("/api/v1/auth/email/login",post(email::login))
    .route("/api/v1/auth/browser/recovery",post(email::redeem_recovery))
    .route("/api/v1/auth/email/forgot",post(email::forgot))
    .route("/api/v1/auth/email/reset",post(email::reset))
    .route("/assets/auth-hero.jpg",get(auth_hero))
    .route("/api/v1/mini/admin/exchange",post(admin::exchange))
    .route("/api/v1/mini/admin/recovery",post(admin::issue_recovery))
    .route("/api/v1/mini/admin/card-authorization",get(issuer_authorization::platform_get).post(issuer_authorization::platform_update))
    .route("/api/v1/managed-banks/{id}/card-authorization",get(issuer_authorization::managed_get).post(issuer_authorization::managed_update))
    .route("/api/v1/network/merchants/{id}/card-authorization",get(merchant_authorization::get).post(merchant_authorization::update))
    .route("/api/v1/mini/admin/payment-tariffs",get(network::admin_tariffs))
    .route("/api/v1/mini/admin/payment-tariffs/{currency}",post(network::admin_tariff_edit))
    .route("/api/v1/mini/admin/users/{id}",get(admin::user).post(admin::edit_user))
    .route("/api/v1/mini/admin/users/{id}/balance",post(admin_operations::balance))
    .route("/api/v1/mini/admin/users/{id}/card",post(admin_operations::card))
    .route("/api/v1/mini/admin/users/{id}/role",post(admin_operations::roles))
    .route("/api/v1/mini/admin/support",get(admin_operations::tickets))
    .route("/api/v1/mini/admin/support/{id}",get(admin_operations::ticket).post(admin_operations::edit_ticket))
    .route("/api/v1/mini/admin/banks",get(admin::banks).post(admin_operations::create_bank))
    .route("/api/v1/mini/admin/bank-terms",get(admin_operations::bank_terms))
    .route("/api/v1/mini/admin/catalog",get(admin_operations::catalog).post(admin_operations::edit_catalog))
    .route("/api/v1/mini/admin/bank-applications",get(admin_operations::applications))
    .route("/api/v1/mini/admin/bank-applications/{id}",post(admin_operations::review_bank))
    .route("/api/v1/mini/admin/banks/{id}",get(admin::bank).post(admin::edit_bank))
    .route("/api/v1/mini/admin/banks/{id}/staff",post(admin::edit_staff))
    .route("/api/v1/mini/admin/banks/{id}/policy",post(admin::edit_policy))
    .route("/api/v1/mini/admin/banks/{id}/license",post(admin::edit_license))
    .route("/api/v1/mini/admin/banks/{id}/product",post(admin::edit_product))
    .route("/api/v1/mini/admin/users/{id}/{action}",post(admin::change_user))
    .route("/api/v1/mini/admin/audit",get(admin::audit))
    .route("/api/v1/mini/admin/overview",get(admin::overview))
    .route("/api/v1/mini/admin/users",get(admin::users))
    .route("/api/v1/mini/admin/finance",get(admin::finance))
    .route("/api/v1/mini/admin/jobs",get(admin::jobs))
    .route("/api/v1/mini/admin/schema",get(admin::schema))
    .route("/api/v1/mini/admin/actions/{action}",post(admin::action))
    .route("/mini",get(mini::page))
    .route("/mini/bank",get(mini::bank_page))
    .route("/api/v1/mini/bank-session",post(mini::bank_session))
    .route("/assets/interaction.css",get(interaction_css))
    .route("/assets/mini-storage.js",get(mini::storage_js))
    .route("/assets/mini.js",get(mini::js))
    .route("/assets/mini.css",get(mini::css))
    .route("/assets/mini-admin.js",get(mini::admin_js))
    .route("/assets/mini-admin.css",get(mini::admin_css))
    .route("/api/v1/mini/exchange",post(mini::exchange))
    .route("/api/v1/mini/resume",post(mini::resume))
    .route("/api/v1/mini/view/{view}",get(mini::read))
    .route("/api/v1/mini/admin",get(mini::admin)).route("/api/v1/mini/register",post(mini::register))
    .route("/api/v1/mini/logout",post(mini::logout))
    .route("/api/v1/mini/email",get(mini::email_state).post(mini::email_attach))
    .route("/api/v1/mini/email/confirm",post(mini::email_confirm))
    .route("/api/v1/telegram/mini",get(mini::settings).post(mini::consent))
    .route("/api/v1/workspace",get(workspace::snapshot))
    .route("/api/v1/workspace/{action}",post(workspace::change))
    .route("/api/v1/receipts/{journal}/{account}",get(workspace::receipt))
    .route("/api/v1/requests/{id}",get(workspace::request_detail))
    .route("/assets/workspace.js",get(workspace::js))
    .route("/api/v1/planning",get(planning::snapshot))
    .route("/api/v1/planning/export",get(planning::export))
    .route("/api/v1/planning/categories",get(planning::categories))
    .route("/api/v1/planning/recipient/{id}",get(planning::recipient))
    .route("/api/v1/planning/notes",post(planning::notes))
    .route("/api/v1/planning/{action}",post(planning::change))
    .route("/assets/planning.js",get(planning::js))
    .route("/api/v1/reports/history",get(reports::history))
    .route("/api/v1/reports/summary",get(reports::summary))
    .route("/api/v1/reports/export",get(reports::export))
    .route("/assets/reports.js",get(reports::js))
    .route("/assets/extensions.js",get(extensions_js))
    .route("/api/v1/extensions",get(extensions::snapshot))
    .route("/api/v1/extensions/{action}",post(extensions::change))
    .route("/assets/access.js",get(access_js))
    .route("/assets/atm.js",get(atm_js))
    .route("/atm",get(bank))
    .route("/assets/pay-checkout.js",get(pay_checkout::js))
    .route("/assets/pay-checkout.css",get(pay_checkout::css))
    .route("/api/v1/pay/checkout/{id}",get(pay_checkout::detail))
    .route("/api/v1/pay/checkout/{id}/qr.svg",get(pay_checkout::qr))
    .route("/api/v1/network/terminals/{id}/authorization",get(terminal_authorization::get).post(terminal_authorization::update))
    .route("/api/v1/cards/{id}/reveal/challenge",post(products::card_reveal_challenge))
    .route("/api/v1/cards/{id}/reveal",post(products::card_reveal))
    .route("/api/v1/network/payments/{id}/authorize-card",post(network::authorize_number))
    .route("/api/v1/network/payments/{id}/authorize-fast-pay",post(network::authorize_fast_pay))
    .route("/merchant",get(network::merchant_page))
    .route("/assets/merchant.css",get(network::merchant_css))
    .route("/assets/merchant.js",get(network::merchant_js))
    .route("/api/v1/network/merchant-payments",get(network::merchant_payments))
    .route("/api/v1/atm",get(atm::snapshot))
    .route("/api/v1/history/export",get(atm::statement))
    .route("/api/v1/atm/movements",post(atm::movement))
    .route("/api/v1/security/password",post(access::change_password))
    .route("/api/v1/security/password/initial",post(access::set_initial_password))
    .route("/api/v1/security/sessions",get(access::sessions))
    .route("/api/v1/security/login-history",get(access::login_history))
    .route("/api/v1/security/sessions/revoke-others",post(access::revoke_others))
    .route("/api/v1/security/sessions/{id}/revoke",post(access::revoke))
    .route("/api/v1/developer/keys",get(access::keys).post(access::issue))
    .route("/api/v1/developer/keys/{id}/revoke",post(access::revoke_key))
    .route("/api/v1/developer/accounts",get(access::accounts))
    .route("/api/v1/developer/history",get(access::history)).route("/pay/test",get(pay_test_page)).route("/pay/test/{id}",get(pay_test_page)).route("/assets/pay-test.js",get(pay_test_js)).route("/pay/{id}",get(pay_checkout::page)).route("/api/v1/pay/test/sessions",post(pay_test::create)).route("/api/v1/pay/test/sessions/{id}",get(pay_test::detail)).route("/api/v1/pay/test/sessions/{id}/confirm",post(pay_test::confirm)).route("/terminal",get(terminal_page)).route("/assets/terminal-receipt.js",get(terminal_receipt_js)).route("/assets/terminal-receipt.css",get(terminal_receipt_css)).route("/assets/terminal-devpad.js",get(terminal_devpad_js)).route("/assets/terminal-devpad.css",get(terminal_devpad_css)).route("/assets/terminal.js",get(terminal_js)).route("/assets/terminal.css",get(terminal_css)).route("/api/v1/network/terminals/{id}/credential",get(devices::status).post(devices::issue)).route("/api/v1/network/terminals/{id}/credential/revoke",post(devices::revoke)).route("/api/v1/device/info",get(devices::info)).route("/api/v1/device/payments",get(devices::list).post(devices::create)).route("/api/v1/device/payments/{id}",get(devices::detail)).route("/api/v1/device/payments/{id}/{action}",post(devices::step)).route("/",get(landing)).route("/assets/landing.css",get(landing_css)).route("/bank",get(bank)).route("/assets/style.css",get(css)).route("/assets/auth-ui.css",get(auth_ui_css)).route("/assets/auth-ui.js",get(auth_ui_js)).route("/assets/i18n.js",get(i18n_js)).route("/assets/velora-mark.svg",get(mark)).route("/assets/bank.js",get(js)).route("/healthz",get(health)).route("/api/v1/catalog",get(catalog)).route("/api/v1/auth/register",post(register)).route("/api/v1/auth/login",post(login)).route("/api/v1/auth/logout",post(logout)).route("/api/v1/me",get(me)).route("/api/v1/history",get(history)).route("/api/v1/transfers",post(transfer)).route("/api/v1/transfers/quote",post(transfer_quote)).route("/api/v1/companies",get(companies::list).post(companies::establish)).route("/api/v1/companies/quote",get(companies::quote)).route("/assets/products.js",get(product_js)).route("/api/v1/cards",get(products::cards).post(products::issue)).route("/api/v1/cards/{id}",get(products::card_detail)).route("/api/v1/cards/{id}/status",post(products::card_change)).route("/api/v1/companies/{id}/movements",get(products::company_history).post(products::company_move)).route("/api/v1/licenses",get(products::licenses)).route("/api/v1/bank-applications",get(products::bank_list).post(products::bank_submit)).route("/api/v1/bank-applications/quote",get(products::bank_quote)).route("/api/v1/bank-applications/{id}/cancel",post(products::bank_cancel)).route("/assets/network.js",get(network_js)).route("/api/v1/network/quote",get(network::quote)).route("/api/v1/network/merchants",get(network::merchants).post(network::register)).route("/api/v1/network/terminals",post(network::terminal)).route("/api/v1/network/payments",get(network::list).post(network::create)).route("/api/v1/network/payments/{id}",get(network::detail)).route("/api/v1/network/payments/{id}/authorize",post(network::authorize)).route("/api/v1/network/payments/{id}/{action}",post(network::transition)).route("/assets/regulation.js",get(regulation_js)).route("/api/v1/permissions",get(regulation::permissions)).route("/api/v1/regulator/applications",get(regulation::queue)).route("/api/v1/regulator/applications/{id}/decision",post(regulation::decide)).route("/api/v1/banks",get(regulation::banks)).route("/api/v1/progression",get(regulation::progression).post(regulation::claim)).route("/api/v1/accounts",post(regulation::open)).route("/api/v1/settlements",post(regulation::settle)).route("/assets/fx.js",get(fx_js)).route("/api/v1/fx/markets",get(fx::markets)).route("/api/v1/fx/markets/{market}",get(fx::book)).route("/api/v1/fx/benchmarks",get(fx::benchmarks)).route("/api/v1/fx/markets/{market}/candles",get(fx::candles)).route("/api/v1/fx/wallets",post(fx::open)).route("/api/v1/fx/orders",get(fx::orders).post(fx::place)).route("/api/v1/fx/orders/{id}/cancel",post(fx::cancel)).route("/assets/economy.js",get(economy_js)).route("/api/v1/retail/terms",get(economy::terms)).route("/api/v1/retail/contracts",get(economy::contracts).post(economy::open)).route("/api/v1/retail/contracts/{id}/close",post(economy::close)).route("/api/v1/retail/contracts/{id}/repay",post(economy::repay)).route("/api/v1/retail/repayments",get(economy::repayments)).route("/api/v1/shop/purchases",get(economy::purchases)).route("/api/v1/jobs",get(economy::jobs).post(economy::create_job)).route("/api/v1/jobs/{id}/{action}",post(economy::job_action)).route("/assets/monetary.js",get(monetary_js)).route("/api/v1/central-banks",get(monetary::list).post(monetary::charter)).route("/api/v1/central-banks/{cb}",get(monetary::detail)).route("/api/v1/central-banks/{cb}/governance",get(monetary::governance).post(monetary::submit)).route("/api/v1/central-banks/{cb}/proposals/{id}/decision",post(monetary::decide)).route("/assets/management.js",get(management_js)).route("/api/v1/managed-banks",get(management::list)).route("/api/v1/managed-banks/{bank}",get(management::detail)).route("/api/v1/managed-banks/{bank}/{action}",post(management::change)).route("/assets/investments.js",get(investments_js)).route("/assets/support.js",get(support_js)).route("/api/v1/investments",get(investments::snapshot)).route("/api/v1/investments/{action}",post(investments::change)).route("/api/v1/support",get(support::snapshot)).route("/api/v1/support/tickets/{id}",get(support::detail)).route("/api/v1/support/actions/{action}",post(support::change)).route("/developers",get(developers)).route("/assets/developers.css",get(developers_css)).route("/developers/api-specification.json",get(openapi)).route("/developers/openapi.json",get(openapi)).route("/assets/engagement.js",get(engagement_js)).route("/api/v1/notifications",get(engagement::inbox)).route("/api/v1/notifications/read",post(engagement::mark)).route("/api/v1/loyalty",get(engagement::loyalty)).route("/api/v1/loyalty/{id}/claim",post(engagement::claim)).route("/api/v1/telegram",get(telegram::status)).route("/api/v1/telegram/begin",post(telegram::begin)).route("/api/v1/telegram/confirm",post(telegram::confirm)).route("/api/v1/telegram/unlink",post(telegram::unlink)).layer(axum::extract::DefaultBodyLimit::max(16*1024)).layer(middleware::from_fn_with_state(app.clone(),policy)).layer(middleware::from_fn_with_state(app.clone(),frozen)).layer(middleware::from_fn_with_state(app.clone(),diagnostics::http)).with_state(app.clone());
    let router=Router::new().fallback_service(router)
        .layer(middleware::from_fn_with_state(app,service_hosts::route_documents));
    let listener=tokio::net::TcpListener::bind(std::env::var("APP_BIND").unwrap_or_else(|_|"127.0.0.1:8080".into())).await?;
    tracing::info!("Velora simulation listening");
    axum::serve(listener,router).with_graceful_shutdown(shutdown_signal()).await?;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut term)=>{tokio::select!{ _=tokio::signal::ctrl_c()=>{}, _=term.recv()=>{} }}
            Err(_)=>{let _=tokio::signal::ctrl_c().await;}
        }
    }
    #[cfg(not(unix))]
    {let _=tokio::signal::ctrl_c().await;}
    tracing::info!("Shutdown requested; draining HTTP requests");
}

#[cfg(test)]
mod currency_burn_markup_tests {
    #[test]
    fn reports_runtime_flag_without_disrupting_mini_body_marker(){
        for (enabled,flag) in [(false,"0"),(true,"1")] {
            let html=super::render_currency_burn(include_str!("../../web/bank.html").to_owned(),enabled);
            assert!(html.contains(&format!("id=\"transfer-form\" data-currency-burn=\"{flag}\"")));
            assert_eq!(html.contains("id=\"transfer-burn-shortcut\" hidden"),!enabled);
            assert!(html.contains("<body class=\"bank\">"),"Mini App's shared bank document requires this marker");
        }
    }
}
