use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RetailOpen { term_id:String,version:i64,amount_minor:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Amount { amount_minor:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Job { company:Uuid,title:String,description:String,amount_minor:String }


pub(crate) async fn terms(State(app):State<App>)->Api<Json<Value>> {
Ok(Json(core::economy::terms(&app.db).await?))
}
pub(crate) async fn contracts(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::economy::contracts(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn open(State(app):State<App>,h:HeaderMap,Json(b):Json<RetailOpen>)->Api<Json<Value>> {
limit(&app,&h,"retail",20).await?; Ok(Json(core::economy::open_retail(&app.db,&session_hash(&h)?,idem(&h)?,&b.term_id,b.version,amount(&b.amount_minor)?).await?))
}
pub(crate) async fn close(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"retail",20).await?; Ok(Json(core::economy::close_saving(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn repay(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Amount>)->Api<Json<Value>> {
limit(&app,&h,"retail",20).await?; Ok(Json(core::economy::repay(&app.db,&session_hash(&h)?,idem(&h)?,id,amount(&b.amount_minor)?).await?))
}
pub(crate) async fn repayments(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::economy::repayments(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn purchases(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::economy::purchases(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn jobs(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::economy::jobs(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn create_job(State(app):State<App>,h:HeaderMap,Json(b):Json<Job>)->Api<Json<Value>> {
limit(&app,&h,"jobs",30).await?; Ok(Json(core::economy::create_job(&app.db,&session_hash(&h)?,idem(&h)?,b.company,&b.title,&b.description,amount(&b.amount_minor)?).await?))
}
pub(crate) async fn job_action(State(app):State<App>,Path((id,a)):Path<(Uuid,String)>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"jobs",30).await?; Ok(Json(core::economy::job_action(&app.db,&session_hash(&h)?,id,&a).await?))
}
