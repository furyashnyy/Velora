use super::*;
use axum::extract::Path;

fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("invalid_support") => Err(bad("invalid_support")),
        Some("support_not_found") => Err(ApiError(StatusCode::NOT_FOUND, "support_not_found")),
        Some("forbidden") => Err(ApiError(StatusCode::FORBIDDEN, "forbidden")),
        Some("support_limit") => Err(conflict("support_limit")),
        Some("support_final") => Err(conflict("support_final")),
        Some("idempotency_conflict") => Err(conflict("idempotency_conflict")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, "database_error")),
    }
}

pub(crate) async fn snapshot(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u = actor(&app, &h).await?;
    result(sqlx::query_scalar("SELECT support_snapshot($1)").bind(u).fetch_one(&app.db).await?)
}

pub(crate) async fn detail(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
    let u = actor(&app, &h).await?;
    result(sqlx::query_scalar("SELECT support_detail($1,$2)").bind(u).bind(id).fetch_one(&app.db).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference: Option<Uuid>, subject: Option<String>, body: Option<String> }

pub(crate) async fn change(State(app): State<App>, Path(op): Path<String>, h: HeaderMap, Json(b): Json<Command>) -> Api<Json<Value>> {
    let u = actor(&app, &h).await?;
    throttle(&app, &format!("support:{u}"), 15).await?;
    let k = h.get("idempotency-key").and_then(|v| v.to_str().ok()).and_then(|v| Uuid::parse_str(v).ok()).ok_or_else(|| bad("idempotency_key_required"))?;
    result(sqlx::query_scalar("SELECT support_mutate($1,$2,$3,$4,$5,$6)")
        .bind(u).bind(k).bind(op).bind(b.reference).bind(b.subject).bind(b.body).fetch_one(&app.db).await?)
}
