use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference:Option<Uuid>,journal_id:Option<Uuid>,label:Option<String>,currency:Option<String>,event_type:Option<String>,limit_minor:Option<String>,note:Option<String> }
#[derive(Deserialize,serde::Serialize)]
#[serde(deny_unknown_fields)]
struct PostingRef {journal_id:Uuid,account_id:Uuid}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoteQuery {refs:Vec<PostingRef>}

pub(crate) async fn js()->impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/planning.js")) }
pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"planning-read",60).await?; Ok(Json(core::personal::snapshot(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn recipient(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"recipient-preview",30).await?; Ok(Json(core::reads::recipient(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn categories(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"planning-categories",60).await?; Ok(Json(core::personal::categories(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn change(State(app):State<App>,Path(op):Path<String>,h:HeaderMap,Json(b):Json<Command>)->Api<Json<Value>> {
limit(&app,&h,"planning-write",40).await?;let t=session_hash(&h)?;    if !matches!(op.as_str(),"budget_set"|"budget_delete"|"contact_set"|"contact_delete"|"note_set"|"note_delete") || b.label.as_ref().is_some_and(|s|s.chars().count()>48||s.chars().any(char::is_control)) || b.note.as_ref().is_some_and(|s|s.chars().count()>240||s.chars().any(char::is_control)) || b.currency.as_ref().is_some_and(|s|s.len()>7) || b.event_type.as_ref().is_some_and(|s|s.len()>32) {return Err(bad("planning_invalid"));}
let v=match op.as_str(){"budget_set"=>json!({"id":core::personal::budget_set(&app.db,&t,b.reference,required(b.label.as_deref())?,required(b.currency.as_deref())?,required(b.event_type.as_deref())?,amount(required(b.limit_minor.as_deref())?)?).await?}),"budget_delete"=>{core::personal::budget_delete(&app.db,&t,required(b.reference)?).await?;json!({"ok":true})},"contact_set"=>{core::personal::contact_set(&app.db,&t,required(b.reference)?,required(b.label.as_deref())?).await?;json!({"ok":true})},"contact_delete"=>{core::personal::contact_delete(&app.db,&t,required(b.reference)?).await?;json!({"ok":true})},"note_set"=>{core::personal::note_set(&app.db,&t,required(b.journal_id)?,required(b.reference)?,required(b.label.as_deref())?,required(b.note.as_deref())?).await?;json!({"ok":true})},"note_delete"=>{core::personal::note_delete(&app.db,&t,required(b.journal_id)?,required(b.reference)?).await?;json!({"ok":true})},_=>return Err(bad("planning_invalid"))};Ok(Json(v))
}
pub(crate) async fn notes(State(app):State<App>,h:HeaderMap,Json(b):Json<NoteQuery>)->Api<Json<Value>> {
limit(&app,&h,"planning-notes",60).await?;if b.refs.len()>100{return Err(bad("planning_invalid"));}let refs=b.refs.iter().map(|x|(x.journal_id,x.account_id)).collect::<Vec<_>>();Ok(Json(core::personal::notes(&app.db,&session_hash(&h)?,&refs).await?))
}
pub(crate) async fn export(State(app):State<App>,h:HeaderMap)->Api<Response> {
limit(&app,&h,"planning-export",5).await?;let v=core::personal::export(&app.db,&session_hash(&h)?).await?;Ok(([(header::CONTENT_TYPE,"application/json; charset=utf-8"),(header::CONTENT_DISPOSITION,"attachment; filename=velora-personal-planning.json")],v.to_string()).into_response())
}
