use super::*;
use axum::extract::Path;
fn result(v: Value)->Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None=>Ok(Json(v)),
        Some("extension_invalid")=>Err(bad("extension_invalid")),
        Some("extension_not_found")=>Err(ApiError(StatusCode::NOT_FOUND,"extension_not_found")),
        Some("forbidden")=>Err(ApiError(StatusCode::FORBIDDEN,"forbidden")),
        Some("extension_final")=>Err(conflict("extension_final")),
        Some("extension_limit")=>Err(conflict("extension_limit")),
        Some("protection_unavailable")=>Err(conflict("protection_unavailable")),
        Some("protection_capacity")=>Err(conflict("protection_capacity")),
        Some("claim_unavailable")=>Err(conflict("claim_unavailable")),
        Some("insufficient_funds")=>Err(conflict("insufficient_funds")),
        Some("tariff_changed")=>Err(conflict("tariff_changed")),
        Some("idempotency_conflict")=>Err(conflict("idempotency_conflict")),
        Some("license_unavailable")=>Err(conflict("license_unavailable")),
        Some("account_not_found")=>Err(conflict("account_not_found")),
        _=>Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("extensions-read:{u}"),60).await?;
    result(sqlx::query_scalar("SELECT extension_snapshot($1)").bind(u).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference:Option<Uuid>,amount_minor:Option<String>,version:Option<i64>,text:Option<String>,product:Option<String> }
pub(crate) async fn change(State(app):State<App>,Path(op):Path<String>,h:HeaderMap,Json(b):Json<Command>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("extensions-write:{u}"),30).await?;
    let key=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let n=b.amount_minor.as_deref().map(|x|parse_amount(x).ok_or_else(||bad("extension_invalid"))).transpose()?;
    if b.text.as_ref().is_some_and(|x|x.chars().count()>240||x.chars().any(char::is_control)) || b.product.as_ref().is_some_and(|x|x.len()>64) {return Err(bad("extension_invalid"));}
    let valid=match op.as_str(){
      "protect"=>b.reference.is_some()&&b.version.is_some()&&n.is_none()&&b.text.is_none()&&b.product.is_none(),
      "recall"=>b.reference.is_none()&&b.version.is_some()&&n.is_none()&&b.text.is_some()&&b.product.is_some(),
      "request"=>b.reference.is_some()&&b.version.is_none()&&n.is_some()&&b.text.is_some()&&b.product.is_none(),
      "distribute"|"pay"=>b.reference.is_some()&&b.version.is_none()&&n.is_some()&&b.text.is_none()&&b.product.is_none(),
      "claim"|"approve_recall"|"reject_recall"|"decline"|"cancel_request"=>b.reference.is_some()&&b.version.is_none()&&n.is_none()&&b.text.is_none()&&b.product.is_none(),
      _=>false};
    if !valid{return Err(bad("extension_invalid"));}
    result(sqlx::query_scalar("SELECT extension_action($1,$2,$3,$4,$5,$6,$7,$8)").bind(u).bind(key).bind(op).bind(b.reference).bind(n).bind(b.version).bind(b.text).bind(b.product).fetch_one(&app.db).await?)
}
