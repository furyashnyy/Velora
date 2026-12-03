mod mfa;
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
mod engagement;
mod telegram;
mod investments;
mod support;
mod management;
mod monetary;
mod economy;
mod fx;
mod regulation;
mod companies;
mod products;
mod network;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::{SaltString, rand_core::OsRng}};
use axum::{Router, Json, extract::{State, Request}, http::{HeaderMap, StatusCode, header}, middleware::{self, Next}, response::{IntoResponse, Response, Html}, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use std::{sync::Arc, time::Duration};
use tokio::sync::Semaphore;
use uuid::Uuid;
use velora_money::{parse_amount, valid_username};

const CURRENCY: &str = "SIM:VLR";
#[derive(Clone)]
struct App { db: PgPool, hosts: Arc<Vec<String>>, password_slots: Arc<Semaphore>, bank_host: Option<String>, landing_host: Option<String>, mfa_key: Option<[u8;32]> }
#[derive(Debug)]
struct ApiError(StatusCode, &'static str);
type Api<T> = Result<T, ApiError>;
impl IntoResponse for ApiError {
    fn into_response(self) -> Response { (self.0, Json(json!({"error": self.1}))).into_response() }
}
impl From<sqlx::Error> for ApiError {
    fn from(_: sqlx::Error) -> Self { tracing::error!("database operation failed"); Self(StatusCode::INTERNAL_SERVER_ERROR,"database_error") }
}
fn bad(code: &'static str) -> ApiError { ApiError(StatusCode::BAD_REQUEST,code) }
fn unauthorized() -> ApiError { ApiError(StatusCode::UNAUTHORIZED,"unauthorized") }
fn conflict(code: &'static str) -> ApiError { ApiError(StatusCode::CONFLICT, code) }
fn hash_token(t: &str) -> Vec<u8> { Sha256::digest(t.as_bytes()).to_vec() }
async fn actor(app: &App, h: &HeaderMap) -> Api<Uuid> {
    let t = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|s| s.strip_prefix("Bearer ")).filter(|s| s.len()==64 && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(unauthorized)?;
    sqlx::query_scalar("SELECT user_id FROM sessions WHERE token_hash=$1 AND expires_at>now()")
        .bind(hash_token(t)).fetch_optional(&app.db).await?.ok_or_else(unauthorized)
}
async fn throttle(app: &App, key: &str, max: i32) -> Api<()> {
    let count: i32 = sqlx::query_scalar("INSERT INTO auth_attempts VALUES($1,now(),1) ON CONFLICT(bucket) DO UPDATE SET attempts=CASE WHEN auth_attempts.window_start<now()-interval '1 minute' THEN 1 ELSE least(auth_attempts.attempts+1,1000000) END, window_start=CASE WHEN auth_attempts.window_start<now()-interval '1 minute' THEN now() ELSE auth_attempts.window_start END RETURNING attempts").bind(key).fetch_one(&app.db).await?;
    if count>max { return Err(ApiError(StatusCode::TOO_MANY_REQUESTS,"rate_limited")); } Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials { username: String, password: String }
async fn password_hash(app: &App, pass: String) -> Api<String> {
    let permit=app.password_slots.clone().try_acquire_owned().map_err(|_| ApiError(StatusCode::TOO_MANY_REQUESTS,"busy"))?;
    tokio::task::spawn_blocking(move || { let _permit=permit; Argon2::default().hash_password(pass.as_bytes(), &SaltString::generate(&mut OsRng)).map(|h|h.to_string()) }).await.map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR,"auth_error"))?.map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR,"auth_error"))
}
async fn register(State(app): State<App>, Json(c): Json<Credentials>) -> Api<Json<Value>> {
    throttle(&app,"register:global",20).await?;
    if !valid_username(&c.username) || !(12..=128).contains(&c.password.len()) { return Err(bad("invalid_credentials_format")); }
    let ph=password_hash(&app,c.password).await?;
    let t=format!("{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple());
    let v:Value=sqlx::query_scalar("SELECT core_register($1,$2,$3)").bind(c.username).bind(ph).bind(hash_token(&t)).fetch_one(&app.db).await?;
    let _=core_result(v)?;
    Ok(Json(json!({"token":t,"expires_in":3600})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginCredentials { username:String, password:String, code:Option<String> }
async fn login(State(app): State<App>, Json(c): Json<LoginCredentials>) -> Api<Json<Value>> {
    throttle(&app,"login-global",120).await?;
    if !valid_username(&c.username) || c.password.len()>128 { return Err(unauthorized()); }
    throttle(&app,&format!("login:{}",c.username),8).await?;
    let supplied=c.code;
    let row=sqlx::query("SELECT id,password_hash FROM users WHERE username=$1").bind(c.username).fetch_optional(&app.db).await?;
    let data=row.map(|r| (r.get::<Uuid,_>("id"),r.get::<String,_>("password_hash")));
    let permit=app.password_slots.clone().try_acquire_owned().map_err(|_| ApiError(StatusCode::TOO_MANY_REQUESTS,"busy"))?;
    let found=tokio::task::spawn_blocking(move || { let _permit=permit; match data { Some((id,h)) => PasswordHash::new(&h).ok().filter(|p| Argon2::default().verify_password(c.password.as_bytes(),p).is_ok()).map(|_|(id,h.clone())), None => { let _=Argon2::default().hash_password(c.password.as_bytes(), &SaltString::generate(&mut OsRng)); None } } }).await.map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR,"auth_error"))?;
    let (user,verified_hash)=found.ok_or_else(unauthorized)?;
    let t=format!("{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple());
    let proof=mfa::proof(&app,user,supplied.as_deref()).await?;
    let protected=proof.id.is_some();
    let valid:bool=sqlx::query_scalar("SELECT mfa_login($1,$2,$3,$4,$5,$6)").bind(user).bind(verified_hash).bind(hash_token(&t)).bind(proof.id).bind(proof.counter).bind(proof.recovery).fetch_one(&app.db).await?;
    if !valid {return Err(if protected {ApiError(StatusCode::FORBIDDEN,"mfa_invalid")} else {unauthorized()});}
    Ok(Json(json!({"token":t,"expires_in":3600})))
}
async fn logout(State(app): State<App>, headers: HeaderMap) -> Api<Json<Value>> {
    let logged_out:bool=sqlx::query_scalar("SELECT core_logout($1)").bind(access::session_hash(&headers)?).fetch_one(&app.db).await?;
    if !logged_out {return Err(unauthorized());}
    Ok(Json(json!({"ok":true})))
}
async fn me(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let username:String=sqlx::query_scalar("SELECT username FROM users WHERE id=$1").bind(u).fetch_one(&app.db).await?;
    let rows=sqlx::query("SELECT a.id,a.book,a.currency,a.balance,COALESCE((SELECT sum(p.amount) FROM payment_intents p JOIN virtual_cards vc ON vc.id=p.card_id WHERE vc.account_id=a.id AND p.status='authorized'),0)::bigint AS reserved,COALESCE((SELECT sum(h.balance) FROM fx_orders f JOIN account_balances h ON h.id=f.hold WHERE f.source=a.id AND f.status='open'),0)::bigint AS fx_reserved FROM account_balances a WHERE a.owner_id=$1 ORDER BY (a.book='velora' AND a.currency='SIM:VLR') DESC,a.currency,a.book").bind(u).fetch_all(&app.db).await?;
    let accounts:Vec<Value>=rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"bank":r.get::<String,_>("book"),"currency":r.get::<String,_>("currency"),"balance_minor":r.get::<i64,_>("balance").to_string(),"reserved_minor":r.get::<i64,_>("reserved").to_string(),"fx_reserved_minor":r.get::<i64,_>("fx_reserved").to_string()})).collect();
    Ok(Json(json!({"username":username,"accounts":accounts})))
}
async fn catalog(State(app): State<App>) -> Api<Json<Value>> {
    let rows=sqlx::query("SELECT code,name,decimals FROM currencies ORDER BY code").fetch_all(&app.db).await?;
    let currencies:Vec<Value>=rows.iter().map(|r|json!({"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"decimals":r.get::<i16,_>("decimals")})).collect();
    let rows=sqlx::query("SELECT id,name,kind,currency FROM institutions ORDER BY kind,id").fetch_all(&app.db).await?;
    let institutions:Vec<Value>=rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"name":r.get::<String,_>("name"),"kind":r.get::<String,_>("kind"),"currency":r.get::<String,_>("currency")})).collect();
    Ok(Json(json!({"currencies":currencies,"institutions":institutions})))
}
async fn history(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let rows=sqlx::query("SELECT j.id,j.event_type,j.currency,p.amount,j.created_at::text AS created_at FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id=$1 ORDER BY j.created_at DESC,j.id DESC LIMIT 100").bind(u).fetch_all(&app.db).await?;
    Ok(Json(json!({"items":rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"type":r.get::<String,_>("event_type"),"currency":r.get::<String,_>("currency"),"amount_minor":r.get::<i64,_>("amount").to_string(),"created_at":r.get::<String,_>("created_at")})).collect::<Vec<_>>()})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer { from_id: Uuid, to_id: Uuid, amount_minor: String }
async fn transfer(State(app): State<App>, h: HeaderMap, Json(t): Json<Transfer>) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("transfer:{u}"),60).await?;
    let key=h.get("idempotency-key").and_then(|s|s.to_str().ok()).and_then(|s|Uuid::parse_str(s).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let amount=parse_amount(&t.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    if t.from_id==t.to_id { return Err(bad("same_account")); }
    let hash=access::session_hash(&h)?;
    let v:Value=sqlx::query_scalar("SELECT core_transfer($1,$2,$3,$4,$5)").bind(hash).bind(key).bind(t.from_id).bind(t.to_id).bind(amount).fetch_one(&app.db).await?;
    core_result(v)
}
fn core_result(v:Value)->Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None=>Ok(Json(v)),
        Some("unauthorized")=>Err(unauthorized()),
        Some("invalid_credentials_format")=>Err(bad("invalid_credentials_format")),
        Some("username_unavailable")=>Err(conflict("username_unavailable")),
        Some("starter_fund_exhausted")=>Err(conflict("starter_fund_exhausted")),
        Some("license_unavailable")=>Err(conflict("license_unavailable")),
        Some("invalid_amount")=>Err(bad("invalid_amount")),
        Some("same_account")=>Err(bad("same_account")),
        Some("recipient_unavailable")=>Err(bad("recipient_unavailable")),
        Some("account_not_found")=>Err(ApiError(StatusCode::NOT_FOUND,"account_not_found")),
        Some("insufficient_funds")=>Err(conflict("insufficient_funds")),
        Some("idempotency_conflict")=>Err(conflict("idempotency_conflict")),
        _=>Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
async fn health(State(app): State<App>) -> StatusCode { if sqlx::query_scalar::<_,i32>("SELECT 1").fetch_one(&app.db).await.is_ok() { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE } }
fn bank_html(app: &App) -> String {
    let html=include_str!("../../web/bank.html");
    match &app.landing_host { Some(host)=>html.replace("href=\"/\"",&format!("href=\"https://{host}/\"")), None=>html.to_owned() }
}
async fn landing(State(app): State<App>, headers: HeaderMap) -> Html<String> {
    let host=headers.get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if app.bank_host.as_deref()==Some(host.as_str()) { return Html(bank_html(&app)); }
    let html=include_str!("../../web/landing.html");
    Html(match &app.bank_host { Some(host)=>html.replace("href=\"/bank\"",&format!("href=\"https://{host}/bank\"")), None=>html.to_owned() })
}
async fn bank(State(app): State<App>) -> Html<String> { Html(bank_html(&app)) }
async fn terminal_page() -> Html<&'static str> { Html(include_str!("../../web/terminal.html")) }
async fn terminal_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/terminal.css")) }
async fn terminal_receipt_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/terminal-receipt.js")) }
async fn terminal_receipt_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/terminal-receipt.css")) }
async fn terminal_devpad_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/terminal-devpad.js")) }
async fn terminal_devpad_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/terminal-devpad.css")) }
async fn terminal_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/terminal.js")) }
async fn css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/style.css")) }
async fn extensions_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/extensions.js")) }
async fn atm_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/atm.js")) }
async fn access_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/access.js")) }
async fn js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/bank.js")) }
async fn product_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/products.js")) }
async fn regulation_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/regulation.js")) }
async fn investments_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/investments.js")) }
async fn developers_css() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/developers.css")) }
async fn developers() -> Html<&'static str> { Html(include_str!("../../web/developers.html")) }
async fn openapi() -> impl IntoResponse { ([(header::CONTENT_TYPE,"application/json; charset=utf-8")],include_str!("../../web/api-specification.json")) }
async fn engagement_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/engagement.js")) }
async fn support_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/support.js")) }
async fn management_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/management.js")) }
async fn monetary_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/monetary.js")) }
async fn economy_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/economy.js")) }
async fn fx_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/fx.js")) }
async fn network_js() -> impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/network.js")) }
async fn policy(State(app): State<App>, req: Request, next: Next) -> Response {
    let host=req.headers().get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if req.uri().path()!="/healthz" && !app.hosts.contains(&host) { return StatusCode::MISDIRECTED_REQUEST.into_response(); }
    let is_mini=req.uri().path()=="/mini";
    let request_id=Uuid::new_v4().to_string();
    let started=std::time::Instant::now();
    let method=req.method().clone();
    let mut res=next.run(req).await;
    if res.status().is_server_error() {
        tracing::warn!(request_id=%request_id,method=%method,status=res.status().as_u16(),elapsed_ms=started.elapsed().as_millis() as u64,"HTTP server error");
    }
    if let Ok(value)=axum::http::HeaderValue::from_str(&request_id){res.headers_mut().insert("x-request-id",value);}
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
async fn main() -> Result<(),Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref()==Some("--healthcheck") { std::process::exit(if healthcheck(){0}else{1}); }
    tracing_subscriber::fmt::init();
    if std::env::args().nth(1).as_deref()==Some("--version") { println!("velora-server {}",env!("CARGO_PKG_VERSION"));return Ok(()); }
    if std::env::args().nth(1).as_deref()==Some("--migrate-only") {
        let migration_url=std::env::var("MIGRATION_DATABASE_URL")?;
        let migration_db=PgPoolOptions::new().max_connections(1).connect(&migration_url).await?;
        sqlx::migrate!("../../migrations").run(&migration_db).await?;
        migration_db.close().await;
        tracing::info!("Database migrations completed");
        return Ok(());
    }
    let url=std::env::var("DATABASE_URL")?;
    let env=std::env::var("APP_ENV")?;
    if env!="development" && env!="production" { return Err("invalid APP_ENV".into()); }
    let hosts:Vec<String>=std::env::var("ALLOWED_HOSTS")?.split(',').map(|s|s.trim().to_ascii_lowercase()).filter(|s|!s.is_empty()).collect();
    if hosts.is_empty() || hosts.iter().any(|s|!s.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'.'|b'-'|b':'))) { return Err("invalid ALLOWED_HOSTS".into()); }
    let optional_host=|key: &str| -> Result<Option<String>,Box<dyn std::error::Error>> {
        let host=std::env::var(key).unwrap_or_default().trim().to_ascii_lowercase();
        if host.is_empty() { return Ok(None); }
        if !hosts.contains(&host) { return Err(format!("{key} not in ALLOWED_HOSTS").into()); }
        Ok(Some(host))
    };
    let bank_host=optional_host("BANK_HOST")?;
    let landing_host=optional_host("LANDING_HOST")?;
    if bank_host.is_some()!=landing_host.is_some() || (bank_host.is_some() && bank_host==landing_host) {return Err("configure two distinct hosts or neither".into());}
    let db_connections=bounded_env("VELORA_DB_CONNECTIONS",12,1,32)?;
    let password_slots=bounded_env("VELORA_PASSWORD_SLOTS",4,1,8)?;
    let db=PgPoolOptions::new().max_connections(db_connections).acquire_timeout(Duration::from_secs(5)).connect(&url).await?;
    // Fail closed on old, dirty, changed or newer schemas; no DDL credentials in runtime.
    let installed=sqlx::query("SELECT version,checksum,success FROM _sqlx_migrations ORDER BY version").fetch_all(&db).await?;
    let expected=sqlx::migrate!("../../migrations");
    if installed.len()!=expected.iter().count() || installed.iter().zip(expected.iter()).any(|(r,m)|r.get::<i64,_>("version")!=m.version || !r.get::<bool,_>("success") || r.get::<Vec<u8>,_>("checksum").as_slice()!=m.checksum.as_ref()) {
        return Err("schema version/checksum mismatch; run migration service before app".into());
    }
    let app=App{db,hosts:Arc::new(hosts),password_slots:Arc::new(Semaphore::new(password_slots as usize)),bank_host,landing_host,mfa_key:mfa::configured_key()?};
    telegram::spawn(app.clone());
    maintenance::spawn(app.db.clone());
    let router=Router::new()
    .route("/assets/mfa.js",get(mfa::js))
    .route("/api/v1/security/mfa",get(mfa::status))
    .route("/api/v1/security/mfa/begin",post(mfa::begin))
    .route("/api/v1/security/mfa/confirm",post(mfa::confirm))
    .route("/api/v1/security/mfa/cancel",post(mfa::cancel))
    .route("/api/v1/security/mfa/change",post(mfa::change))
    .route("/mini",get(mini::page))
    .route("/assets/mini.js",get(mini::js))
    .route("/assets/mini.css",get(mini::css))
    .route("/api/v1/mini/exchange",post(mini::exchange))
    .route("/api/v1/mini/view/{view}",get(mini::read))
    .route("/api/v1/mini/admin",get(mini::admin))
    .route("/api/v1/mini/logout",post(mini::logout))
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
    .route("/api/v1/atm",get(atm::snapshot))
    .route("/api/v1/history/export",get(atm::statement))
    .route("/api/v1/atm/movements",post(atm::movement))
    .route("/api/v1/security/password",post(access::change_password))
    .route("/api/v1/security/sessions",get(access::sessions))
    .route("/api/v1/security/sessions/revoke-others",post(access::revoke_others))
    .route("/api/v1/security/sessions/{id}/revoke",post(access::revoke))
    .route("/api/v1/developer/keys",get(access::keys).post(access::issue))
    .route("/api/v1/developer/keys/{id}/revoke",post(access::revoke_key))
    .route("/api/v1/developer/accounts",get(access::accounts))
    .route("/api/v1/developer/history",get(access::history)).route("/terminal",get(terminal_page)).route("/assets/terminal.css",get(terminal_css)).route("/assets/terminal-receipt.js",get(terminal_receipt_js)).route("/assets/terminal-receipt.css",get(terminal_receipt_css)).route("/assets/terminal-devpad.js",get(terminal_devpad_js)).route("/assets/terminal-devpad.css",get(terminal_devpad_css)).route("/assets/terminal.js",get(terminal_js)).route("/api/v1/network/terminals/{id}/credential",get(devices::status).post(devices::issue)).route("/api/v1/network/terminals/{id}/credential/revoke",post(devices::revoke)).route("/api/v1/device/info",get(devices::info)).route("/api/v1/device/payments",get(devices::list).post(devices::create)).route("/api/v1/device/payments/{id}",get(devices::detail)).route("/api/v1/device/payments/{id}/{action}",post(devices::step)).route("/",get(landing)).route("/bank",get(bank)).route("/assets/style.css",get(css)).route("/assets/bank.js",get(js)).route("/healthz",get(health)).route("/api/v1/catalog",get(catalog)).route("/api/v1/auth/register",post(register)).route("/api/v1/auth/login",post(login)).route("/api/v1/auth/logout",post(logout)).route("/api/v1/me",get(me)).route("/api/v1/history",get(history)).route("/api/v1/transfers",post(transfer)).route("/api/v1/companies",get(companies::list).post(companies::establish)).route("/api/v1/companies/quote",get(companies::quote)).route("/assets/products.js",get(product_js)).route("/api/v1/cards",get(products::cards).post(products::issue)).route("/api/v1/cards/{id}/status",post(products::card_change)).route("/api/v1/companies/{id}/movements",get(products::company_history).post(products::company_move)).route("/api/v1/licenses",get(products::licenses)).route("/api/v1/bank-applications",get(products::bank_list).post(products::bank_submit)).route("/api/v1/bank-applications/quote",get(products::bank_quote)).route("/api/v1/bank-applications/{id}/cancel",post(products::bank_cancel)).route("/assets/network.js",get(network_js)).route("/api/v1/network/quote",get(network::quote)).route("/api/v1/network/merchants",get(network::merchants).post(network::register)).route("/api/v1/network/terminals",post(network::terminal)).route("/api/v1/network/payments",get(network::list).post(network::create)).route("/api/v1/network/payments/{id}",get(network::detail)).route("/api/v1/network/payments/{id}/authorize",post(network::authorize)).route("/api/v1/network/payments/{id}/{action}",post(network::transition)).route("/assets/regulation.js",get(regulation_js)).route("/api/v1/permissions",get(regulation::permissions)).route("/api/v1/regulator/applications",get(regulation::queue)).route("/api/v1/regulator/applications/{id}/decision",post(regulation::decide)).route("/api/v1/banks",get(regulation::banks)).route("/api/v1/progression",get(regulation::progression).post(regulation::claim)).route("/api/v1/accounts",post(regulation::open)).route("/api/v1/settlements",post(regulation::settle)).route("/assets/fx.js",get(fx_js)).route("/api/v1/fx/markets",get(fx::markets)).route("/api/v1/fx/markets/{market}",get(fx::book)).route("/api/v1/fx/benchmarks",get(fx::benchmarks)).route("/api/v1/fx/markets/{market}/candles",get(fx::candles)).route("/api/v1/fx/wallets",post(fx::open)).route("/api/v1/fx/orders",get(fx::orders).post(fx::place)).route("/api/v1/fx/orders/{id}/cancel",post(fx::cancel)).route("/assets/economy.js",get(economy_js)).route("/api/v1/retail/terms",get(economy::terms)).route("/api/v1/retail/contracts",get(economy::contracts).post(economy::open)).route("/api/v1/retail/contracts/{id}/close",post(economy::close)).route("/api/v1/retail/contracts/{id}/repay",post(economy::repay)).route("/api/v1/retail/repayments",get(economy::repayments)).route("/api/v1/shop/products",get(economy::shop)).route("/api/v1/shop/purchases",get(economy::purchases).post(economy::buy)).route("/api/v1/jobs",get(economy::jobs).post(economy::create_job)).route("/api/v1/jobs/{id}/{action}",post(economy::job_action)).route("/assets/monetary.js",get(monetary_js)).route("/api/v1/central-banks",get(monetary::list)).route("/api/v1/central-banks/{cb}",get(monetary::detail)).route("/api/v1/central-banks/{cb}/governance",get(monetary::governance).post(monetary::submit)).route("/api/v1/central-banks/{cb}/proposals/{id}/decision",post(monetary::decide)).route("/assets/management.js",get(management_js)).route("/api/v1/managed-banks",get(management::list)).route("/api/v1/managed-banks/{bank}",get(management::detail)).route("/api/v1/managed-banks/{bank}/{action}",post(management::change)).route("/assets/investments.js",get(investments_js)).route("/assets/support.js",get(support_js)).route("/api/v1/investments",get(investments::snapshot)).route("/api/v1/investments/{action}",post(investments::change)).route("/api/v1/support",get(support::snapshot)).route("/api/v1/support/tickets/{id}",get(support::detail)).route("/api/v1/support/actions/{action}",post(support::change)).route("/developers",get(developers)).route("/assets/developers.css",get(developers_css)).route("/developers/api-specification.json",get(openapi)).route("/developers/openapi.json",get(openapi)).route("/assets/engagement.js",get(engagement_js)).route("/api/v1/notifications",get(engagement::inbox)).route("/api/v1/notifications/read",post(engagement::mark)).route("/api/v1/loyalty",get(engagement::loyalty)).route("/api/v1/loyalty/{id}/claim",post(engagement::claim)).route("/api/v1/telegram",get(telegram::status)).route("/api/v1/telegram/begin",post(telegram::begin)).route("/api/v1/telegram/confirm",post(telegram::confirm)).route("/api/v1/telegram/unlink",post(telegram::unlink)).layer(axum::extract::DefaultBodyLimit::max(16*1024)).layer(middleware::from_fn_with_state(app.clone(),policy)).with_state(app);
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
