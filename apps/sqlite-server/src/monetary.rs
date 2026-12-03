use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Proposal { kind:String,expected_version:i64,key_bps:Option<i32>,deposit_bps:Option<i32>,lending_bps:Option<i32>,reserve_bps:Option<i32>,amount_minor:Option<String>,reason:String,recipient:Option<String> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision { decision:String,reason:String }


pub(crate) async fn list(State(app):State<App>) -> Api<Json<Value>> {
Ok(Json(core::institutions::cb_public(&app.db).await?))
}
pub(crate) async fn detail(State(app):State<App>,Path(cb):Path<String>) -> Api<Json<Value>> {
Ok(Json(core::institutions::cb_detail(&app.db,&cb).await?))
}
pub(crate) async fn governance(State(app):State<App>,Path(cb):Path<String>,h:HeaderMap) -> Api<Json<Value>> {
let t=session_hash(&h)?;let mut tx=app.db.begin().await?;let u=actor_tx(&mut tx,&t).await?;let raw:String=sqlx::query_scalar(include_str!("../queries/governance.sql")).bind(u).bind(cb).fetch_one(&mut *tx).await?;tx.commit().await?;json_text(&raw)
}
pub(crate) async fn submit(State(app):State<App>,Path(cb):Path<String>,h:HeaderMap,Json(b):Json<Proposal>) -> Api<Json<Value>> {
limit(&app,&h,"cb-propose",20).await?;let rates=match (b.key_bps,b.deposit_bps,b.lending_bps,b.reserve_bps){(Some(a),Some(b),Some(c),Some(d))=>Some([a.into(),b.into(),c.into(),d.into()]),(None,None,None,None)=>None,_=>return Err(bad("invalid_proposal"))};Ok(Json(core::institutions::cb_submit_to(&app.db,&session_hash(&h)?,idem(&h)?,&cb,&b.kind,b.expected_version,rates,optional_amount(b.amount_minor.as_deref())?,&b.reason,b.recipient.as_deref()).await?))
}
pub(crate) async fn decide(State(app):State<App>,Path((cb,id)):Path<(String,Uuid)>,h:HeaderMap,Json(b):Json<Decision>) -> Api<Json<Value>> {
limit(&app,&h,"cb-review",30).await?;let yes=decision(&b.decision)?;Ok(Json(core::institutions::cb_decide(&app.db,&session_hash(&h)?,&cb,id,yes,&b.reason).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Charter { code:String,currency_name:String,bank_name:String,proposer:String,reviewer:String,daily_issue_cap_minor:String }

pub(crate) async fn charter(State(app):State<App>,h:HeaderMap,Json(b):Json<Charter>) -> Api<Json<Value>> {
    limit(&app,&h,"cb-charter",6).await?;
    Ok(Json(core::institutions::cb_charter(&app.db,&session_hash(&h)?,idem(&h)?,core::institutions::Charter{
        code:&b.code,currency_name:&b.currency_name,bank_name:&b.bank_name,proposer:&b.proposer,reviewer:&b.reviewer,
        daily_issue_cap:amount(&b.daily_issue_cap_minor)?,
    }).await?))
}
