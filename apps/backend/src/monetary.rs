use super::*;
use axum::extract::Path;

fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("forbidden") => Err(ApiError(StatusCode::FORBIDDEN,"forbidden")),
        Some("self_review") => Err(ApiError(StatusCode::FORBIDDEN,"self_review")),
        Some("proposal_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"proposal_not_found")),
        Some("invalid_cb_proposal") => Err(bad("invalid_cb_proposal")),
        Some("invalid_decision") => Err(bad("invalid_decision")),
        Some("policy_changed") => Err(conflict("policy_changed")),
        Some("proposal_final") => Err(conflict("proposal_final")),
        Some("proposal_limit") => Err(conflict("proposal_limit")),
        Some("issuance_cap") => Err(conflict("issuance_cap")),
        Some("facility_insufficient") => Err(conflict("facility_insufficient")),
        Some("reserve_mismatch") => Err(conflict("reserve_mismatch")),
        Some("idempotency_conflict") => Err(conflict("idempotency_conflict")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn list(State(app):State<App>) -> Api<Json<Value>> {
    let v:Value=sqlx::query_scalar("SELECT coalesce(jsonb_agg(to_jsonb(s) ORDER BY s.currency),'[]'::jsonb) FROM cb_summary s").fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v})))
}
pub(crate) async fn detail(State(app):State<App>,Path(cb):Path<String>) -> Api<Json<Value>> {
    let v:Value=sqlx::query_scalar("SELECT jsonb_build_object('summary',to_jsonb(s),'history',(SELECT coalesce(jsonb_agg(to_jsonb(h) ORDER BY h.version DESC),'[]'::jsonb) FROM (SELECT * FROM cb_public_history WHERE cb=$1 ORDER BY version DESC LIMIT 50) h),'banks',(SELECT coalesce(jsonb_agg(to_jsonb(b) ORDER BY b.name),'[]'::jsonb) FROM cb_bank_monitor b WHERE b.cb=$1)) FROM cb_summary s WHERE s.cb=$1").bind(cb).fetch_optional(&app.db).await?.ok_or(ApiError(StatusCode::NOT_FOUND,"cb_not_found"))?;
    Ok(Json(v))
}
pub(crate) async fn governance(State(app):State<App>,Path(cb):Path<String>,h:HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let v:Value=sqlx::query_scalar("SELECT jsonb_build_object('proposer',EXISTS(SELECT 1 FROM cb_members WHERE cb=$1 AND user_id=$2 AND role='proposer'),'reviewer',EXISTS(SELECT 1 FROM cb_members WHERE cb=$1 AND user_id=$2 AND role='reviewer'),'items',(SELECT coalesce(jsonb_agg(to_jsonb(q) ORDER BY q.created_at DESC),'[]'::jsonb) FROM (SELECT id,kind,expected_version,key_bps,deposit_bps,lending_bps,reserve_bps,amount::text AS amount_minor,reason,status,decision_reason,created_at,decided_at,proposer=$2 AS own FROM cb_proposals WHERE cb=$1 AND (proposer=$2 OR EXISTS(SELECT 1 FROM cb_members WHERE cb=$1 AND user_id=$2 AND role='reviewer')) ORDER BY (status='pending') DESC,created_at DESC LIMIT 100) q))").bind(cb).bind(u).fetch_one(&app.db).await?;
    Ok(Json(v))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Proposal { kind:String,expected_version:i64,key_bps:Option<i32>,deposit_bps:Option<i32>,lending_bps:Option<i32>,reserve_bps:Option<i32>,amount_minor:Option<String>,reason:String }
pub(crate) async fn submit(State(app):State<App>,Path(cb):Path<String>,h:HeaderMap,Json(b):Json<Proposal>) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("cb-propose:{u}"),20).await?;
    let k=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let n=match b.amount_minor {Some(s)=>Some(parse_amount(&s).ok_or_else(||bad("invalid_amount"))?),None=>None};
    result(sqlx::query_scalar("SELECT cb_submit($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)").bind(u).bind(k).bind(cb).bind(b.kind).bind(b.expected_version).bind(b.key_bps).bind(b.deposit_bps).bind(b.lending_bps).bind(b.reserve_bps).bind(n).bind(b.reason).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision { decision:String,reason:String }
pub(crate) async fn decide(State(app):State<App>,Path((cb,id)):Path<(String,Uuid)>,h:HeaderMap,Json(b):Json<Decision>) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("cb-review:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT cb_decide($1,$2,$3,$4,$5)").bind(u).bind(cb).bind(id).bind(b.decision).bind(b.reason).fetch_one(&app.db).await?)
}
