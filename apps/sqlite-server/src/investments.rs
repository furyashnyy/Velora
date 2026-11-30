use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command {
    reference: Uuid,
    quantity: Option<i64>,
    price_minor: Option<String>,
    tariff_version: Option<i64>,
}


pub(crate) async fn snapshot(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
Ok(Json(core::shares::snapshot(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn change(State(app): State<App>, Path(op): Path<String>, h: HeaderMap, Json(b): Json<Command>) -> Api<Json<Value>> {
limit(&app,&h,"investments",30).await?; Ok(Json(core::shares::action(&app.db,&session_hash(&h)?,idem(&h)?,&op,b.reference,b.quantity,optional_amount(b.price_minor.as_deref())?,b.tariff_version).await?))
}
