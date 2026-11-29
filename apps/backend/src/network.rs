use super::*;
use axum::extract::Path;

fn key(h: &HeaderMap) -> Api<Uuid> {
    h.get("idempotency-key").and_then(|v|v.to_str().ok()).and_then(|v|Uuid::parse_str(v).ok()).ok_or_else(||bad("idempotency_key_required"))
}
fn output(v: Value) -> Api<Json<Value>> {
    let Some(e)=v.get("error").and_then(Value::as_str) else {return Ok(Json(v));};
    Err(match e {
        "company_not_found"=>ApiError(StatusCode::NOT_FOUND,"company_not_found"),
        "merchant_not_found"=>ApiError(StatusCode::NOT_FOUND,"merchant_not_found"),
        "terminal_not_found"=>ApiError(StatusCode::NOT_FOUND,"terminal_not_found"),
        "payment_not_found"=>ApiError(StatusCode::NOT_FOUND,"payment_not_found"),
        "invalid_name"=>bad("invalid_name"),"invalid_payment"=>bad("invalid_payment"),"invalid_action"=>bad("invalid_action"),
        "merchant_exists"=>conflict("merchant_exists"),"terminal_limit"=>conflict("terminal_limit"),"payment_unavailable"=>conflict("payment_unavailable"),
        "card_unavailable"=>conflict("card_unavailable"),"license_unavailable"=>conflict("license_unavailable"),"insufficient_funds"=>conflict("insufficient_funds"),"tariff_changed"=>conflict("tariff_changed"),"idempotency_conflict"=>conflict("idempotency_conflict"),
        _=>ApiError(StatusCode::INTERNAL_SERVER_ERROR,"database_error")
    })
}
const VIEW: &str="SELECT p.id,p.amount::text AS amount_minor,p.description,p.status,p.expires_at,p.created_at,p.changed_at,c.name AS merchant,t.name AS terminal,COALESCE(p.buyer=$1,false) AS is_buyer,c.founder=$1 AS is_merchant FROM payment_intents p JOIN payment_terminals t ON t.id=p.terminal_id JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id";
pub(crate) async fn quote(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    actor(&app,&h).await?;
    let v:Value=sqlx::query_scalar("SELECT jsonb_build_object('version',(SELECT value FROM settings WHERE key='network_tariff_version'),'merchant_fee_minor',(SELECT value::text FROM settings WHERE key='merchant_fee_minor'),'terminal_fee_minor',(SELECT value::text FROM settings WHERE key='terminal_fee_minor'),'currency','SIM:VLR')").fetch_one(&app.db).await?;
    Ok(Json(v))
}
pub(crate) async fn merchants(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let items:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(jsonb_build_object('id',m.id,'company_id',c.id,'name',c.name,'terminals',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',t.id,'name',t.name) ORDER BY t.created_at,t.id) FROM payment_terminals t WHERE t.merchant_id=m.id),'[]'::jsonb)) ORDER BY m.created_at,m.id),'[]'::jsonb) FROM merchants m JOIN companies c ON c.id=m.company_id WHERE c.founder=$1").bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Merchant { company_id:Uuid,tariff_version:i64 }
pub(crate) async fn register(State(app):State<App>,h:HeaderMap,Json(b):Json<Merchant>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("network:{u}"),60).await?;
    output(sqlx::query_scalar("SELECT network_register($1,$2,$3,$4,NULL,'merchant')").bind(u).bind(key(&h)?).bind(b.company_id).bind(b.tariff_version).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Terminal { merchant_id:Uuid,tariff_version:i64,name:String }
pub(crate) async fn terminal(State(app):State<App>,h:HeaderMap,Json(b):Json<Terminal>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("network:{u}"),60).await?;
    output(sqlx::query_scalar("SELECT network_register($1,$2,$3,$4,$5,'terminal')").bind(u).bind(key(&h)?).bind(b.merchant_id).bind(b.tariff_version).bind(b.name.trim()).fetch_one(&app.db).await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Intent { terminal_id:Uuid,amount_minor:String,description:String }
pub(crate) async fn create(State(app):State<App>,h:HeaderMap,Json(b):Json<Intent>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("network:{u}"),60).await?;
    let n=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    output(sqlx::query_scalar("SELECT create_payment($1,$2,$3,$4,$5)").bind(u).bind(key(&h)?).bind(b.terminal_id).bind(n).bind(b.description.trim()).fetch_one(&app.db).await?)
}
pub(crate) async fn list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let q=format!("SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC,x.id),'[]'::jsonb) FROM ({VIEW} WHERE p.buyer=$1 OR c.founder=$1 ORDER BY p.created_at DESC,p.id LIMIT 100)x");
    let items:Value=sqlx::query_scalar(&q).bind(u).fetch_one(&app.db).await?;
    Ok(Json(json!({"items":items})))
}
pub(crate) async fn detail(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("payment_read:{u}"),120).await?;
    let q=format!("SELECT to_jsonb(x) FROM ({VIEW} WHERE p.id=$2 AND (p.buyer=$1 OR c.founder=$1 OR (p.status='pending' AND p.expires_at>now())))x");
    let item:Value=sqlx::query_scalar(&q).bind(u).bind(id).fetch_optional(&app.db).await?.ok_or(ApiError(StatusCode::NOT_FOUND,"payment_not_found"))?;
    Ok(Json(item))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Authorization { card_id:Uuid,amount_minor:String }
pub(crate) async fn authorize(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Authorization>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("network:{u}"),60).await?;
    let n=parse_amount(&b.amount_minor).ok_or_else(||bad("invalid_amount"))?;
    output(sqlx::query_scalar("SELECT payment_step($1,$2,'authorize',$3,$4)").bind(u).bind(id).bind(b.card_id).bind(n).fetch_one(&app.db).await?)
}
pub(crate) async fn transition(State(app):State<App>,Path((id,action)):Path<(Uuid,String)>,h:HeaderMap)->Api<Json<Value>> {
    let u=actor(&app,&h).await?;throttle(&app,&format!("network:{u}"),60).await?;
    if !matches!(action.as_str(),"capture"|"cancel"|"refund") {return Err(bad("invalid_action"));}
    output(sqlx::query_scalar("SELECT payment_step($1,$2,$3,NULL,NULL)").bind(u).bind(id).bind(action).fetch_one(&app.db).await?)
}
