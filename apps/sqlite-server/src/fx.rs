use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wallet { currency: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Order { market:String,side:String,tif:String,price_minor:String,lots:String }


pub(crate) async fn open(State(app):State<App>,h:HeaderMap,Json(b):Json<Wallet>)->Api<Json<Value>> {
limit(&app,&h,"fx-wallet",20).await?; Ok(Json(core::fx::open_wallet(&app.db,&session_hash(&h)?,&b.currency).await?))
}
pub(crate) async fn markets(State(app):State<App>)->Api<Json<Value>> {
Ok(Json(core::fx::markets(&app.db).await?))
}
pub(crate) async fn book(State(app):State<App>,Path(m):Path<String>)->Api<Json<Value>> {
Ok(Json(core::fx::book(&app.db,&m).await?))
}
pub(crate) async fn orders(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::fx::orders(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn place(State(app):State<App>,h:HeaderMap,Json(b):Json<Order>)->Api<Json<Value>> {
limit(&app,&h,"fx-order",60).await?; Ok(Json(core::fx::place(&app.db,&session_hash(&h)?,idem(&h)?,&b.market,&b.side,&b.tif,amount(&b.price_minor)?,amount(&b.lots)?).await?))
}
pub(crate) async fn cancel(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"fx-order",60).await?; Ok(Json(core::fx::cancel(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn benchmarks(State(app):State<App>)->Api<Json<Value>> {
Ok(Json(core::fx::benchmarks(&app.db).await?))
}
pub(crate) async fn candles(State(app):State<App>,Path(m):Path<String>)->Api<Json<Value>> {
Ok(Json(core::fx::candles(&app.db,&m).await?))
}
