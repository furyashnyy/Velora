use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Issue { label: String, scope: String, code:Option<String>, approval_id: Option<Uuid> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PasswordChange { current_password:String, new_password:String, code:Option<String> }


pub(crate) async fn sessions(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::security::sessions(&app.db,&session_hash(&h)?).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LoginHistory { before:Option<String> }

pub(crate) async fn login_history(State(app):State<App>,h:HeaderMap,axum::extract::Query(q):axum::extract::Query<LoginHistory>)->Api<Json<Value>> {
    let cursor=q.before.as_deref().map(|raw| -> Api<(i64,i64)> {
        let (time,seq)=raw.split_once(':').ok_or_else(||bad("invalid_cursor"))?;
        let read=|s:&str|s.parse::<i64>().ok().filter(|n|*n>0).ok_or_else(||bad("invalid_cursor"));
        Ok((read(time)?,read(seq)?))
    }).transpose()?;
    Ok(Json(core::security::login_history(&app.db,&session_hash(&h)?,cursor).await?))
}
pub(crate) async fn keys(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::auth::developer_snapshot(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn revoke(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
limit(&app,&h,"session_revoke",20).await?;let n=core::security::revoke(&app.db,&session_hash(&h)?,id).await?;Ok(Json(json!({"ok":true,"revoked":n})))
}
pub(crate) async fn revoke_others(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
limit(&app,&h,"session_revoke",20).await?;let n=core::security::revoke_others(&app.db,&session_hash(&h)?).await?;Ok(Json(json!({"ok":true,"revoked":n})))
}
pub(crate) async fn issue(State(app): State<App>, h: HeaderMap, Json(b): Json<Issue>) -> Api<Json<Value>> {
let owner_session=session_hash(&h)?;
    let issued=if let Some(approval)=b.approval_id {
        core::auth::developer_issue_approved(&app.db,&owner_session,app.mfa_key.as_ref(),&b.label,&b.scope,b.code.as_deref(),approval).await?
    } else {
        core::auth::developer_issue(&app.db,&owner_session,app.mfa_key.as_ref(),&b.label,&b.scope,b.code.as_deref()).await?
    };
    Ok(Json(issued))
}
pub(crate) async fn revoke_key(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
limit(&app,&h,"developer_revoke",20).await?;core::auth::developer_revoke(&app.db,&session_hash(&h)?,id).await?;ok()
}
pub(crate) async fn accounts(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::auth::developer_read(&app.db,bearer(&h)?,"accounts:read").await?))
}
pub(crate) async fn history(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::auth::developer_read(&app.db,bearer(&h)?,"history:read").await?))
}
pub(crate) async fn change_password(State(app):State<App>,h:HeaderMap,Json(b):Json<PasswordChange>)->Api<Json<Value>> {
let _permit=password_permit(&app)?;core::auth::change_password(&app.db,&session_hash(&h)?,app.mfa_key.as_ref(),b.current_password,b.new_password,b.code.as_deref()).await?;Ok(Json(json!({"ok":true,"reauthenticate":true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InitialPassword { proof:String, new_password:String, code:Option<String> }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifyInitialPassword { email_code:String }

pub(crate) async fn verify_initial_password(State(app):State<App>,h:HeaderMap,Json(b):Json<VerifyInitialPassword>)->Api<Json<Value>> {
    // A concurrent account-state change can enter the shared re-authentication path.
    let _permit=password_permit(&app)?;
    Ok(Json(core::auth::verify_initial_password(&app.db,&session_hash(&h)?,b.email_code).await?))
}

pub(crate) async fn set_initial_password(State(app):State<App>,h:HeaderMap,Json(b):Json<InitialPassword>)->Api<Json<Value>> {
    let _permit=password_permit(&app)?;
    core::auth::set_initial_password(&app.db,&session_hash(&h)?,app.mfa_key.as_ref(),&b.proof,b.new_password,b.code.as_deref()).await?;
    Ok(Json(json!({"ok":true,"reauthenticate":true})))
}
