use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Read { event_id: Value }


pub(crate) async fn inbox(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::inbox::snapshot(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn loyalty(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::economy::loyalty(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn claim(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
limit(&app,&h,"loyalty",30).await?; Ok(Json(core::economy::cashback(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn mark(State(app): State<App>, h: HeaderMap, Json(b): Json<Read>) -> Api<Json<Value>> {
limit(&app,&h,"notifications",60).await?;let e=if b.event_id.is_null(){None}else{Some(b.event_id.as_str().ok_or_else(||bad("invalid_action"))?)};core::inbox::mark(&app.db,&session_hash(&h)?,e).await?;ok()
}
