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

fn dev_code(v: &mut Value, code: &str, sent: bool) {
    v["email_sent"] = json!(sent);
    if !sent { v["dev_code"] = json!(code); }
}

pub(crate) async fn register(State(app): State<App>, Json(b): Json<Register>) -> Api<Json<Value>> {
    let _p = password_permit(&app)?;
    let (mut v, code) = core::email_auth::register(&app.db, &b.email, b.password).await?;
    let email = v["email"].as_str().unwrap_or_default().to_string();
    let sent = mail::send_code(&email, "verify", &code).await.is_ok();
    dev_code(&mut v, &code, sent);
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
    let code = core::email_auth::forgot(&app.db, &b.email).await?;
    let mut v = json!({"ok": true});
    if let Some(code) = code {
        let email = core::email_auth::normalize_email(&b.email).unwrap_or_default();
        let sent = mail::send_code(&email, "reset", &code).await.is_ok();
        dev_code(&mut v, &code, sent);
    } else {
        v["email_sent"] = json!(true);
    }
    Ok(Json(v))
}

pub(crate) async fn reset(State(app): State<App>, Json(b): Json<Reset>) -> Api<Json<Value>> {
    let _p = password_permit(&app)?;
    core::email_auth::reset(&app.db, &b.email, &b.code, b.password).await?;
    Ok(Json(json!({"ok": true})))
}
