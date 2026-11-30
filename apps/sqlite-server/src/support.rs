use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference: Option<Uuid>, subject: Option<String>, body: Option<String> }


pub(crate) async fn snapshot(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::support::snapshot(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn detail(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::support::detail(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn change(State(app): State<App>, Path(op): Path<String>, h: HeaderMap, Json(b): Json<Command>) -> Api<Json<Value>> {
limit(&app,&h,"support",30).await?; Ok(Json(core::support::mutate(&app.db,&session_hash(&h)?,idem(&h)?,&op,b.reference,b.subject.as_deref(),b.body.as_deref()).await?))
}
