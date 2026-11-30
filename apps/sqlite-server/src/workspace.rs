use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference:Option<Uuid>,label:Option<String>,recipient:Option<Uuid>,amount_minor:Option<String>,market:Option<String> }

pub(crate) async fn js()->impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/workspace.js")) }
pub(crate) async fn receipt(State(app):State<App>,Path((jid,aid)):Path<(Uuid,Uuid)>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"workspace-read",60).await?; Ok(Json(core::reads::receipt(&app.db,&session_hash(&h)?,jid,aid).await?))
}
pub(crate) async fn request_detail(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"workspace-read",60).await?; Ok(Json(core::requests::detail(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"workspace-read",60).await?;let t=session_hash(&h)?;let mut v=core::personal::templates(&app.db,&t).await?;merge(&mut v,core::fx::watchlist(&app.db,&t).await?)?;Ok(Json(v))
}
pub(crate) async fn change(State(app):State<App>,Path(op):Path<String>,h:HeaderMap,Json(b):Json<Command>)->Api<Json<Value>> {
limit(&app,&h,"workspace-write",30).await?;let t=session_hash(&h)?;    if b.label.as_ref().is_some_and(|s|s.chars().count()>48||s.chars().any(char::is_control)) || b.market.as_ref().is_some_and(|s|s.len()>32||!s.bytes().all(|c|c.is_ascii_uppercase()||c.is_ascii_digit()||c==b'-')) {return Err(bad("workspace_invalid"));}
let v=match op.as_str(){"template_set"=>json!({"id":core::personal::template_set(&app.db,&t,b.reference,required(b.label.as_deref())?,required(b.recipient)?,amount(required(b.amount_minor.as_deref())?)?).await?}),"template_delete"=>{core::personal::template_delete(&app.db,&t,required(b.reference)?).await?;json!({"ok":true})},"watch_add"|"watch_remove"=>core::fx::watch(&app.db,&t,required(b.market.as_deref())?,op=="watch_add").await?,_=>return Err(bad("workspace_invalid"))};Ok(Json(v))
}
