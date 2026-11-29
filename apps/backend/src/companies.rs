use super::*;

pub(crate) async fn quote(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    actor(&app,&h).await?;
    let rows=sqlx::query("SELECT key,value FROM settings WHERE key IN ('company_fee_minor','company_capital_minor','company_tariff_version')").fetch_all(&app.db).await?;
    let get=|key: &str| rows.iter().find(|r| r.get::<String,_>("key")==key).map(|r|r.get::<i64,_>("value")).ok_or_else(||ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error"));
    let fee=get("company_fee_minor")?; let capital=get("company_capital_minor")?;
    Ok(Json(json!({"currency":CURRENCY,"version":get("company_tariff_version")?,"fee_minor":fee.to_string(),"capital_minor":capital.to_string(),"total_minor":(fee+capital).to_string()})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Formation { name:String, tariff_version:i64 }
pub(crate) async fn establish(State(app): State<App>, h: HeaderMap, Json(body): Json<Formation>) -> Api<Json<Value>> {
    let user=actor(&app,&h).await?;
    throttle(&app,&format!("formation:{user}"),15).await?;
    let key=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let name=body.name.trim();
    if !(3..=64).contains(&name.chars().count()) || name.chars().any(char::is_control) {return Err(bad("invalid_company_name"));}
    let result:Value=sqlx::query_scalar("SELECT establish_company($1,$2,$3,$4,$5,$6,$7,$8)").bind(user).bind(key).bind(name).bind(body.tariff_version).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).fetch_one(&app.db).await?;
    if let Some(error)=result.get("error").and_then(Value::as_str) {return Err(match error {
        "invalid_company_name"=>bad("invalid_company_name"),"idempotency_conflict"=>conflict("idempotency_conflict"),"tariff_changed"=>conflict("tariff_changed"),"company_name_taken"=>conflict("company_name_taken"),"insufficient_funds"=>conflict("insufficient_funds"),"account_not_found"=>ApiError(StatusCode::NOT_FOUND,"account_not_found"),_=>ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")});}
    Ok(Json(result))
}
pub(crate) async fn list(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let user=actor(&app,&h).await?;
    let rows=sqlx::query("SELECT c.id,c.name,c.fee,c.capital,c.created_at::text AS created_at,b.balance FROM companies c JOIN account_balances b ON b.id=c.account_id WHERE c.founder=$1 ORDER BY c.created_at DESC,c.id").bind(user).fetch_all(&app.db).await?;
    Ok(Json(json!({"items":rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"name":r.get::<String,_>("name"),"fee_minor":r.get::<i64,_>("fee").to_string(),"capital_minor":r.get::<i64,_>("capital").to_string(),"balance_minor":r.get::<i64,_>("balance").to_string(),"created_at":r.get::<String,_>("created_at"),"currency":CURRENCY,"status":"active"})).collect::<Vec<_>>()})))
}
