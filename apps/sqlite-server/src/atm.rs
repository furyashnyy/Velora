use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Move { machine:String,direction:String,amount_minor:String }
pub(crate) async fn statement(State(app):State<App>,h:HeaderMap)->Api<Response>{reports::legacy_statement(app,h).await}


pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::atm::snapshot(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn movement(State(app):State<App>,h:HeaderMap,Json(b):Json<Move>)->Api<Json<Value>> {
limit(&app,&h,"atm",30).await?; Ok(Json(core::atm::movement(&app.db,&session_hash(&h)?,idem(&h)?,&b.machine,&b.direction,amount(&b.amount_minor)?).await?))
}
