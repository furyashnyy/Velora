use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Formation { name:String, tariff_version:i64 }


pub(crate) async fn quote(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::business::company_quote(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn list(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::business::companies(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn establish(State(app): State<App>, h: HeaderMap, Json(body): Json<Formation>) -> Api<Json<Value>> {
limit(&app,&h,"formation",15).await?; Ok(Json(core::business::establish(&app.db,&session_hash(&h)?,idem(&h)?,&body.name,body.tariff_version).await?))
}
