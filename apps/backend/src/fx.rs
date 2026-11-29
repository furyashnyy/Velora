use super::*;
use axum::extract::Path;

fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("invalid_currency") => Err(bad("invalid_currency")),
        Some("invalid_order") => Err(bad("invalid_order")),
        Some("order_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"order_not_found")),
        Some("wallet_required") => Err(conflict("wallet_required")),
        Some("market_unavailable") => Err(conflict("market_unavailable")),
        Some("order_limit") => Err(conflict("order_limit")),
        Some("order_final") => Err(conflict("order_final")),
        Some("idempotency_conflict") => Err(conflict("idempotency_conflict")),
        Some("license_unavailable") => Err(conflict("license_unavailable")),
        Some("insufficient_funds") => Err(conflict("insufficient_funds")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wallet { currency: String }
pub(crate) async fn open(State(app):State<App>,h:HeaderMap,Json(b):Json<Wallet>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("fx-wallet:{u}"),20).await?;
    result(sqlx::query_scalar("SELECT open_fx_wallet($1,$2)").bind(u).bind(b.currency).fetch_one(&app.db).await?)
}
pub(crate) async fn markets(State(app):State<App>)->Api<Json<Value>> {
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',id,'base',base,'quote',quote,'active',active,'lot_minor','100','fee_minor','0') ORDER BY id),'[]'::jsonb) FROM fx_markets").fetch_one(&app.db).await?;
    let reference: String=sqlx::query_scalar("SELECT reference_note FROM currency_reference WHERE currency='SIM:VLR'").fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items,"reference":reference})))
}
pub(crate) async fn book(State(app):State<App>,Path(m):Path<String>)->Api<Json<Value>> {
    let v:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('market',m.id,'as_of',clock_timestamp(),'bids',(SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.price::bigint DESC),'[]'::jsonb) FROM (SELECT price::text,sum(remaining)::text AS lots FROM fx_orders WHERE market=m.id AND side='buy' AND status='open' GROUP BY price ORDER BY fx_orders.price DESC LIMIT 20) x),'asks',(SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.price::bigint),'[]'::jsonb) FROM (SELECT price::text,sum(remaining)::text AS lots FROM fx_orders WHERE market=m.id AND side='sell' AND status='open' GROUP BY price ORDER BY fx_orders.price LIMIT 20) x),'trades',(SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.seq::bigint DESC),'[]'::jsonb) FROM (SELECT seq::text,price::text,lots::text,created_at FROM fx_trades WHERE market=m.id ORDER BY fx_trades.seq DESC LIMIT 30) x)) FROM fx_markets m WHERE m.id=$1").bind(m).fetch_optional(&app.db).await?;
    Ok(Json(v.ok_or(ApiError(StatusCode::NOT_FOUND,"market_unavailable"))?))
}
pub(crate) async fn orders(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.seq::bigint DESC),'[]'::jsonb) FROM (SELECT id,seq::text,market,side,tif,price::text,lots::text,remaining::text,status,created_at FROM fx_orders WHERE actor=$1 ORDER BY (status='open') DESC,fx_orders.seq DESC LIMIT 100) x").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Order { market:String,side:String,tif:String,price_minor:String,lots:String }
pub(crate) async fn place(State(app):State<App>,h:HeaderMap,Json(b):Json<Order>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("fx-order:{u}"),30).await?;
    let key=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let p=parse_amount(&b.price_minor).ok_or_else(||bad("invalid_order"))?;
    let q=parse_amount(&b.lots).ok_or_else(||bad("invalid_order"))?;
    velora_money::fx_reserve(&b.side,p,q).ok_or_else(||bad("invalid_order"))?;
    result(sqlx::query_scalar("SELECT place_fx_order($1,$2,$3,$4,$5,$6,$7)").bind(u).bind(key).bind(b.market).bind(b.side).bind(b.tif).bind(p).bind(q).fetch_one(&app.db).await?)
}
pub(crate) async fn cancel(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("fx-cancel:{u}"),60).await?;
    result(sqlx::query_scalar("SELECT cancel_fx_order($1,$2)").bind(u).bind(id).fetch_one(&app.db).await?)
}
pub(crate) async fn benchmarks(State(app):State<App>)->Api<Json<Value>> {
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',id,'label',label,'currency',currency,'amount_minor',amount_minor::text) ORDER BY amount_minor),'[]'::jsonb) FROM price_benchmarks").fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v,"illustrative":true})))
}
/// Hour buckets from actual executions only. Missing hours are omitted.
pub(crate) async fn candles(State(app):State<App>,Path(m):Path<String>)->Api<Json<Value>> {
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM fx_markets WHERE id=$1)").bind(&m).fetch_one(&app.db).await?;
    if !exists {return Err(ApiError(StatusCode::NOT_FOUND,"market_unavailable"));}
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.bucket),'[]'::jsonb) FROM (SELECT date_trunc('hour',created_at,'UTC') AS bucket,(array_agg(price ORDER BY seq))[1]::text AS open,max(price)::text AS high,min(price)::text AS low,(array_agg(price ORDER BY seq DESC))[1]::text AS close,sum(lots)::text AS volume_lots FROM fx_trades WHERE market=$1 AND created_at>=now()-interval '7 days' GROUP BY 1 ORDER BY 1) x").bind(m).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v,"interval":"1h"})))
}
