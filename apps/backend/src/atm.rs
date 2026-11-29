use super::*;

fn result(v: Value) -> Api<Json<Value>> {
    match v.get("error").and_then(Value::as_str) {
        None => Ok(Json(v)),
        Some("invalid_atm_amount") => Err(bad("invalid_atm_amount")),
        Some("atm_unavailable") => Err(ApiError(StatusCode::NOT_FOUND,"atm_unavailable")),
        Some("account_not_found") => Err(ApiError(StatusCode::NOT_FOUND,"account_not_found")),
        Some("atm_stock") => Err(conflict("atm_stock")),
        Some("atm_capacity") => Err(conflict("atm_capacity")),
        Some("atm_daily_limit") => Err(conflict("atm_daily_limit")),
        Some("insufficient_cash") => Err(conflict("insufficient_cash")),
        Some("insufficient_funds") => Err(conflict("insufficient_funds")),
        Some("idempotency_conflict") => Err(conflict("idempotency_conflict")),
        Some("license_unavailable") => Err(conflict("license_unavailable")),
        _ => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")),
    }
}
pub(crate) async fn snapshot(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    result(sqlx::query_scalar("SELECT atm_snapshot($1)").bind(u).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Move { machine:String,direction:String,amount_minor:String }
pub(crate) async fn movement(State(app):State<App>,h:HeaderMap,Json(b):Json<Move>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("atm:{u}"),30).await?;
    let k=h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))?;
    let n=parse_amount(&b.amount_minor).filter(|n|n%100==0&&*n<=100000000).ok_or_else(||bad("invalid_atm_amount"))?;
    if b.machine.len()>64 || !matches!(b.direction.as_str(),"withdraw"|"deposit") {return Err(bad("invalid_atm_amount"));}
    result(sqlx::query_scalar("SELECT atm_move($1,$2,$3,$4,$5)").bind(u).bind(k).bind(b.machine).bind(b.direction).bind(n).fetch_one(&app.db).await?)
}

// Export only the authenticated user's deposit ledger, with exact integer amounts.
// Machine-readable fields have constrained formats; no user-supplied names/comments.
pub(crate) async fn statement(State(app):State<App>,h:HeaderMap)->Api<Response> {
    let u=actor(&app,&h).await?;
    throttle(&app,&format!("statement:{u}"),10).await?;
    let rows=sqlx::query("SELECT j.id,a.id AS account_id,j.event_type,j.currency,p.amount,to_char(j.created_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') AS time_utc FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id=$1 ORDER BY j.created_at DESC,j.id DESC LIMIT 1000").bind(u).fetch_all(&app.db).await?;
    let mut csv=String::from("simulation,journal_id,account_id,event_type,currency,amount_minor,time_utc\r\n");
    use std::fmt::Write;
    for r in rows {
        let _=writeln!(csv,"NOT REAL MONEY,{},{},{},{},{},{}\r",r.get::<Uuid,_>("id"),r.get::<Uuid,_>("account_id"),r.get::<String,_>("event_type"),r.get::<String,_>("currency"),r.get::<i64,_>("amount"),r.get::<String,_>("time_utc"));
    }
    Ok(([(header::CONTENT_TYPE,"text/csv; charset=utf-8"),(header::CONTENT_DISPOSITION,"attachment; filename=velora-simulation-statement.csv"),(header::CACHE_CONTROL,"no-store")],csv).into_response())
}
