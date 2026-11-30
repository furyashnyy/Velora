use super::*;
use axum::extract::Path;



pub(crate) async fn list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::institutions::managed_banks(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn detail(State(app):State<App>,Path(b):Path<String>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::institutions::managed_bank(&app.db,&session_hash(&h)?,&b).await?))
}
pub(crate) async fn change(State(app):State<App>,Path((b,op)):Path<(String,String)>,h:HeaderMap,Json(p):Json<Value>)->Api<Json<Value>> {
limit(&app,&h,"bank-management",30).await?;let t=session_hash(&h)?;let k=idem(&h)?;let allowed:&[&str]=match op.as_str(){"invite"=>&["username","role","version"],"revoke"=>&["username","version"],"accept"|"decline"=>&["version"],"draft"=>&["id","version","name","kind","rate_bps","days","min_minor","max_minor"],"archive"=>&["id","version"],_=>return Err(bad("invalid_management"))};let fields=p.as_object().ok_or_else(||bad("invalid_management"))?;if fields.len()!=allowed.len()||fields.keys().any(|key|!allowed.contains(&key.as_str())){return Err(bad("invalid_management"));}let v=integer(&p,"version")?;let r=if op=="draft"||op=="archive"{let id=uuid_field(&p,"id")?;let draft=if op=="draft"{Some(core::institutions::Draft{kind:string(&p,"kind")?,name:string(&p,"name")?,rate_bps:integer(&p,"rate_bps")?,days:integer(&p,"days")?,min:amount(string(&p,"min_minor")?)?,max:amount(string(&p,"max_minor")?)?})}else{None};core::institutions::draft_action(&app.db,&t,k,&b,id,v,draft).await?}else{core::institutions::staff_action(&app.db,&t,k,&b,&op,p["username"].as_str(),p["role"].as_str(),v).await?};Ok(Json(r))
}
