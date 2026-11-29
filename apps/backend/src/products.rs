use super::*;
use axum::extract::Path;

fn key(h: &HeaderMap) -> Api<Uuid> {
    h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))
}
fn result(value: Value) -> Api<Json<Value>> {
    if let Some(e)=value.get("error").and_then(Value::as_str) {
        return Err(match e {
            "invalid_design"=>bad("invalid_design"),"invalid_card_status"=>bad("invalid_card_status"),"invalid_amount"=>bad("invalid_amount"),"invalid_company_name"=>bad("invalid_company_name"),"recipient_unavailable"=>bad("recipient_unavailable"),
            "account_not_found"=>ApiError(StatusCode::NOT_FOUND,"account_not_found"),"card_not_found"=>ApiError(StatusCode::NOT_FOUND,"card_not_found"),"company_not_found"=>ApiError(StatusCode::NOT_FOUND,"company_not_found"),"application_not_found"=>ApiError(StatusCode::NOT_FOUND,"application_not_found"),
            "idempotency_conflict"=>conflict("idempotency_conflict"),"insufficient_funds"=>conflict("insufficient_funds"),"card_limit"=>conflict("card_limit"),"card_version_changed"=>conflict("card_version_changed"),"card_unavailable"=>conflict("card_unavailable"),"license_unavailable"=>conflict("license_unavailable"),"company_name_taken"=>conflict("company_name_taken"),"tariff_changed"=>conflict("tariff_changed"),"application_final"=>conflict("application_final"),_=>ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")
        });
    }
    Ok(Json(value))
}
pub(crate) async fn cards(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',id,'identifier','SIMCARD-VELORA-'||id::text,'design',design,'status',status,'version',version,'expires_at',expires_at,'account_id',account_id) ORDER BY created_at DESC),'[]'::jsonb) FROM virtual_cards WHERE owner_id=$1").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Issue { design:String }
pub(crate) async fn issue(State(app):State<App>,h:HeaderMap,Json(b):Json<Issue>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("card:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT issue_virtual_card($1,$2,$3,$4,$5)").bind(u).bind(key(&h)?).bind(b.design).bind(Uuid::new_v4()).bind(Uuid::new_v4()).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CardChange { status:String,version:i64 }
pub(crate) async fn card_change(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<CardChange>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("card:{u}"),30).await?;
    result(sqlx::query_scalar("SELECT change_virtual_card($1,$2,$3,$4,$5)").bind(u).bind(id).bind(b.version).bind(b.status).bind(Uuid::new_v4()).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Movement { direction:String,counterparty:Uuid,amount_minor:String }
pub(crate) async fn company_move(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Movement>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("company_move:{u}"),60).await?;
    let n=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    result(sqlx::query_scalar("SELECT move_company_funds($1,$2,$3,$4,$5,$6,$7,$8)").bind(u).bind(key(&h)?).bind(id).bind(b.direction).bind(b.counterparty).bind(n).bind(Uuid::new_v4()).bind(Uuid::new_v4()).fetch_one(&app.db).await?)
}
pub(crate) async fn company_history(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM companies WHERE id=$1 AND founder=$2)").bind(id).bind(u).fetch_one(&app.db).await?;
    if !owned {return Err(ApiError(StatusCode::NOT_FOUND,"company_not_found"));}
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY t.created_at DESC,t.id),'[]'::jsonb) FROM (SELECT m.id,m.direction,m.counterparty,m.amount::text AS amount_minor,m.created_at FROM company_movements m JOIN companies c ON c.id=m.company_id WHERE c.id=$1 AND c.founder=$2 ORDER BY m.created_at DESC,m.id LIMIT 100)t").bind(id).bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
pub(crate) async fn licenses(State(app):State<App>)->Api<Json<Value>> {
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(l) ORDER BY l.institution_id,l.kind),'[]'::jsonb) FROM institution_licenses l").fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
pub(crate) async fn bank_quote(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    actor(&app,&h).await?;
    let rows=sqlx::query("SELECT key,value FROM settings WHERE key IN ('bank_fee_minor','bank_capital_minor','bank_collateral_minor','bank_tariff_version')").fetch_all(&app.db).await?;
    let get=|key:&str| rows.iter().find(|r|r.get::<String,_>("key")==key).map(|r|r.get::<i64,_>("value")).ok_or_else(||ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error"));
    let f=get("bank_fee_minor")?;let c=get("bank_capital_minor")?;let p=get("bank_collateral_minor")?;
    Ok(Json(json!({"currency":CURRENCY,"version":get("bank_tariff_version")?,"fee_minor":f.to_string(),"capital_minor":c.to_string(),"collateral_minor":p.to_string(),"total_minor":(f+c+p).to_string()})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BankApplication { name:String,tariff_version:i64 }
pub(crate) async fn bank_submit(State(app):State<App>,h:HeaderMap,Json(b):Json<BankApplication>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("bank_application:{u}"),15).await?;
    result(sqlx::query_scalar("SELECT submit_bank_application($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)").bind(u).bind(key(&h)?).bind(b.name.trim()).bind(b.tariff_version).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).fetch_one(&app.db).await?)
}
pub(crate) async fn bank_list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',id,'name',name,'status',status,'fee_minor',fee::text,'capital_minor',capital::text,'collateral_minor',collateral::text,'created_at',created_at,'institution_id',institution_id,'decision_reason',(SELECT reason FROM bank_decisions WHERE application_id=bank_applications.id)) ORDER BY created_at DESC),'[]'::jsonb) FROM bank_applications WHERE founder=$1").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
pub(crate) async fn bank_cancel(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("bank_application:{u}"),15).await?;
    result(sqlx::query_scalar("SELECT cancel_bank_application($1,$2,$3,$4)").bind(u).bind(id).bind(Uuid::new_v4()).bind(Uuid::new_v4()).fetch_one(&app.db).await?)
}
