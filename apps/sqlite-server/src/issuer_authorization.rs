use super::*;
use axum::extract::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    enabled: bool,
    hold_seconds: i64,
    version: i64,
}

impl From<Change> for core::issuer_authorization::Settings {
    fn from(change: Change) -> Self {
        Self { enabled: change.enabled, hold_seconds: change.hold_seconds, version: change.version }
    }
}

pub(crate) async fn managed_get(State(app):State<App>,Path(bank):Path<String>,h:HeaderMap)->Api<Json<Value>> {
    limit(&app,&h,"issuer-policy-read",60).await?;
    Ok(Json(core::issuer_authorization::managed(&app.db,&session_hash(&h)?,&bank,None).await?))
}
pub(crate) async fn managed_update(State(app):State<App>,Path(bank):Path<String>,h:HeaderMap,Json(change):Json<Change>)->Api<Json<Value>> {
    limit(&app,&h,"issuer-policy-write",30).await?;
    Ok(Json(core::issuer_authorization::managed(&app.db,&session_hash(&h)?,&bank,Some(change.into())).await?))
}

async fn platform_owner<'a>(app: &App, h: &'a HeaderMap) -> Api<(&'a str,i64)> {
    let token=admin::owner_token(h)?;
    let owner_id=admin::owner_id(app,token).await?;
    if !owner::recovery_owner(owner_id) { return Err(ApiError(StatusCode::FORBIDDEN,"forbidden")); }
    Ok((token,owner_id))
}
pub(crate) async fn platform_get(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let (token,id)=platform_owner(&app,&h).await?;
    throttle(&app,&format!("issuer-policy:owner-read:{id}"),60).await?;
    Ok(Json(core::issuer_authorization::platform(&app.db,token,id,None).await?))
}
pub(crate) async fn platform_update(State(app):State<App>,h:HeaderMap,Json(change):Json<Change>)->Api<Json<Value>> {
    let (token,id)=platform_owner(&app,&h).await?;
    throttle(&app,&format!("issuer-policy:owner-write:{id}"),30).await?;
    Ok(Json(core::issuer_authorization::platform(&app.db,token,id,Some(change.into())).await?))
}
