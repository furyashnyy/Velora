use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Init { init_data:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BankSession { init_data:String, code:Option<String>, bank_token:Option<String> }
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
/// Fast Pay only uses the authenticated full banking session (including any account MFA).
pub(crate) async fn fast_pay_url(app:&App)->Option<String>{
    if !full_bank_enabled(app).await{return None;}
    Some(format!("{}?view=fast-pay",launch_url(app)?))
}
fn enabled(app:&App)->Api<()>{launch_url(app).map(|_|()).ok_or_else(||{tracing::warn!(event="mini_config_invalid",bot_token_valid=telegram::bot_token().is_some(),origin_present=std::env::var("TELEGRAM_MINI_ORIGIN").is_ok_and(|s|!s.trim().is_empty()),"Check TELEGRAM_MINI_ORIGIN (HTTPS origin only), BANK_HOST and ALLOWED_HOSTS");ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_disabled")})}
async fn full_bank_enabled(app:&App)->bool {
    std::env::var("VELORA_MINI_FULL_BANK").map(|v|v.eq_ignore_ascii_case("true")||v=="1").unwrap_or(true)
      && crate::control_ops::mini_full_bank_allowed(&app.db).await
}
pub(crate) async fn page(State(app):State<App>,axum::extract::RawQuery(query):axum::extract::RawQuery)->axum::response::Response{
    if query.as_deref().is_some_and(|q|url::form_urlencoded::parse(q.as_bytes()).any(|(key,value)|key=="view"&&value=="admin")){
        return axum::response::Redirect::to("/mini?view=read").into_response();
    }
    let html=include_str!("../../web/mini.html");
    Html(if full_bank_enabled(&app).await{html.replace("<body>","<body data-full-bank=\"true\">")}else{html.to_owned()}).into_response()
}
pub(crate) async fn bank_page(State(app):State<App>)->Api<Html<String>>{
    enabled(&app)?;
    if !full_bank_enabled(&app).await{return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_bank_disabled"));}
    const PROFILE_END: &str = r#"<p class="vpay-foot">Velora · Финансовая симуляция</p></div></section><section data-panel="account-deletion""#;
    let html=bank_html(&app).replace("<body class=\"bank\">","<body class=\"bank mini-bank\">")
      .replace("<script defer src=\"/assets/i18n.js\">","<script defer src=\"https://telegram.org/js/telegram-web-app.js\"></script><script defer src=\"/assets/mini-storage.js\"></script><script defer src=\"/assets/control-mini-menu.js\"></script><script defer src=\"/assets/i18n.js\">")
      .replace("<section id=\"auth\" class=\"auth rev-auth\">","<section id=\"auth\" class=\"auth rev-auth\" hidden inert>")
      .replace("<main><div id=\"dashboard\"","<section id=\"mini-bank-gate\" class=\"mini-bank-gate\" hidden><h1>Velora</h1><p id=\"mini-bank-message\" role=\"status\"></p><form id=\"mini-bank-proof\" hidden><label>Код двухфакторной защиты<input id=\"mini-bank-code\" autocomplete=\"one-time-code\" maxlength=\"32\" required></label><button class=\"primary\">Продолжить</button></form><a class=\"soft\" href=\"/mini?view=read\">Вернуться в Velora</a></section><main><div id=\"dashboard\"");
    const HOME_FEED: &str = r#"<div class="vx-home-feed">"#;
    let menu = include_str!("../../web/control-mini-bank-menu.html");
    let profile = menu.replace("ENTRY_LOCATION", "profile");
    let home = menu.replace("ENTRY_LOCATION", "home").replace("<h3>Управление Velora</h3>", "");
    Ok(Html(html
        .replacen(PROFILE_END, &format!("{profile}{PROFILE_END}"), 1)
        .replacen(HOME_FEED, &format!("{HOME_FEED}{home}"), 1)))
}
pub(crate) async fn bank_session(State(app):State<App>,h:HeaderMap,Json(b):Json<BankSession>)->Api<Json<Value>>{
    enabled(&app)?;
    if !full_bank_enabled(&app).await{return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_bank_disabled"));}
    let bot=telegram::bot_token().ok_or_else(unauthorized)?;
    Ok(Json(core::telegram::bank_session(&app.db,bearer(&h)?,&b.init_data,&bot,app.mfa_key.as_ref(),b.code.as_deref(),b.bank_token.as_deref()).await?))
}
pub(crate) async fn control_menu_js()->impl IntoResponse{([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/control-mini-menu.js"))}
pub(crate) async fn storage_js()->impl IntoResponse{([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/mini-storage.js"))}
pub(crate) async fn js()->impl IntoResponse{([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/mini.js"))}
pub(crate) async fn css()->impl IntoResponse{([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../../web/mini.css"))}
pub(crate) async fn exchange(State(app):State<App>,Json(b):Json<Init>)->Api<Json<Value>> {
 enabled(&app)?;let bot=telegram::bot_token().ok_or_else(unauthorized)?;Ok(Json(core::telegram::exchange(&app.db,&b.init_data,&bot).await?))
}
pub(crate) async fn resume(State(app):State<App>,h:HeaderMap,Json(b):Json<Init>)->Api<Json<Value>>{
 enabled(&app)?;
 let bot=telegram::bot_token().ok_or_else(unauthorized)?;
 Ok(Json(core::telegram::resume(&app.db,bearer(&h)?,&b.init_data,&bot).await?))
}
pub(crate) async fn register(State(app):State<App>,Json(b):Json<Register>)->Api<Json<Value>> {
 enabled(&app)?;let bot=telegram::bot_token().ok_or_else(unauthorized)?;Ok(Json(core::telegram::register_telegram(&app.db,&b.init_data,&bot,&b.username).await?))
}
pub(crate) async fn read(State(app):State<App>,Path(view):Path<String>,h:HeaderMap,axum::extract::Query(page):axum::extract::Query<HistoryPage>)->Api<Json<Value>> {
 enabled(&app)?;if !matches!(view.as_str(),"home"|"history"|"notifications"|"cards"){return Err(bad("mini_invalid"));}
 let token=bearer(&h)?;
 let v=core::telegram::read_page(&app.db,token,&view,page.before.as_deref()).await?;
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
    tracing::info!(event="mini_email_challenge_created","Awaiting SMTP acceptance");
    let accepted=mail::send_code(&email,"verify",&code).await.is_ok();
    let recorded=core::telegram::finish_email_delivery(&app.db,token,&email,&code,accepted).await?;
    if !accepted {
        tracing::warn!(event="mini_email_delivery_failed",challenge_removed=recorded,"Unsent challenge discarded");
        return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"smtp_unavailable"));
    }
    if !recorded{return Err(conflict("state_changed"));}
    tracing::info!(event="mini_email_delivery_recorded","SMTP accepted confirmation message");
    v["email_sent"]=json!(true);
    Ok(Json(v))
}
pub(crate) async fn email_confirm(State(app):State<App>,h:HeaderMap,Json(b):Json<ConfirmEmail>)->Api<Json<Value>> {
    let token=bearer(&h)?;
    enabled(&app)?;
    let v=core::telegram::confirm_email(&app.db,&token,&b.email,&b.code).await?;
    tracing::info!(event="mini_email_verified","Email ownership confirmed");
    Ok(Json(v))
}
pub(crate) async fn logout(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
 let token=bearer(&h)?;
 core::telegram::logout(&app.db,token).await?;ok()
}
pub(crate) async fn settings(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"mini:settings",30).await?;let mut v=core::telegram::settings(&app.db,&session_hash(&h)?).await?;v["configured"]=json!(launch_url(&app).is_some());Ok(Json(v))
}
pub(crate) async fn consent(State(app):State<App>,h:HeaderMap,Json(b):Json<Consent>)->Api<Json<Value>> {
actor(&app,&h).await?;if b.action=="enable"{enabled(&app)?;}let _permit=password_permit(&app)?;let mut v=core::telegram::consent(&app.db,&session_hash(&h)?,app.mfa_key.as_ref(),&b.action,b.password,b.code.as_deref()).await?;v["configured"]=json!(launch_url(&app).is_some());Ok(Json(v))
}
