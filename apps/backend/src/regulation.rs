use super::*;
use axum::extract::Path;

fn result(v: Value) -> Api<Json<Value>> {
    if let Some(e)=v.get("error").and_then(Value::as_str) {
        return Err(match e {
            "forbidden"=>ApiError(StatusCode::FORBIDDEN,"forbidden"),
            "self_review"=>ApiError(StatusCode::FORBIDDEN,"self_review"),
            "application_not_found"=>ApiError(StatusCode::NOT_FOUND,"application_not_found"),
            "account_not_found"=>ApiError(StatusCode::NOT_FOUND,"account_not_found"),
            "invalid_decision"=>bad("invalid_decision"),
            "invalid_amount"=>bad("invalid_amount"),
            "recipient_unavailable"=>bad("recipient_unavailable"),
            "application_final"=>conflict("application_final"),
            "company_name_taken"=>conflict("company_name_taken"),
            "insufficient_bank_reserves"=>conflict("insufficient_bank_reserves"),
            "reserve_mismatch"=>conflict("reserve_mismatch"),
            "progression_fund_exhausted"=>conflict("progression_fund_exhausted"),
            "idempotency_conflict"=>conflict("idempotency_conflict"),
            "insufficient_funds"=>conflict("insufficient_funds"),
            "license_unavailable"=>conflict("license_unavailable"),
            _=>ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")
        });
    }
    Ok(Json(v))
}
async fn is_regulator(app:&App,u:Uuid)->Api<bool>{
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=$1)").bind(u).fetch_one(&app.db).await?)
}
pub(crate) async fn permissions(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;
    Ok(Json(json!({"regulator":is_regulator(&app,u).await?})))
}
pub(crate) async fn queue(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;
    if !is_regulator(&app,u).await? {return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(q) ORDER BY q.created_at),'[]'::jsonb) FROM (SELECT a.id,a.name,a.founder=$1 AS own_application,a.capital::text AS capital_minor,a.collateral::text AS collateral_minor,a.created_at FROM bank_applications a WHERE a.status='under_review' ORDER BY a.created_at,a.id LIMIT 100) q").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {decision:String,reason:String}
pub(crate) async fn decide(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Decision>)->Api<Json<Value>>{
    let u=actor(&app,&h).await?; throttle(&app,&format!("regulation:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT decide_bank($1,$2,$3,$4)").bind(u).bind(id).bind(b.decision).bind(b.reason).fetch_one(&app.db).await?)
}
pub(crate) async fn banks(State(app):State<App>)->Api<Json<Value>>{
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',r.id,'name',r.name,'currency',r.currency,'reserve_minor',r.reserve_minor::text,'equity_minor',r.equity_minor::text,'deposit_license',l.status) ORDER BY r.name),'[]'::jsonb) FROM bank_reserve_report r JOIN institution_licenses l ON l.institution_id=r.id AND l.kind='deposit'").fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
pub(crate) async fn progression(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let u=actor(&app,&h).await?;
    let data:Value=sqlx::query_scalar("SELECT jsonb_build_object('amount_minor',(SELECT value::text FROM settings WHERE key='daily_grant_minor'),'fund_minor',(SELECT balance::text FROM account_balances WHERE id='00000000-0000-4000-8000-000000000006'),'day',(clock_timestamp() AT TIME ZONE 'UTC')::date,'claimed',EXISTS(SELECT 1 FROM daily_grants WHERE user_id=$1 AND claim_day=(clock_timestamp() AT TIME ZONE 'UTC')::date))").bind(u).fetch_one(&app.db).await?;
    Ok(Json(data))
}
pub(crate) async fn claim(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
    let u=actor(&app,&h).await?; throttle(&app,&format!("progression:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT claim_daily_grant($1)").bind(u).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenAccount { bank:String }
pub(crate) async fn open(State(app):State<App>,h:HeaderMap,Json(b):Json<OpenAccount>)->Api<Json<Value>>{
    let u=actor(&app,&h).await?; throttle(&app,&format!("open-account:{u}"),20).await?;
    result(sqlx::query_scalar("SELECT open_regulated_account($1,$2)").bind(u).bind(b.bank).fetch_one(&app.db).await?)
}
pub(crate) async fn settle(State(app):State<App>,h:HeaderMap,Json(b):Json<Transfer>)->Api<Json<Value>>{
    let u=actor(&app,&h).await?; throttle(&app,&format!("rtgs:{u}"),60).await?;
    let key=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let amount=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    result(sqlx::query_scalar("SELECT settle_rtgs($1,$2,$3,$4,$5)").bind(u).bind(key).bind(b.from_id).bind(b.to_id).bind(amount).fetch_one(&app.db).await?)
}
