use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Merchant { company_id:Uuid,tariff_version:i64 }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Terminal { merchant_id:Uuid,tariff_version:i64,name:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Intent { terminal_id:Uuid,amount_minor:String,description:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Authorization { card_id:Uuid,amount_minor:String }


pub(crate) async fn quote(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::network::quote(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn merchants(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::network::merchants(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn register(State(app):State<App>,h:HeaderMap,Json(b):Json<Merchant>)->Api<Json<Value>> {
limit(&app,&h,"network",30).await?; Ok(Json(core::network::register_merchant(&app.db,&session_hash(&h)?,idem(&h)?,b.company_id,b.tariff_version).await?))
}
pub(crate) async fn terminal(State(app):State<App>,h:HeaderMap,Json(b):Json<Terminal>)->Api<Json<Value>> {
limit(&app,&h,"network",30).await?; Ok(Json(core::network::register_terminal(&app.db,&session_hash(&h)?,idem(&h)?,b.merchant_id,b.tariff_version,&b.name).await?))
}
pub(crate) async fn create(State(app):State<App>,h:HeaderMap,Json(b):Json<Intent>)->Api<Json<Value>> {
limit(&app,&h,"payment",60).await?; Ok(Json(core::network::create(&app.db,&session_hash(&h)?,idem(&h)?,b.terminal_id,amount(&b.amount_minor)?,&b.description).await?))
}
pub(crate) async fn list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::network::list(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn detail(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::network::detail(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn authorize(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Authorization>)->Api<Json<Value>> {
limit(&app,&h,"payment",60).await?; Ok(Json(core::network::step(&app.db,&session_hash(&h)?,id,"authorize",Some(b.card_id),Some(amount(&b.amount_minor)?)).await?))
}
pub(crate) async fn transition(State(app):State<App>,Path((id,action)):Path<(Uuid,String)>,h:HeaderMap)->Api<Json<Value>> {
if !matches!(action.as_str(),"capture"|"cancel"|"refund"){return Err(bad("invalid_action"));} limit(&app,&h,"payment",60).await?; Ok(Json(core::network::step(&app.db,&session_hash(&h)?,id,&action,None,None).await?))
}
