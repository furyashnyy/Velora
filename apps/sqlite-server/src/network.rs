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
pub(crate) struct Intent { terminal_id:Uuid,amount_minor:String,description:String,authorization_hold_seconds:Option<i64>,#[serde(default)] verification_only:bool,#[serde(default)] card_authorization:bool }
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
limit(&app,&h,"payment",60).await?; Ok(Json(core::network::create(&app.db,&session_hash(&h)?,idem(&h)?,b.terminal_id,amount(&b.amount_minor)?,&b.description,core::network::HoldOptions{seconds:b.authorization_hold_seconds,verification_only:b.verification_only,card_authorization:b.card_authorization}).await?))
}
pub(crate) async fn list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
let mut result=core::network::list(&app.db,&session_hash(&h)?).await?;
if let Some(items)=result["items"].as_array_mut() {
    for item in items {
        if let Some(id)=item["id"].as_str() {
            let path=format!("/pay/{id}");
            item["checkout_url"]=json!(service_hosts::pay_url(&app,&path).unwrap_or(path));
        }
    }
}
Ok(Json(result))
}
pub(crate) async fn detail(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
let mut result=core::network::detail(&app.db,&session_hash(&h)?,id).await?;
let available=result["status"]=="pending" && mini::fast_pay_url(&app).is_some();
result["fast_pay"]=json!(available);
if available{result["fast_pay_chat"]=json!(telegram::pay_chat_link(id));}
let path=format!("/pay/{id}");
result["checkout_url"]=json!(crate::service_hosts::pay_url(&app,&path).unwrap_or(path));
Ok(Json(result))
}
pub(crate) async fn authorize(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Authorization>)->Api<Json<Value>> {
limit(&app,&h,"payment",60).await?; Ok(Json(core::network::step(&app.db,&session_hash(&h)?,id,"authorize",Some(b.card_id),Some(amount(&b.amount_minor)?)).await?))
}
pub(crate) async fn transition(State(app):State<App>,Path((id,action)):Path<(Uuid,String)>,h:HeaderMap,body:axum::body::Bytes)->Api<Json<Value>> {
if !matches!(action.as_str(),"capture"|"cancel"|"refund"){return Err(bad("invalid_action"));} limit(&app,&h,"payment",60).await?; let final_amount=capture_amount(&h,&action,&body)?;Ok(Json(core::network::step(&app.db,&session_hash(&h)?,id,&action,None,final_amount).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture { amount_minor:Option<String> }

pub(crate) fn capture_amount(headers:&HeaderMap,action:&str,body:&[u8])->Api<Option<i64>> {
    // All historical bodyless requests remain valid, including clients which
    // unconditionally supply an application/json header.
    if action!="capture"||body.is_empty(){return Ok(None);}
    if !headers.get(header::CONTENT_TYPE).and_then(|v|v.to_str().ok()).and_then(|v|v.split(';').next()).is_some_and(|v|v.trim().eq_ignore_ascii_case("application/json")) {
        return Err(bad("invalid_capture_body"));
    }
    let b:Capture=serde_json::from_slice(body).map_err(|_|bad("invalid_capture_body"))?;
    b.amount_minor.as_deref().map(amount).transpose()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NumberAuthorization { card_number: String, cvv: String, amount_minor: String }

pub(crate) async fn authorize_number(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<NumberAuthorization>)->Api<Json<Value>> {
    let hash = session_hash(&h)?;
    limit(&app,&h,"payment_card_number",20).await?;
    let result = core::network::authorize_number(&app.db,&hash,id,&b.card_number,&b.cvv,amount(&b.amount_minor)?).await;
    match result {
        Err(core::Error::CardUnavailable) => Err(conflict("payment_unavailable")),
        other => Ok(Json(other?)),
    }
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

pub(crate) async fn merchant_page(State(app): State<App>) -> Html<String> {
    Html(service_hosts::rewrite_links(&app, include_str!("../../web/merchant.html").to_owned()))
}
pub(crate) async fn merchant_css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../../web/merchant.css"))
}
pub(crate) async fn merchant_js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], include_str!("../../web/merchant.js"))
}

/// Telegram Fast Pay has its own tariff; SQLite independently checks the Mini App session.
pub(crate) async fn authorize_fast_pay(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Authorization>)->Api<Json<Value>> {
    if mini::fast_pay_url(&app).is_none(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_disabled"));}
    let hash=session_hash(&h)?;
    limit(&app,&h,"payment",60).await?;
    Ok(Json(core::network::authorize_fast_pay(&app.db,&hash,id,b.card_id,amount(&b.amount_minor)?).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TariffEdit {
    qr_free_minor:String,qr_one_minor:String,qr_two_minor:String,
    card_bps:i64,expected_version:i64,confirm:bool,
}
fn tariff_minor(value:&str)->Api<i64> {
    if value.is_empty() || value.len()>13 || !value.bytes().all(|b|b.is_ascii_digit()) {
        return Err(bad("invalid_amount"));
    }
    value.parse().map_err(|_|bad("invalid_amount"))
}
pub(crate) async fn admin_tariffs(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let owner=admin::owner_id(&app,admin::owner_token(&h)?).await?;
    throttle(&app,&format!("admin_tariffs_read:{owner}"),60).await?;
    Ok(Json(core::payment_fees::tariffs(&app.db).await?))
}
pub(crate) async fn admin_tariff_edit(State(app):State<App>,Path(currency):Path<String>,h:HeaderMap,Json(b):Json<TariffEdit>)->Api<Json<Value>> {
    let owner=admin::owner_id(&app,admin::owner_token(&h)?).await?;
    throttle(&app,&format!("admin_tariffs_write:{owner}"),20).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    let edit=core::payment_fees::TariffEdit {
        free:tariff_minor(&b.qr_free_minor)?,one:tariff_minor(&b.qr_one_minor)?,two:tariff_minor(&b.qr_two_minor)?,
        card_bps:b.card_bps,expected_version:b.expected_version,
    };
    Ok(Json(core::payment_fees::set_tariff(&app.db,owner,&currency,edit).await?))
}
