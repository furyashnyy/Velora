//! Non-monetary drafts, watchlist, and private document/reference lookups.
use super::*;
use axum::extract::Path;
fn result(v: Value)->Api<Json<Value>> {
    match v["error"].as_str() {
        None=>Ok(Json(v)), Some("unauthorized")=>Err(unauthorized()),
        Some("workspace_invalid")=>Err(bad("workspace_invalid")), Some("recipient_unavailable")=>Err(bad("recipient_unavailable")),
        Some("workspace_not_found")=>Err(ApiError(StatusCode::NOT_FOUND,"workspace_not_found")),
        Some("template_exists")=>Err(conflict("template_exists")), Some("workspace_limit")=>Err(conflict("workspace_limit")),
        _=>Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
async fn authorize(app:&App,h:&HeaderMap,write:bool)->Api<Vec<u8>> {
    let u=actor(app,h).await?; throttle(app,&format!("workspace:{}:{u}",if write{"write"}else{"read"}),if write{30}else{60}).await?;
    access::session_hash(h)
}
pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    result(sqlx::query_scalar("SELECT payment_workspace($1)").bind(authorize(&app,&h,false).await?).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference:Option<Uuid>,label:Option<String>,recipient:Option<Uuid>,amount_minor:Option<String>,market:Option<String> }
pub(crate) async fn change(State(app):State<App>,Path(op):Path<String>,h:HeaderMap,Json(b):Json<Command>)->Api<Json<Value>> {
    let hash=authorize(&app,&h,true).await?;
    if b.label.as_ref().is_some_and(|s|s.chars().count()>48||s.chars().any(char::is_control)) || b.market.as_ref().is_some_and(|s|s.len()>32||!s.bytes().all(|c|c.is_ascii_uppercase()||c.is_ascii_digit()||c==b'-')) {return Err(bad("workspace_invalid"));}
    let n=b.amount_minor.as_deref().map(|s|parse_amount(s).ok_or_else(||bad("workspace_invalid"))).transpose()?;
    result(sqlx::query_scalar("SELECT payment_workspace_change($1,$2,$3,$4,$5,$6,$7)").bind(hash).bind(op).bind(b.reference).bind(b.label).bind(b.recipient).bind(n).bind(b.market).fetch_one(&app.db).await?)
}
pub(crate) async fn receipt(State(app):State<App>,Path((jid,aid)):Path<(Uuid,Uuid)>,h:HeaderMap)->Api<Json<Value>> {
    result(sqlx::query_scalar("SELECT personal_receipt($1,$2,$3)").bind(authorize(&app,&h,false).await?).bind(jid).bind(aid).fetch_one(&app.db).await?)
}
pub(crate) async fn request_detail(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    result(sqlx::query_scalar("SELECT personal_request_detail($1,$2)").bind(authorize(&app,&h,false).await?).bind(id).fetch_one(&app.db).await?)
}
pub(crate) async fn js()->impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/workspace.js")) }
