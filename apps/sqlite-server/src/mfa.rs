use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Begin{password:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirm{code:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change{password:String,code:String,action:String}

pub(crate) async fn js()->impl IntoResponse{([(header::CONTENT_TYPE,"application/javascript; charset=utf-8")],include_str!("../../web/mfa.js"))}
pub(crate) async fn status(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
let mut v=core::auth::status(&app.db,&session_hash(&h)?).await?;v["configured"]=json!(app.mfa_key.is_some());Ok(Json(v))
}
pub(crate) async fn begin(State(app):State<App>,h:HeaderMap,Json(b):Json<Begin>)->Api<Json<Value>> {
let _permit=password_permit(&app)?;
let mut data=core::auth::begin(&app.db,&session_hash(&h)?,app.mfa_key.as_ref(),b.password).await?;
if let Some(code)=data["uri"].as_str().and_then(|uri|qrcode::QrCode::new(uri.as_bytes()).ok()){
    // Return a plain module grid, not HTML or an externally fetched image.
    let width=code.width();
    let matrix:Vec<String>=code.into_colors().chunks(width).map(|line|
        line.iter().map(|module|if *module==qrcode::Color::Dark {'1'}else{'0'}).collect()
    ).collect();
    data["qr"]=json!(matrix);
}
Ok(Json(data))
}
pub(crate) async fn cancel(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
core::auth::cancel(&app.db,&session_hash(&h)?).await?;ok()
}
pub(crate) async fn confirm(State(app):State<App>,h:HeaderMap,Json(b):Json<Confirm>)->Api<Json<Value>> {
let c=core::auth::activate(&app.db,&session_hash(&h)?,app.mfa_key.as_ref(),&b.code).await?;Ok(Json(json!({"recovery_codes":c,"reauthenticate":true})))
}
pub(crate) async fn change(State(app):State<App>,h:HeaderMap,Json(b):Json<Change>)->Api<Json<Value>> {
let rotate=match b.action.as_str(){"disable"=>false,"rotate"=>true,_=>return Err(bad("invalid_action"))};let _permit=password_permit(&app)?;let c=core::auth::change(&app.db,&session_hash(&h)?,app.mfa_key.as_ref(),b.password,&b.code,rotate).await?;Ok(Json(json!({"recovery_codes":c,"reauthenticate":true})))
}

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
