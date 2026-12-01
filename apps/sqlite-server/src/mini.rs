use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Init { init_data:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Register { init_data:String, username:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Consent { action:String,password:Option<String>,code:Option<String> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AttachEmail { email:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConfirmEmail { email:String, code:String }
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
fn enabled(app:&App)->Api<()>{launch_url(app).map(|_|()).ok_or_else(||ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_disabled"))}
fn owner_token(token:&str)->bool{token.len()==69&&token.starts_with("vown_")&&token[5..].bytes().all(|b|b.is_ascii_hexdigit())}
async fn stats(app:&App)->Api<Json<Value>> {
    let raw:String=sqlx::query_scalar("SELECT json_object('users',(SELECT count(*) FROM users),'sessions',(SELECT count(*) FROM sessions WHERE expires_at>unixepoch()),'institutions',(SELECT count(*) FROM institutions),'journals',(SELECT count(*) FROM journal))").fetch_one(&app.db).await?;
    let Json(mut v)=json_text(&raw)?;
    v["maintenance"]=core::maintenance::status(&app.db).await?;
    v["admin"]=json!(true);
    v["simulation"]=json!(true);
    v["version"]=json!(env!("CARGO_PKG_VERSION"));
    let now:String=sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')").fetch_one(&app.db).await?;
    v["as_of"]=json!(now);
    Ok(Json(v))
}

pub(crate) async fn page()->Html<&'static str>{Html(include_str!("../../web/mini.html"))}
pub(crate) async fn js()->impl IntoResponse{([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/mini.js"))}
pub(crate) async fn css()->impl IntoResponse{([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/mini.css"))}
pub(crate) async fn exchange(State(app):State<App>,Json(b):Json<Init>)->Api<Json<Value>> {
 enabled(&app)?;let bot=telegram::bot_token().ok_or_else(unauthorized)?;Ok(Json(core::telegram::exchange(&app.db,&b.init_data,&bot).await?))
}
pub(crate) async fn register(State(app):State<App>,Json(b):Json<Register>)->Api<Json<Value>> {
 enabled(&app)?;let bot=telegram::bot_token().ok_or_else(unauthorized)?;Ok(Json(core::telegram::register_telegram(&app.db,&b.init_data,&bot,&b.username).await?))
}
pub(crate) async fn owner_session(State(app):State<App>,Json(b):Json<Init>)->Api<Json<Value>> {
 enabled(&app)?;let bot=telegram::bot_token().ok_or_else(unauthorized)?;
 let (id,_)=core::telegram::verify_init(&b.init_data,&bot)?;
 if !owner::permitted(id){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
 let linked:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM telegram_links l JOIN users u ON u.id=l.user_id WHERE l.telegram_id=? AND u.deleted_at IS NULL AND u.email_verified=1)").bind(id).fetch_one(&app.db).await?;
 if linked!=1{return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
 Ok(Json(core::telegram::owner_session(&app.db,id).await?))
}
pub(crate) async fn read(State(app):State<App>,Path(view):Path<String>,h:HeaderMap)->Api<Json<Value>> {
 enabled(&app)?;if !matches!(view.as_str(),"home"|"history"|"notifications"|"cards"){return Err(bad("mini_invalid"));}
 let token=bearer(&h)?;
 let v=core::telegram::read(&app.db,token,&view).await?;
 if v["email_verified"].as_bool()!=Some(true){return Err(ApiError(StatusCode::FORBIDDEN,"email_verification_required"));}
 Ok(Json(v))
}
pub(crate) async fn email_state(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    enabled(&app)?;
    Ok(Json(core::telegram::email_state(&app.db,bearer(&h)?).await?))
}
pub(crate) async fn email_attach(State(app):State<App>,h:HeaderMap,Json(b):Json<AttachEmail>)->Api<Json<Value>> {
    let token=bearer(&h)?;
    enabled(&app)?;
    if !mail::configured(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"smtp_unavailable"));}
    let (mut v,code)=core::telegram::attach_email(&app.db,&token,&b.email).await?;
    let email=v["email"].as_str().unwrap_or_default().to_owned();
    mail::send_code(&email,"verify",&code).await.map_err(|_|ApiError(StatusCode::SERVICE_UNAVAILABLE,"smtp_unavailable"))?;
    v["email_sent"]=json!(true);
    Ok(Json(v))
}
pub(crate) async fn email_confirm(State(app):State<App>,h:HeaderMap,Json(b):Json<ConfirmEmail>)->Api<Json<Value>> {
    let token=bearer(&h)?;
    enabled(&app)?;
    Ok(Json(core::telegram::confirm_email(&app.db,&token,&b.email,&b.code).await?))
}
pub(crate) async fn logout(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
 let token=bearer(&h)?;
 if owner_token(token){core::telegram::owner_logout(&app.db,token).await?;ok()}
 else{core::telegram::logout(&app.db,token).await?;ok()}
}
pub(crate) async fn admin(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    enabled(&app)?;
    let token=bearer(&h)?;
    let id=if owner_token(token){core::telegram::owner_identity(&app.db,token).await?}else{
        let state=core::telegram::email_state(&app.db,token).await?;
        if state["email_verified"].as_bool()!=Some(true){return Err(ApiError(StatusCode::FORBIDDEN,"email_verification_required"));}
        if token.len()!=70 || !token.starts_with("vmini_") || !token[6..].bytes().all(|b|b.is_ascii_hexdigit()) {return Err(unauthorized());}
        let hash=Sha256::digest(token.as_bytes()).to_vec();
        let tid:Option<i64>=sqlx::query_scalar("SELECT l.telegram_id FROM mini_sessions s JOIN telegram_links l ON l.user_id=s.user_id JOIN users u ON u.id=s.user_id AND u.deleted_at IS NULL AND u.email_verified=1 WHERE s.token_hash=? AND s.expires_at>unixepoch()").bind(hash).fetch_optional(&app.db).await?;
        tid.ok_or_else(unauthorized)?
    };
    if !owner::permitted(id){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    throttle(&app,&format!("mini:admin:{id}"),30).await?;
    let v=stats(&app).await?;
    tracing::info!(telegram_owner_id=id,action="mini_admin","owner read-only console");
    Ok(v)
}
pub(crate) async fn settings(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"mini:settings",30).await?;let mut v=core::telegram::settings(&app.db,&session_hash(&h)?).await?;v["configured"]=json!(launch_url(&app).is_some());Ok(Json(v))
}
pub(crate) async fn consent(State(app):State<App>,h:HeaderMap,Json(b):Json<Consent>)->Api<Json<Value>> {
actor(&app,&h).await?;if b.action=="enable"{enabled(&app)?;}let _permit=password_permit(&app)?;let mut v=core::telegram::consent(&app.db,&session_hash(&h)?,app.mfa_key.as_ref(),&b.action,b.password,b.code.as_deref()).await?;v["configured"]=json!(launch_url(&app).is_some());Ok(Json(v))
}
