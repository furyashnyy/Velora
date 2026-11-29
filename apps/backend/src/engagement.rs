use super::*;
use axum::extract::Path;

pub(crate) fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("notification_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"notification_not_found")),
        Some("purchase_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"purchase_not_found")),
        Some("cashback_unavailable") => Err(conflict("cashback_unavailable")),
        Some("cashback_limit") => Err(conflict("cashback_limit")),
        Some("telegram_conflict") => Err(conflict("telegram_conflict")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn inbox(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    result(sqlx::query_scalar("SELECT inbox_snapshot($1)").bind(u).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Read { event_id: Value }
pub(crate) async fn mark(State(app): State<App>, h: HeaderMap, Json(b): Json<Read>) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("inbox:{u}"),60).await?;
    let event_id=match b.event_id {Value::Null=>None,Value::String(s) if !s.is_empty()&&s.len()<=100=>Some(s),_=>return Err(bad("invalid_notification"))};
    result(sqlx::query_scalar("SELECT inbox_mark($1,$2)").bind(u).bind(event_id).fetch_one(&app.db).await?)
}
pub(crate) async fn loyalty(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    result(sqlx::query_scalar("SELECT loyalty_snapshot($1)").bind(u).fetch_one(&app.db).await?)
}
pub(crate) async fn claim(State(app): State<App>, Path(id): Path<Uuid>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("cashback:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT loyalty_claim($1,$2)").bind(u).bind(id).fetch_one(&app.db).await?)
}
