use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Register { email: String, password: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Verify { email: String, code: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Login { email: String, password: String, code: Option<String> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Forgot { email: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reset { email: String, code: String, password: String }

pub(crate) fn smtp_ready() -> Api<()> {
    if !mail::configured(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"smtp_unavailable"));}
    Ok(())
}
pub(crate) async fn deliver(email:&str,purpose:&str,code:&str)->Api<()> {
    mail::send_code(email,purpose,code).await.map_err(|_|ApiError(StatusCode::SERVICE_UNAVAILABLE,"smtp_unavailable"))
}

pub(crate) async fn register(State(app): State<App>, Json(b): Json<Register>) -> Api<Json<Value>> {
    smtp_ready()?;
    let _p = password_permit(&app)?;
    let (mut v, code) = core::email_auth::register(&app.db, &b.email, b.password).await?;
    let email = v["email"].as_str().unwrap_or_default().to_string();
    deliver(&email,"verify",&code).await?;
    v["email_sent"]=json!(true);
    Ok(Json(v))
}

pub(crate) async fn verify(State(app): State<App>, Json(b): Json<Verify>) -> Api<Json<Value>> {
    Ok(Json(core::email_auth::verify(&app.db, &b.email, &b.code).await?))
}

pub(crate) async fn login(State(app): State<App>, Json(b): Json<Login>) -> Api<Json<Value>> {
    let _p = password_permit(&app)?;
    Ok(Json(core::email_auth::login(&app.db, app.mfa_key.as_ref(), &b.email, b.password, b.code.as_deref()).await?))
}

pub(crate) async fn forgot(State(app): State<App>, Json(b): Json<Forgot>) -> Api<Json<Value>> {
    smtp_ready()?;
    let code = match core::email_auth::forgot(&app.db, &b.email).await {Ok(code)=>code,Err(core::Error::RateLimited)=>None,Err(e)=>return Err(e.into())};
    // Never distinguish an existing email from an unknown one via delivery/cooldown errors.
    if let Some(code) = code {
        let email = core::email_auth::normalize_email(&b.email).unwrap_or_default();
        let _=deliver(&email,"reset",&code).await;
    }
    Ok(Json(json!({"ok":true})))
}

pub(crate) async fn reset(State(app): State<App>, Json(b): Json<Reset>) -> Api<Json<Value>> {
    let _p = password_permit(&app)?;
    core::email_auth::reset(&app.db, &b.email, &b.code, b.password).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StepUp { purpose:String }
pub(crate) async fn step_up(State(app):State<App>,h:HeaderMap,Json(b):Json<StepUp>)->Api<Json<Value>>{
    smtp_ready()?;
    let (email,code)=core::reauth::issue(&app.db,&session_hash(&h)?,&b.purpose).await?;
    deliver(&email,if b.purpose=="password_set"{"password_set"}else{"security"},&code).await?;
    Ok(Json(json!({"ok":true,"expires_in":600})))
}

// Deliberate opt-in: the issuing Telegram owner authorizes only their own linked
// web identity. This is separate from verifying an email or resetting a password.
pub(crate) fn recovery_enabled(app:&App)->bool {
    std::env::var("VELORA_OWNER_RECOVERY").is_ok_and(|s|s.trim()=="1") && mini::launch_url(app).is_some()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recovery { email: String, recovery_code: String, code: Option<String> }
pub(crate) async fn redeem_recovery(State(app):State<App>,Json(b):Json<Recovery>)->Api<Response>{
    if !recovery_enabled(&app){return Err(ApiError(StatusCode::NOT_FOUND,"not_found"));}
    let (token,ttl)=core::owner_recovery::redeem(&app.db,app.mfa_key.as_ref(),&b.email,&b.recovery_code,b.code.as_deref(),owner::recovery_owner).await?;
    let mut res=Json(json!({"ok":true,"expires_in":ttl})).into_response();
    browser::set_cookie(res.headers_mut(),browser::SESSION,&token,ttl);
    Ok(res)
}
