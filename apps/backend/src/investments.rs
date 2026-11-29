use super::*;
use axum::extract::Path;

fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("invalid_share") => Err(bad("invalid_share")),
        Some("forbidden") => Err(ApiError(StatusCode::FORBIDDEN, "forbidden")),
        Some("share_not_found") => Err(ApiError(StatusCode::NOT_FOUND, "share_not_found")),
        Some("share_final") => Err(conflict("share_final")),
        Some("share_limit") => Err(conflict("share_limit")),
        Some("insufficient_shares") => Err(conflict("insufficient_shares")),
        Some("self_trade") => Err(conflict("self_trade")),
        Some("insufficient_funds") => Err(conflict("insufficient_funds")),
        Some("tariff_changed") => Err(conflict("tariff_changed")),
        Some("idempotency_conflict") => Err(conflict("idempotency_conflict")),
        Some("license_unavailable") => Err(conflict("license_unavailable")),
        Some("account_not_found") => Err(conflict("account_not_found")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, "database_error")),
    }
}

pub(crate) async fn snapshot(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u = actor(&app, &h).await?;
    result(sqlx::query_scalar("SELECT share_snapshot($1)").bind(u).fetch_one(&app.db).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command {
    reference: Uuid,
    quantity: Option<i64>,
    price_minor: Option<String>,
    tariff_version: Option<i64>,
}

pub(crate) async fn change(State(app): State<App>, Path(op): Path<String>, h: HeaderMap, Json(b): Json<Command>) -> Api<Json<Value>> {
    let u = actor(&app, &h).await?;
    throttle(&app, &format!("investments:{u}"), 30).await?;
    let k = h.get("idempotency-key").and_then(|v| v.to_str().ok()).and_then(|v| Uuid::parse_str(v).ok()).ok_or_else(|| bad("idempotency_key_required"))?;
    let price = b.price_minor.as_deref().map(|p| parse_amount(p).ok_or_else(|| bad("invalid_share"))).transpose()?;
    result(sqlx::query_scalar("SELECT share_mutate($1,$2,$3,$4,$5,$6,$7)")
        .bind(u).bind(k).bind(op).bind(b.reference).bind(b.quantity).bind(price).bind(b.tariff_version).fetch_one(&app.db).await?)
}
