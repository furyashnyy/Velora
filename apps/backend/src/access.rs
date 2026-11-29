use super::*;
use axum::extract::Path;

pub(crate) fn session_hash(h: &HeaderMap) -> Api<Vec<u8>> {
    let t = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ")).filter(|v| v.len()==64 && v.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(unauthorized)?;
    Ok(hash_token(t))
}
fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("unauthorized") => Err(unauthorized()),
        Some("mfa_invalid") => Err(ApiError(StatusCode::FORBIDDEN,"mfa_invalid")),
        Some("scope_denied") => Err(ApiError(StatusCode::FORBIDDEN,"scope_denied")),
        Some("session_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"session_not_found")),
        Some("developer_key_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"developer_key_not_found")),
        Some("current_session") => Err(conflict("current_session")),
        Some("developer_key_limit") => Err(conflict("developer_key_limit")),
        Some("invalid_action") => Err(bad("invalid_action")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn sessions(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let hash=session_hash(&h)?;
    let data: Option<Value>=sqlx::query_scalar("SELECT security_sessions($1)").bind(hash).fetch_one(&app.db).await?;
    result(data.ok_or_else(unauthorized)?)
}
pub(crate) async fn revoke(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("session_revoke:{u}"),20).await?;
    result(sqlx::query_scalar("SELECT security_revoke($1,$2,false)").bind(session_hash(&h)?).bind(id).fetch_one(&app.db).await?)
}
pub(crate) async fn revoke_others(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("session_revoke:{u}"),20).await?;
    result(sqlx::query_scalar("SELECT security_revoke($1,NULL,true)").bind(session_hash(&h)?).fetch_one(&app.db).await?)
}
pub(crate) async fn keys(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    result(sqlx::query_scalar("SELECT developer_snapshot($1)").bind(u).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Issue { label: String, scope: String, code:Option<String> }
pub(crate) async fn issue(State(app): State<App>, h: HeaderMap, Json(b): Json<Issue>) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("developer_issue:{u}"),5).await?;
    if !(1..=48).contains(&b.label.trim().chars().count()) || b.label.chars().any(char::is_control) || !matches!(b.scope.as_str(),"accounts:read"|"history:read") {return Err(bad("invalid_action"));}
    let key=format!("vdev_{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple());
    let proof=mfa::proof(&app,u,b.code.as_deref()).await?;
    let data:Value=sqlx::query_scalar("SELECT mfa_developer_issue($1,$2,$3,$4,$5,$6,$7)").bind(session_hash(&h)?).bind(b.label.trim()).bind(b.scope).bind(hash_token(&key)).bind(proof.id).bind(proof.counter).bind(proof.recovery).fetch_one(&app.db).await?;
    let Json(mut data)=result(data)?; data["key"]=json!(key); Ok(Json(data))
}
pub(crate) async fn revoke_key(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("developer_revoke:{u}"),20).await?;
    result(sqlx::query_scalar("SELECT developer_revoke($1,$2)").bind(session_hash(&h)?).bind(id).fetch_one(&app.db).await?)
}
async fn read(app:App,h:HeaderMap,scope:&str)->Api<Json<Value>> {
    let t=h.get(header::AUTHORIZATION).and_then(|v|v.to_str().ok()).and_then(|v|v.strip_prefix("Bearer ")).filter(|v|v.strip_prefix("vdev_").is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))).ok_or_else(unauthorized)?;
    // Global bucket bounds random-token probes; never persist a raw token or a bucket for each invalid token.
    throttle(&app,"developer_read:global",300).await?;
    result(sqlx::query_scalar("SELECT developer_read($1,$2)").bind(hash_token(t)).bind(scope).fetch_one(&app.db).await?)
}
pub(crate) async fn accounts(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {read(app,h,"accounts:read").await}
pub(crate) async fn history(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {read(app,h,"history:read").await}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PasswordChange { current_password:String, new_password:String, code:Option<String> }
pub(crate) async fn change_password(State(app):State<App>,h:HeaderMap,Json(b):Json<PasswordChange>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("password_change:{u}"),5).await?;
    if b.current_password.len()>128 || !(12..=128).contains(&b.new_password.len()) || b.current_password==b.new_password {return Err(bad("invalid_password_change"));}
    let supplied=b.code;
    let old:String=sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1").bind(u).fetch_one(&app.db).await?;
    let observed=old.clone();
    let permit=app.password_slots.clone().try_acquire_owned().map_err(|_|ApiError(StatusCode::TOO_MANY_REQUESTS,"busy"))?;
    let replacement=tokio::task::spawn_blocking(move || {
        let _permit=permit;
        let valid=PasswordHash::new(&observed).ok().is_some_and(|p|Argon2::default().verify_password(b.current_password.as_bytes(),&p).is_ok());
        if !valid {return Err(ApiError(StatusCode::FORBIDDEN,"password_incorrect"));}
        Argon2::default().hash_password(b.new_password.as_bytes(),&SaltString::generate(&mut OsRng)).map(|h|h.to_string()).map_err(|_|ApiError(StatusCode::INTERNAL_SERVER_ERROR,"auth_error"))
    }).await.map_err(|_|ApiError(StatusCode::INTERNAL_SERVER_ERROR,"auth_error"))??;
    let proof=mfa::proof(&app,u,supplied.as_deref()).await?;let protected=proof.id.is_some();
    let changed:bool=sqlx::query_scalar("SELECT mfa_password_replace($1,$2,$3,$4,$5,$6,$7)").bind(u).bind(session_hash(&h)?).bind(old).bind(replacement).bind(proof.id).bind(proof.counter).bind(proof.recovery).fetch_one(&app.db).await?;
    if !changed {return Err(if protected {ApiError(StatusCode::FORBIDDEN,"mfa_invalid")} else {unauthorized()});}
    Ok(Json(json!({"ok":true,"reauthenticate":true})))
}
