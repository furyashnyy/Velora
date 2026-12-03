use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command { reference:Option<Uuid>,amount_minor:Option<String>,version:Option<i64>,text:Option<String>,product:Option<String> }


pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"extensions-read",60).await?;let t=session_hash(&h)?;let mut v=core::economy::protection(&app.db,&t).await?;// Closed storefront: keep settlement of pre-existing cover, but no quotes for new cover.
if let Some(fields)=v.as_object_mut(){fields.insert("eligible".into(),json!([]));}
merge(&mut v,core::requests::list(&app.db,&t).await?)?;merge(&mut v,core::shares::distributions(&app.db,&t).await?)?;Ok(Json(v))
}
pub(crate) async fn change(State(app):State<App>,Path(op):Path<String>,h:HeaderMap,Json(b):Json<Command>)->Api<Json<Value>> {
limit(&app,&h,"extensions-write",30).await?;let t=session_hash(&h)?;if op=="protect"{return Err(ApiError(StatusCode::GONE,"demo_shop_retired"));}let k=idem(&h)?;let n=optional_amount(b.amount_minor.as_deref())?;    if b.text.as_ref().is_some_and(|x|x.chars().count()>240||x.chars().any(char::is_control)) || b.product.as_ref().is_some_and(|x|x.len()>64) {return Err(bad("extension_invalid"));}
    let valid=match op.as_str(){
      "recall"=>b.reference.is_none()&&b.version.is_some()&&n.is_none()&&b.text.is_some()&&b.product.is_some(),
      "request"=>b.reference.is_some()&&b.version.is_none()&&n.is_some()&&b.text.is_some()&&b.product.is_none(),
      "distribute"|"pay"=>b.reference.is_some()&&b.version.is_none()&&n.is_some()&&b.text.is_none()&&b.product.is_none(),
      "claim"|"approve_recall"|"reject_recall"|"decline"|"cancel_request"=>b.reference.is_some()&&b.version.is_none()&&n.is_none()&&b.text.is_none()&&b.product.is_none(),
      _=>false};
    if !valid{return Err(bad("extension_invalid"));}
let v=match op.as_str(){"recall"=>core::economy::propose_recall(&app.db,&t,k,required(b.product.as_deref())?,required(b.version)?,required(b.text.as_deref())?).await?,"approve_recall"|"reject_recall"=>core::economy::decide_recall(&app.db,&t,k,required(b.reference)?,op=="approve_recall").await?,"claim"=>core::economy::claim_protection(&app.db,&t,k,required(b.reference)?).await?,"distribute"=>core::shares::distribute(&app.db,&t,k,required(b.reference)?,required(n)?).await?,"request"|"pay"|"decline"|"cancel_request"=>core::requests::action(&app.db,&t,k,&op,required(b.reference)?,n,b.text.as_deref()).await?,_=>return Err(bad("extension_invalid"))};Ok(Json(v))
}
