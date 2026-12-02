use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {decision:String,reason:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenAccount { bank:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OwnTransfer {from_id:Uuid,to_id:Uuid,amount_minor:String}


pub(crate) async fn permissions(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::institutions::regulator_permissions(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn queue(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::institutions::regulator_queue(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn decide(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Decision>)->Api<Json<Value>> {
limit(&app,&h,"regulation",30).await?; Ok(Json(core::institutions::bank_decide(&app.db,&session_hash(&h)?,id,&b.decision,&b.reason).await?))
}
pub(crate) async fn banks(State(app):State<App>)->Api<Json<Value>> {
Ok(Json(core::institutions::banks(&app.db).await?))
}
pub(crate) async fn claim(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"progression",30).await?; Ok(Json(core::economy::daily_grant(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn open(State(app):State<App>,h:HeaderMap,Json(b):Json<OpenAccount>)->Api<Json<Value>> {
limit(&app,&h,"open-account",20).await?; Ok(Json(core::settlement::open_account(&app.db,&session_hash(&h)?,&b.bank).await?))
}
pub(crate) async fn settle(State(app):State<App>,h:HeaderMap,Json(b):Json<OwnTransfer>)->Api<Json<Value>> {
limit(&app,&h,"rtgs",60).await?; Ok(Json(core::settlement::settle_own(&app.db,&session_hash(&h)?,idem(&h)?,b.from_id,b.to_id,amount(&b.amount_minor)?).await?))
}
pub(crate) async fn progression(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
let t=session_hash(&h)?;let mut tx=app.db.begin().await?;let u=actor_tx(&mut tx,&t).await?;let raw:String=sqlx::query_scalar("SELECT json_object('amount_minor',CAST((SELECT value FROM settings WHERE key='daily_grant_minor') AS TEXT),'fund_minor',CAST((SELECT balance FROM account_balances WHERE id=(SELECT account_id FROM economy_funds WHERE role='progression')) AS TEXT),'day',date('now'),'claimed',json(CASE WHEN EXISTS(SELECT 1 FROM daily_grants WHERE user_id=? AND claim_day=date('now')) THEN 'true' ELSE 'false' END))").bind(u).fetch_one(&mut *tx).await?;tx.commit().await?;json_text(&raw)
}
