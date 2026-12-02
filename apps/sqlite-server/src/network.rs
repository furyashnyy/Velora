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
let mut result=core::network::detail(&app.db,&session_hash(&h)?,id).await?;
let path=format!("/pay/{id}");
result["checkout_url"]=json!(crate::service_hosts::pay_url(&app,&path).unwrap_or(path));
Ok(Json(result))
}
pub(crate) async fn authorize(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Authorization>)->Api<Json<Value>> {
limit(&app,&h,"payment",60).await?; Ok(Json(core::network::step(&app.db,&session_hash(&h)?,id,"authorize",Some(b.card_id),Some(amount(&b.amount_minor)?)).await?))
}
pub(crate) async fn transition(State(app):State<App>,Path((id,action)):Path<(Uuid,String)>,h:HeaderMap)->Api<Json<Value>> {
if !matches!(action.as_str(),"capture"|"cancel"|"refund"){return Err(bad("invalid_action"));} limit(&app,&h,"payment",60).await?; Ok(Json(core::network::step(&app.db,&session_hash(&h)?,id,&action,None,None).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NumberAuthorization { card_number: String, amount_minor: String }

pub(crate) async fn authorize_number(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<NumberAuthorization>)->Api<Json<Value>> {
    let hash = session_hash(&h)?;
    limit(&app,&h,"payment_card_number",20).await?;
    Ok(Json(core::network::authorize_number(&app.db,&hash,id,&b.card_number,amount(&b.amount_minor)?).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MerchantPayments {
    terminal: Option<Uuid>,
    status: Option<String>,
    search: Option<String>,
    before: Option<String>,
    limit: Option<u32>,
    summary: Option<bool>,
}

pub(crate) async fn merchant_payments(
    State(app): State<App>,
    h: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<MerchantPayments>,
) -> Api<Json<Value>> {
    let status = q.status.as_deref();
    if status.is_some_and(|s| !matches!(s, "pending"|"authorized"|"captured"|"cancelled"|"expired"|"refunded")) {
        return Err(bad("invalid_action"));
    }
    let search = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if search.is_some_and(|s| s.chars().count()>120 || s.chars().any(char::is_control)) {
        return Err(bad("invalid_action"));
    }
    let before = q.before.as_deref().map(|cursor| -> Api<(i64,Uuid)> {
        let (at,id) = cursor.split_once(':').ok_or_else(||bad("invalid_action"))?;
        let timestamp = at.parse::<i64>().ok().filter(|n| *n>0).ok_or_else(||bad("invalid_action"))?;
        let payment = Uuid::parse_str(id).map_err(|_|bad("invalid_action"))?;
        Ok((timestamp,payment))
    }).transpose()?;
    Ok(Json(core::network::merchant_payments(
        &app.db,&session_hash(&h)?,q.terminal,status,search,before,q.limit.unwrap_or(20),
        q.summary.unwrap_or(false) && before.is_none(),
    ).await?))
}

pub(crate) async fn merchant_page() -> Html<&'static str> {
    Html(include_str!("../../web/merchant.html"))
}
pub(crate) async fn merchant_css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../../web/merchant.css"))
}
pub(crate) async fn merchant_js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], include_str!("../../web/merchant.js"))
}
