use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change { expected_id:Option<Uuid> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Invoice { amount_minor:String,description:String,authorization_hold_seconds:Option<i64>,#[serde(default)] verification_only:bool,#[serde(default)] card_authorization:bool }


pub(crate) async fn status(State(app):State<App>,Path(t):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::devices::status(&app.db,&session_hash(&h)?,t).await?))
}
pub(crate) async fn issue(State(app):State<App>,Path(t):Path<Uuid>,h:HeaderMap,Json(b):Json<Change>)->Api<Json<Value>> {
Ok(Json(core::devices::manage(&app.db,&session_hash(&h)?,t,b.expected_id,true).await?))
}
pub(crate) async fn revoke(State(app):State<App>,Path(t):Path<Uuid>,h:HeaderMap,Json(b):Json<Change>)->Api<Json<Value>> {
Ok(Json(core::devices::manage(&app.db,&session_hash(&h)?,t,b.expected_id,false).await?))
}
pub(crate) async fn info(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::devices::command(&app.db,bearer(&h)?,"info",None,None,None,None,Default::default()).await?))
}
pub(crate) async fn list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::devices::command(&app.db,bearer(&h)?,"list",None,None,None,None,Default::default()).await?))
}
pub(crate) async fn detail(State(app):State<App>,Path(p):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::devices::command(&app.db,bearer(&h)?,"detail",None,Some(p),None,None,Default::default()).await?))
}
pub(crate) async fn create(State(app):State<App>,h:HeaderMap,Json(b):Json<Invoice>)->Api<Json<Value>> {
let mut result=core::devices::command(&app.db,bearer(&h)?,"create",Some(idem(&h)?),None,Some(amount(&b.amount_minor)?),Some(&b.description),core::network::HoldOptions{seconds:b.authorization_hold_seconds,verification_only:b.verification_only,card_authorization:b.card_authorization}).await?;
let id=result["id"].as_str().ok_or_else(||bad("invalid_projection"))?.to_owned();let path=format!("/pay/{id}");result["checkout_url"]=json!(service_hosts::pay_url(&app,&path));result["checkout_path"]=json!(path);Ok(Json(result))
}
pub(crate) async fn step(State(app):State<App>,Path((p,act)):Path<(Uuid,String)>,h:HeaderMap,body:axum::body::Bytes)->Api<Json<Value>> {
if !matches!(act.as_str(),"capture"|"cancel"){return Err(bad("invalid_action"));}let final_amount=network::capture_amount(&h,&act,&body)?;Ok(Json(core::devices::command(&app.db,bearer(&h)?,&act,None,Some(p),final_amount,None,Default::default()).await?))
}
