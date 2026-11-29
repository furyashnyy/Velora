//! Non-monetary personal metadata. All commands recheck the session in SQL.
use super::*;
use axum::extract::Path;
fn result(v: Value)->Api<Json<Value>> {
    match v["error"].as_str() {
        None=>Ok(Json(v)), Some("unauthorized")=>Err(unauthorized()),
        Some("planning_invalid")=>Err(bad("planning_invalid")),
        Some("recipient_unavailable")=>Err(bad("recipient_unavailable")),
        Some("planning_not_found")=>Err(ApiError(StatusCode::NOT_FOUND,"planning_not_found")),
        Some("planning_limit")=>Err(conflict("planning_limit")),
        Some("budget_exists")=>Err(conflict("budget_exists")),
        _=>Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("planning-read:{u}"),60).await?;
    result(sqlx::query_scalar("SELECT personal_snapshot($1)").bind(access::session_hash(&h)?).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference:Option<Uuid>,journal_id:Option<Uuid>,label:Option<String>,currency:Option<String>,event_type:Option<String>,limit_minor:Option<String>,note:Option<String> }
pub(crate) async fn change(State(app):State<App>,Path(op):Path<String>,h:HeaderMap,Json(b):Json<Command>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("planning-write:{u}"),40).await?;
    if !matches!(op.as_str(),"budget_set"|"budget_delete"|"contact_set"|"contact_delete"|"note_set"|"note_delete") || b.label.as_ref().is_some_and(|s|s.chars().count()>48||s.chars().any(char::is_control)) || b.note.as_ref().is_some_and(|s|s.chars().count()>240||s.chars().any(char::is_control)) || b.currency.as_ref().is_some_and(|s|s.len()>7) || b.event_type.as_ref().is_some_and(|s|s.len()>32) {return Err(bad("planning_invalid"));}
    let n=b.limit_minor.as_deref().map(|s|parse_amount(s).ok_or_else(||bad("planning_invalid"))).transpose()?;
    result(sqlx::query_scalar("SELECT personal_change($1,$2,$3,$4,$5,$6,$7,$8,$9)").bind(access::session_hash(&h)?).bind(op).bind(b.reference).bind(b.journal_id).bind(b.label).bind(b.currency).bind(b.event_type).bind(n).bind(b.note).fetch_one(&app.db).await?)
}
#[derive(Deserialize,serde::Serialize)]
#[serde(deny_unknown_fields)]
struct PostingRef {journal_id:Uuid,account_id:Uuid}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoteQuery {refs:Vec<PostingRef>}
pub(crate) async fn notes(State(app):State<App>,h:HeaderMap,Json(b):Json<NoteQuery>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("planning-notes:{u}"),60).await?;
    if b.refs.len()>100{return Err(bad("planning_invalid"));}
    result(sqlx::query_scalar("SELECT personal_notes($1,$2)").bind(access::session_hash(&h)?).bind(json!(b.refs)).fetch_one(&app.db).await?)
}
pub(crate) async fn js()->impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/planning.js")) }
pub(crate) async fn recipient(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("recipient-preview:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT personal_recipient($1,$2)").bind(access::session_hash(&h)?).bind(id).fetch_one(&app.db).await?)
}
pub(crate) async fn categories(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("planning-categories:{u}"),60).await?;
    result(sqlx::query_scalar("SELECT personal_category_summary($1)").bind(access::session_hash(&h)?).fetch_one(&app.db).await?)
}
pub(crate) async fn export(State(app):State<App>,h:HeaderMap)->Api<Response> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("planning-export:{u}"),5).await?;
    let Json(v)=result(sqlx::query_scalar("SELECT personal_export($1)").bind(access::session_hash(&h)?).fetch_one(&app.db).await?)?;
    Ok(([(header::CONTENT_TYPE,"application/json; charset=utf-8"),(header::CONTENT_DISPOSITION,"attachment; filename=velora-personal-planning.json"),(header::CACHE_CONTROL,"no-store")],v.to_string()).into_response())
}
