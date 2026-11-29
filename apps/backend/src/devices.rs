use super::*;
use axum::extract::Path;

fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("unauthorized") => Err(unauthorized()),
        Some("terminal_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"terminal_not_found")),
        Some("payment_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"payment_not_found")),
        Some("credential_changed") => Err(conflict("credential_changed")),
        Some("payment_unavailable") => Err(conflict("payment_unavailable")),
        Some("license_unavailable") => Err(conflict("license_unavailable")),
        Some("insufficient_funds") => Err(conflict("insufficient_funds")),
        Some("idempotency_conflict") => Err(conflict("idempotency_conflict")),
        Some("invalid_payment") => Err(bad("invalid_payment")),
        Some("invalid_action") => Err(bad("invalid_action")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
async fn manage(app:&App,u:Uuid,t:Uuid,act:&str,h:Option<Vec<u8>>,expected:Option<Uuid>)->Api<Json<Value>> {
    result(sqlx::query_scalar("SELECT terminal_device_manage($1,$2,$3,$4,$5)").bind(u).bind(t).bind(act).bind(h).bind(expected).fetch_one(&app.db).await?)
}
pub(crate) async fn status(State(app):State<App>,Path(t):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; manage(&app,u,t,"status",None,None).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change { expected_id:Option<Uuid> }
pub(crate) async fn issue(State(app):State<App>,Path(t):Path<Uuid>,h:HeaderMap,Json(b):Json<Change>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("device_manage:{u}"),10).await?;
    let key=format!("vpos_{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple());
    let mut v=manage(&app,u,t,"issue",Some(hash_token(&key)),b.expected_id).await?.0;
    v["device_key"]=json!(key); Ok(Json(v))
}
pub(crate) async fn revoke(State(app):State<App>,Path(t):Path<Uuid>,h:HeaderMap,Json(b):Json<Change>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("device_manage:{u}"),10).await?;
    manage(&app,u,t,"revoke",None,b.expected_id).await
}
fn device_hash(h:&HeaderMap)->Api<Vec<u8>> {
    let key=h.get(header::AUTHORIZATION).and_then(|v|v.to_str().ok()).and_then(|s|s.strip_prefix("Bearer ")).filter(|s|s.strip_prefix("vpos_").is_some_and(|tail|tail.len()==64&&tail.bytes().all(|b|b.is_ascii_hexdigit()))).ok_or_else(unauthorized)?;
    Ok(hash_token(key))
}
async fn command(app:&App,h:&HeaderMap,act:&str,k:Option<Uuid>,p:Option<Uuid>,n:Option<i64>,d:Option<&str>)->Api<Json<Value>> {
    let hash=device_hash(h)?;
    // Aggregate invalid-key traffic without storing unbounded attacker-chosen hashes.
    throttle(app,"device_global",600).await?;
    result(sqlx::query_scalar("SELECT terminal_device_command($1,$2,$3,$4,$5,$6)").bind(hash).bind(act).bind(k).bind(p).bind(n).bind(d).fetch_one(&app.db).await?)
}
pub(crate) async fn info(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {command(&app,&h,"info",None,None,None,None).await}
pub(crate) async fn list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {command(&app,&h,"list",None,None,None,None).await}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Invoice { amount_minor:String,description:String }
pub(crate) async fn create(State(app):State<App>,h:HeaderMap,Json(b):Json<Invoice>)->Api<Json<Value>> {
    let k=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|s|Uuid::parse_str(s).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let n=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    command(&app,&h,"create",Some(k),None,Some(n),Some(b.description.trim())).await
}
pub(crate) async fn detail(State(app):State<App>,Path(p):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {command(&app,&h,"detail",None,Some(p),None,None).await}
pub(crate) async fn step(State(app):State<App>,Path((p,act)):Path<(Uuid,String)>,h:HeaderMap)->Api<Json<Value>> {
    if !matches!(act.as_str(),"capture"|"cancel") {return Err(bad("invalid_action"));}
    command(&app,&h,&act,None,Some(p),None,None).await
}
