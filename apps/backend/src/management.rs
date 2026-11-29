use super::*;
use axum::extract::Path;
fn result(v: Value)->Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None=>Ok(Json(v)),
        Some("forbidden")=>Err(ApiError(StatusCode::FORBIDDEN,"forbidden")),
        Some("management_version")=>Err(conflict("management_version")),
        Some("idempotency_conflict")=>Err(conflict("idempotency_conflict")),
        Some("management_limit")=>Err(conflict("management_limit")),
        Some("invalid_management")=>Err(bad("invalid_management")),
        _=>Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    result(sqlx::query_scalar("SELECT managed_banks($1)").bind(u).fetch_one(&app.db).await?)
}
pub(crate) async fn detail(State(app):State<App>,Path(b):Path<String>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    result(sqlx::query_scalar("SELECT managed_bank_detail($1,$2)").bind(u).bind(b).fetch_one(&app.db).await?)
}
pub(crate) async fn change(State(app):State<App>,Path((b,op)):Path<(String,String)>,h:HeaderMap,Json(p):Json<Value>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("bank-management:{u}"),30).await?;
    let k=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let allowed:&[&str]=match op.as_str(){"invite"=>&["username","role","version"],"revoke"=>&["username","version"],"accept"|"decline"=>&["version"],"draft"=>&["id","version","name","kind","rate_bps","days","min_minor","max_minor"],"archive"=>&["id","version"],_=>return Err(bad("invalid_management"))};
    let fields=p.as_object().ok_or_else(||bad("invalid_management"))?;
    if fields.len()!=allowed.len()||fields.keys().any(|key|!allowed.contains(&key.as_str())){return Err(bad("invalid_management"));}
    result(sqlx::query_scalar("SELECT bank_management_mutate($1,$2,$3,$4,$5)").bind(u).bind(k).bind(b).bind(op).bind(p).fetch_one(&app.db).await?)
}
