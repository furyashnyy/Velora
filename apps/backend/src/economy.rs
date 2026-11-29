use super::*;
use axum::extract::Path;

fn key(h: &HeaderMap) -> Api<Uuid> {
    h.get("idempotency-key").and_then(|v| v.to_str().ok()).and_then(|v| Uuid::parse_str(v).ok()).ok_or_else(|| bad("idempotency_key_required"))
}
fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("invalid_amount") => Err(bad("invalid_amount")),
        Some("invalid_job") => Err(bad("invalid_job")),
        Some("contract_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"contract_not_found")),
        Some("job_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"job_not_found")),
        Some("company_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"company_not_found")),
        Some("account_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"account_not_found")),
        Some("tariff_changed") => Err(conflict("tariff_changed")),
        Some("idempotency_conflict") => Err(conflict("idempotency_conflict")),
        Some("license_unavailable") => Err(conflict("license_unavailable")),
        Some("product_limit") => Err(conflict("product_limit")),
        Some("credit_limit") => Err(conflict("credit_limit")),
        Some("interest_budget_exhausted") => Err(conflict("interest_budget_exhausted")),
        Some("insufficient_funds") => Err(conflict("insufficient_funds")),
        Some("contract_final") => Err(conflict("contract_final")),
        Some("product_recalled") => Err(conflict("product_recalled")),
        Some("out_of_stock") => Err(conflict("out_of_stock")),
        Some("job_unavailable") => Err(conflict("job_unavailable")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn terms(State(app):State<App>)->Api<Json<Value>> {
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',id,'version',version,'kind',kind,'label',label,'days',days,'rate_bps',rate_bps,'min_minor',min_minor::text,'max_minor',max_minor::text) ORDER BY kind,days),'[]'::jsonb) FROM retail_terms WHERE active").fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v,"currency":"SIM:VLR"})))
}
pub(crate) async fn contracts(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.opened_at DESC),'[]'::jsonb) FROM (SELECT id,term_id,term_version,kind,principal::text,interest::text,principal_left::text,interest_left::text,rate_bps,days,status,opened_at,due_at,closed_at,(kind='loan' AND status='active' AND due_at<=now()) AS overdue FROM retail_contracts WHERE actor=$1 ORDER BY (status='active') DESC,opened_at DESC LIMIT 100) x").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RetailOpen { term_id:String,version:i64,amount_minor:String }
pub(crate) async fn open(State(app):State<App>,h:HeaderMap,Json(b):Json<RetailOpen>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("retail-open:{u}"),20).await?;
    let n=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    result(sqlx::query_scalar("SELECT retail_open($1,$2,$3,$4,$5)").bind(u).bind(key(&h)?).bind(b.term_id).bind(b.version).bind(n).fetch_one(&app.db).await?)
}
pub(crate) async fn close(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("retail-close:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT close_saving($1,$2)").bind(u).bind(id).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Amount { amount_minor:String }
pub(crate) async fn repay(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Amount>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("retail-repay:{u}"),30).await?;
    let n=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    result(sqlx::query_scalar("SELECT repay_loan($1,$2,$3,$4)").bind(u).bind(key(&h)?).bind(id).bind(n).fetch_one(&app.db).await?)
}
pub(crate) async fn repayments(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC),'[]'::jsonb) FROM (SELECT id,contract_id,amount::text,principal::text,interest::text,created_at FROM loan_payments WHERE actor=$1 ORDER BY created_at DESC LIMIT 100) x").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v})))
}
pub(crate) async fn shop(State(app):State<App>)->Api<Json<Value>> {
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',id,'label',label,'price_minor',price::text,'version',version,'stock',stock::text) ORDER BY price),'[]'::jsonb) FROM available_shop_products").fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v,"currency":"SIM:VLR","seller":"Luma Market (NPC)"})))
}
pub(crate) async fn purchases(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC),'[]'::jsonb) FROM (SELECT id,product,product_label,quantity,unit_price::text,(quantity*unit_price)::text AS total_minor,created_at FROM shop_purchases WHERE actor=$1 ORDER BY created_at DESC LIMIT 100) x").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Purchase { product:String,version:i64,quantity:i32 }
pub(crate) async fn buy(State(app):State<App>,h:HeaderMap,Json(b):Json<Purchase>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("shop-buy:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT shop_buy($1,$2,$3,$4,$5)").bind(u).bind(key(&h)?).bind(b.product).bind(b.version).bind(b.quantity).fetch_one(&app.db).await?)
}
pub(crate) async fn jobs(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let v:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC),'[]'::jsonb) FROM (SELECT j.id,c.name AS company,j.title,j.description,j.reward::text,j.status,j.created_at,j.expires_at,(j.employer=$1) AS mine,COALESCE(j.worker=$1,false) AS assigned FROM job_contracts j JOIN companies c ON c.id=j.company WHERE j.employer=$1 OR j.worker=$1 OR (j.status='open' AND j.expires_at>now()) ORDER BY (j.employer=$1 OR j.worker=$1) DESC NULLS LAST,j.created_at DESC LIMIT 100) x").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":v})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Job { company:Uuid,title:String,description:String,amount_minor:String }
pub(crate) async fn create_job(State(app):State<App>,h:HeaderMap,Json(b):Json<Job>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("job-create:{u}"),20).await?;
    let n=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    result(sqlx::query_scalar("SELECT job_create($1,$2,$3,$4,$5,$6)").bind(u).bind(key(&h)?).bind(b.company).bind(b.title).bind(b.description).bind(n).fetch_one(&app.db).await?)
}
pub(crate) async fn job_action(State(app):State<App>,Path((id,a)):Path<(Uuid,String)>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("job-action:{u}"),60).await?;
    result(sqlx::query_scalar("SELECT job_transition($1,$2,$3)").bind(u).bind(id).bind(a).fetch_one(&app.db).await?)
}
