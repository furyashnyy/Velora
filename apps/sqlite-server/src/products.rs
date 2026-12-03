use super::*;
use axum::extract::Path;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Issue {
    design:String,
    #[serde(default="default_card_network")] network:String,
    #[serde(default="default_card_currency")] currency:String,
    bank:Option<String>,
    #[serde(default)] multicurrency:bool,
}
fn default_card_network()->String { "velora".into() }
fn default_card_currency()->String { "SIM:VLR".into() }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CardChange { status:String,version:i64 }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Movement { direction:String,counterparty:Uuid,amount_minor:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BankApplication { name:String,tariff_version:i64 }


pub(crate) async fn cards(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::business::cards(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn issue(State(app):State<App>,h:HeaderMap,Json(b):Json<Issue>)->Api<Json<Value>> {
limit(&app,&h,"card",30).await?; Ok(Json(core::business::issue_card_in_bank(&app.db,&session_hash(&h)?,idem(&h)?,&b.design,&b.network,&b.currency,b.bank.as_deref().unwrap_or("velora"),b.multicurrency).await?))
}
pub(crate) async fn card_detail(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::business::card_detail(&app.db,&session_hash(&h)?,id).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RevealChallenge {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reveal { challenge_id:Uuid, credential:String }

pub(crate) async fn card_reveal_challenge(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(_):Json<RevealChallenge>)->Api<Json<Value>> {
    let hash = session_hash(&h)?;
    let c=core::card_cvv::challenge(&app.db,&hash,id,app.mfa_key.is_some()).await?;
    if let Some((address, code)) = c.email_delivery {
        email::smtp_ready()?;
        email::deliver(&address,"security",&code).await?;
    }
    Ok(Json(json!({"challenge_id":c.id,"method":c.method,"expires_in":c.expires_in})))
}

pub(crate) async fn card_reveal(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Reveal>)->Api<Json<Value>> {
    let hash = session_hash(&h)?;
    let _permit=password_permit(&app)?;
    Ok(Json(json!({"cvv":core::card_cvv::reveal(&app.db,&hash,id,b.challenge_id,b.credential,app.mfa_key.as_ref()).await?})))
}

pub(crate) async fn card_change(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<CardChange>)->Api<Json<Value>> {
limit(&app,&h,"card",30).await?; Ok(Json(core::business::change_card(&app.db,&session_hash(&h)?,id,b.version,&b.status).await?))
}
pub(crate) async fn company_move(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap,Json(b):Json<Movement>)->Api<Json<Value>> {
limit(&app,&h,"company_move",60).await?; Ok(Json(core::business::company_move(&app.db,&session_hash(&h)?,idem(&h)?,id,&b.direction,b.counterparty,amount(&b.amount_minor)?).await?))
}
pub(crate) async fn company_history(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::business::company_history(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn bank_quote(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::institutions::bank_quote(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn bank_submit(State(app):State<App>,h:HeaderMap,Json(b):Json<BankApplication>)->Api<Json<Value>> {
limit(&app,&h,"bank_application",15).await?; Ok(Json(core::institutions::submit_bank(&app.db,&session_hash(&h)?,idem(&h)?,&b.name,b.tariff_version).await?))
}
pub(crate) async fn bank_list(State(app):State<App>,h:HeaderMap)->Api<Json<Value>> {
Ok(Json(core::institutions::bank_applications(&app.db,&session_hash(&h)?,false).await?))
}
pub(crate) async fn bank_cancel(State(app):State<App>,Path(id):Path<Uuid>,h:HeaderMap)->Api<Json<Value>> {
limit(&app,&h,"bank_application",15).await?; Ok(Json(core::institutions::bank_cancel(&app.db,&session_hash(&h)?,id).await?))
}
pub(crate) async fn licenses(State(app):State<App>)->Api<Json<Value>> {
let raw:String=sqlx::query_scalar("SELECT json_object('items',json_group_array(json_object('institution_id',institution_id,'kind',kind,'status',status))) FROM (SELECT * FROM institution_licenses ORDER BY institution_id,kind)").fetch_one(&app.db).await?; json_text(&raw)
}
