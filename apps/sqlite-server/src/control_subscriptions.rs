use crate::{
    Api, ApiError, App, StatusCode, bad, browser, conflict, control_access::ControlActor,
    control_center::Mutation, idem, limit, unauthorized,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, header},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction};
use uuid::Uuid;

#[path = "subscription_renewals.rs"]
pub(crate) mod renewals;
#[path = "subscription_installment_accounting.rs"]
mod installments;

const SECTION: &str = "tariff-subscriptions";
const TABLE: &str = "control_tariff_subscriptions_resource";
const PAGE: u32 = 25;
const COLUMNS: &[(&str, &str)] = &[
    ("title", "Тариф"),
    ("kind", "Тип"),
    ("status", "Статус"),
    ("family", "Код плана"),
    ("version", "Версия"),
    ("merchant", "Мерчант"),
    ("amount_minor", "За период, мин. ед."),
    ("period_days", "Дней"),
    ("card_bps", "VelCard, б. п."),
    ("due_at", "Следующее списание"),
    ("paid_until", "Оплачен до"),
];
const PROJECTION:&str="json_object('id',id,'kind',kind,'title',title,'status',status,'family',family,'version',version,
 'merchant',merchant,'merchant_id',merchant_id,'plan_id',plan_id,'currency',currency,'amount_minor',amount_minor,
 'period_days',period_days,'card_bps',card_bps,'due_at',due_at,'paid_until',paid_until,'accepted_at',accepted_at,'created_at',created_at)";
const FILTER:&str="(id LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\' OR kind LIKE ?1 ESCAPE '\\'
 OR status LIKE ?1 ESCAPE '\\' OR family LIKE ?1 ESCAPE '\\' OR coalesce(merchant,'') LIKE ?1 ESCAPE '\\'
 OR coalesce(merchant_id,'') LIKE ?1 ESCAPE '\\')";
const OWNER:&str="SELECT u.id FROM sessions s JOIN users u ON u.id=s.user_id
 JOIN companies c ON c.founder=u.id JOIN merchants m ON m.company_id=c.id
 WHERE s.token_hash=? AND m.id=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL
 AND u.deletion_requested_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)";
const NOT_FOUND: ApiError = ApiError(StatusCode::NOT_FOUND, "not_found");

fn field(key: &str, label: &str, type_: &str) -> Value {
    json!({"key":key,"label":label,"type":type_,"required":true})
}
fn action(id: &str, label: &str, fields: Vec<Value>) -> Value {
    json!({"id":id,"label":label,"fields":fields})
}

pub(crate) fn sections() -> Vec<Value> {
    vec![
        json!({"id":SECTION,"label":"Подписки на тарифы","group":"economy","columns":
        COLUMNS.iter().map(|(key,label)|json!({"key":key,"label":label})).collect::<Vec<_>>(),
        "actions":[action("publish","Опубликовать версию тарифа",vec![
          field("family","Код плана (строчные латинские буквы, цифры и дефис)","text"),
          field("title","Название тарифа","text"),
          field("amount_minor","Стоимость за период, мин. ед. VLR","text"),
          field("period_days","Период (7–366 дней)","integer"),
          field("card_bps","Комиссия VelCard (200–400 б. п.)","integer"),
        ]),action("offer","Предложить подписку мерчанту",vec![
          field("plan_id","ID версии тарифа","text"),
          field("merchant_id","ID мерчанта","text"),
        ])]}),
    ]
}

fn decode(row: String) -> Result<Value, sqlx::Error> {
    serde_json::from_str(&row).map_err(|e| sqlx::Error::Decode(Box::new(e)))
}
pub(crate) async fn list(
    db: &SqlitePool,
    section: &str,
    q: &str,
    page: u32,
    sort: &str,
) -> Result<Option<Value>, sqlx::Error> {
    if section != SECTION {
        return Ok(None);
    }
    let search = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let key = sort.strip_prefix('-').unwrap_or(sort);
    let col = COLUMNS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(k, _)| *k)
        .unwrap_or("created_at");
    let col = if col == "amount_minor" {
        "CAST(amount_minor AS INTEGER)"
    } else {
        col
    };
    let order = if sort.is_empty() || sort.starts_with('-') {
        "DESC"
    } else {
        "ASC"
    };
    let page = page.max(1);
    let mut tx = db.begin().await?;
    let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {TABLE} WHERE {FILTER}"))
        .bind(&search)
        .fetch_one(&mut *tx)
        .await?;
    let rows=sqlx::query_scalar::<_,String>(&format!(
        "SELECT {PROJECTION} FROM {TABLE} WHERE {FILTER} ORDER BY {col} {order},id LIMIT ?2 OFFSET ?3"))
      .bind(&search).bind(i64::from(PAGE)).bind(i64::from(page-1)*i64::from(PAGE))
      .fetch_all(&mut *tx).await?.into_iter().map(decode).collect::<Result<Vec<_>,_>>()?;
    tx.commit().await?;
    Ok(Some(
        json!({"rows":rows,"total":count,"page":page,"page_size":PAGE}),
    ))
}

async fn record(db: &mut SqliteConnection, id: &str) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(&format!("SELECT {PROJECTION} FROM {TABLE} WHERE id=?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .map(decode)
        .transpose()
}
pub(crate) async fn detail(
    db: &SqlitePool,
    section: &str,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    if section != SECTION {
        return Ok(None);
    }
    let mut tx = db.begin().await?;
    let Some(mut item) = record(&mut tx, id).await? else {
        return Ok(None);
    };
    let mut actions = match (item["kind"].as_str(), item["status"].as_str()) {
        (Some("plan"), Some("published")) => vec![action(
            "retire",
            "Закрыть версию для новых подписок",
            vec![],
        )],
        (Some("subscription"), Some("offered")) => {
            vec![action("withdraw", "Отозвать предложение", vec![])]
        }
        (Some("subscription"), Some("accepted")) => {
            let due = item["due_at"].as_i64().unwrap_or(i64::MAX);
            let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
                .fetch_one(&mut *tx)
                .await?;
            if due <= now {
                let mut expected =
                    field("due_at", "Ожидаемая дата списания (Unix-время)", "integer");
                expected["default"] = json!(due);
                vec![action(
                    "charge",
                    "Списать наступивший взнос по согласию",
                    vec![expected],
                )]
            } else {
                vec![]
            }
        }
        _ => vec![],
    };
    if item["kind"] == "plan" {
        let policy=installments::plan(&mut tx,id).await?;
        if item["status"]=="published" {actions.push(installments::split_action(&policy));}
        item["installment_split"]=policy;
    }
    if item["kind"] == "subscription" {
        item["renewal"] = sqlx::query_scalar::<_,String>("SELECT json_object('id',id,'status',status,'plan_id',plan_id,'version',version,'amount_minor',CAST(amount_minor AS TEXT),'period_days',period_days,'first_due',first_due,'expires_at',expires_at,'max_count',max_count,'remaining',remaining,'next_due',next_due) FROM subscription_renewal_latest WHERE subscription_id=?").bind(id).fetch_optional(&mut *tx).await?.map(decode).transpose()?.unwrap_or(Value::Null);
        let (posted,_,count)=installments::charges(&mut tx,id,None,true).await?;
        let refundable: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscription_installment_overview WHERE subscription_id=? AND refundable>0)").bind(id).fetch_one(&mut *tx).await?;
        if refundable {actions.push(installments::refund_action());}
        item["charges"]=json!(posted);
        item["charge_count"]=json!(count);
    }
    tx.commit().await?;
    Ok(Some(json!({"record":item,"actions":actions})))
}

fn text_input<'a>(body: &'a Value, key: &str, min: usize, max: usize) -> Api<&'a str> {
    body[key]
        .as_str()
        .map(str::trim)
        .filter(|s| (min..=max).contains(&s.chars().count()) && !s.chars().any(char::is_control))
        .ok_or_else(|| bad("invalid_subscription_data"))
}
fn uuid_input(body: &Value, key: &str) -> Api<String> {
    Uuid::parse_str(text_input(body, key, 36, 36)?)
        .ok()
        .filter(|u| !u.is_nil())
        .map(|u| u.to_string())
        .ok_or_else(|| bad("invalid_subscription_data"))
}
fn number(body: &Value, key: &str, min: i64, max: i64) -> Api<i64> {
    let v = &body[key];
    v.as_i64()
        .or_else(|| {
            let s = v.as_str()?;
            (!s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse::<i64>().ok())
                .flatten()
        })
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| bad("invalid_subscription_data"))
}
fn write_error(e: sqlx::Error) -> ApiError {
    if e.as_database_error()
        .is_some_and(|db| db.is_unique_violation())
    {
        return conflict("subscription_state_changed");
    }
    match e.as_database_error().map(|a| a.message()) {
        Some(
            "invalid subscription offer"
            | "invalid subscription decision"
            | "subscription installment unavailable"
            | "invalid subscription state",
        ) => conflict("subscription_state_changed"),
        Some("insufficient funds or ledger limit") => conflict("insufficient_funds"),
        _ => e.into(),
    }
}
fn state(item: &Value) -> String {
    json!({"status":item["status"],"version":item["version"],"due_at":item["due_at"],
        "paid_until":item["paid_until"],"amount_minor":item["amount_minor"]})
    .to_string()
}

pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    op: &str,
    body: &Value,
    key: Uuid,
) -> Api<Option<Mutation>> {
    if section != SECTION {
        return Ok(None);
    }
    administer(tx, &actor.user_id, id, op, body, key).await
}

async fn administer(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    id: &str,
    op: &str,
    body: &Value,
    key: Uuid,
) -> Api<Option<Mutation>> {
    let mut result_id = id.to_owned();
    let before = if id == "new" {
        None
    } else {
        record(&mut **tx, id).await?
    };
    match (id, op) {
        (_, "set-installment-split") if before.as_ref().is_some_and(|r|r["kind"]=="plan" && r["status"]=="published")=>{
            return installments::set_split(tx,actor,id,body).await.map(Some);
        }
        (_, "refund-installment") if before.as_ref().is_some_and(|r|r["kind"]=="subscription")=>{
            return installments::refund(tx,actor,id,body,key).await.map(Some);
        }
        ("new", "publish") => {
            let family = text_input(body, "family", 1, 48)?;
            if !family
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            {
                return Err(bad("invalid_subscription_code"));
            }
            result_id = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO tariff_subscription_plans(id,family,version,title,amount_minor,period_days,card_bps,actor_id)
                VALUES(?,?,COALESCE((SELECT max(version)+1 FROM tariff_subscription_plans WHERE family=?),1),?,?,?,?,?)")
              .bind(&result_id).bind(family).bind(family).bind(text_input(body,"title",3,96)?)
              .bind(number(body,"amount_minor",1,1_000_000_000_000)?).bind(number(body,"period_days",7,366)?)
              .bind(number(body,"card_bps",200,400)?).bind(actor).execute(&mut **tx).await.map_err(write_error)?;
        }
        ("new", "offer") => {
            let merchant = uuid_input(body, "merchant_id")?;
            let plan = uuid_input(body, "plan_id")?;
            result_id = Uuid::new_v4().to_string();
            let n=sqlx::query("INSERT INTO tariff_subscriptions(id,merchant_id,plan_id,offered_by) VALUES(?,?,?,?)
                ON CONFLICT(merchant_id,plan_id) WHERE status='offered' DO NOTHING")
                .bind(&result_id).bind(merchant).bind(plan).bind(actor).execute(&mut **tx).await.map_err(write_error)?.rows_affected();
            if n != 1 {
                return Err(conflict("subscription_offer_exists"));
            }
        }
        (_, "retire") => {
            if !before
                .as_ref()
                .is_some_and(|r| r["kind"] == "plan" && r["status"] == "published")
            {
                return Ok(None);
            }
            let n = sqlx::query(
                "UPDATE tariff_subscription_plans SET retired=1 WHERE id=? AND retired=0",
            )
            .bind(id)
            .execute(&mut **tx)
            .await?
            .rows_affected();
            if n != 1 {
                return Err(conflict("subscription_state_changed"));
            }
        }
        (_, "withdraw") => {
            let Some(v) = before
                .as_ref()
                .filter(|r| r["kind"] == "subscription" && r["status"] == "offered")
            else {
                return Ok(None);
            };
            sqlx::query("INSERT INTO tariff_subscription_decisions(id,subscription_id,actor_id,idempotency_key,operation,plan_version,confirmed)
                VALUES(?,?,?,?,'withdraw',?,0)")
              .bind(Uuid::new_v4().to_string()).bind(id).bind(actor).bind(format!("control:{key}"))
              .bind(v["version"].as_i64().ok_or_else(||bad("invalid_subscription_data"))?)
              .execute(&mut **tx).await.map_err(write_error)?;
        }
        (_, "charge") => {
            if !before
                .as_ref()
                .is_some_and(|r| r["kind"] == "subscription" && r["status"] == "accepted")
            {
                return Ok(None);
            }
            let due = number(body, "due_at", 1, i64::MAX)?;
            let n=sqlx::query("INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
              SELECT ?,s.id,?,?,s.due_at,p.amount_minor,unixepoch(),unixepoch()+p.period_days*86400,?
              FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id
              WHERE s.id=? AND s.status='accepted' AND s.due_at=? AND s.due_at<=unixepoch()")
              .bind(Uuid::new_v4().to_string()).bind(actor).bind(key.to_string()).bind(text_input(body,"reason",4,300)?)
              .bind(id).bind(due).execute(&mut **tx).await.map_err(write_error)?.rows_affected();
            if n != 1 {
                return Err(conflict("subscription_not_due"));
            }
        }
        _ => return Ok(None),
    };
    let after = record(&mut **tx, &result_id)
        .await?
        .ok_or_else(|| conflict("subscription_state_changed"))?;
    Ok(Some(Mutation {
        response: json!({"id":result_id,"status":after["status"],"version":after["version"]}),
        from_state: before.map(|v| state(&v)),
        to_state: Some(state(&after)),
    }))
}

fn session(headers: &HeaderMap, write: bool) -> Api<Vec<u8>> {
    if headers.contains_key(header::AUTHORIZATION) {
        return Err(unauthorized());
    }
    if write {
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !headers.contains_key(header::ORIGIN) || !browser::same_origin(headers, &host) {
            return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
        }
    }
    let cookie = browser::session_cookie(headers).ok_or_else(unauthorized)?;
    Ok(Sha256::digest(cookie.as_bytes()).to_vec())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MerchantSubscriptionQuery {
    charge_subscription: Option<Uuid>,
    charge_before: Option<Uuid>,
}
pub(crate) async fn merchant_list(
    State(app): State<App>,
    Path(merchant): Path<Uuid>,
    Query(query): Query<MerchantSubscriptionQuery>,
    h: HeaderMap,
) -> Api<Json<Value>> {
    let hash = session(&h, false)?;
    limit(&app, &h, "tariff-subscription-read", 30).await?;
    let merchant = merchant.to_string();
    let mut tx = app.db.begin().await?;
    sqlx::query_scalar::<_, String>(OWNER)
        .bind(&hash)
        .bind(&merchant)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(NOT_FOUND)?;
    if let Some(sub)=query.charge_subscription {
        let sub=sub.to_string();
        let scoped:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tariff_subscriptions WHERE id=? AND merchant_id=?)")
            .bind(&sub).bind(&merchant).fetch_one(&mut *tx).await?;
        if !scoped{return Err(NOT_FOUND);}
        let cursor=if let Some(before)=query.charge_before {
            let before=before.to_string();
            let at:i64=sqlx::query_scalar("SELECT paid_from FROM tariff_subscription_charges WHERE subscription_id=? AND id=?")
                .bind(&sub).bind(&before).fetch_optional(&mut *tx).await?.ok_or(NOT_FOUND)?;
            Some((at,before))
        }else{None};
        let (charges,next,count)=installments::charges(&mut tx,&sub,cursor,false).await?;
        tx.commit().await?;
        return Ok(Json(json!({"charges":charges,"next_before":next,"charge_count":count})));
    }
    if query.charge_before.is_some(){return Err(bad("invalid_subscription_data"));}
    let mut rows=sqlx::query_scalar::<_,String>(
        "SELECT json_object('id',s.id,'status',s.status,'title',p.title,'version',p.version,
         'plan_id',p.id,'amount_minor',CAST(p.amount_minor AS TEXT),'period_days',p.period_days,'card_bps',p.card_bps,
         'renewal',json((SELECT json_object('id',r.id,'status',r.status,'remaining',r.remaining,'next_due',r.next_due,'first_due',r.first_due,'max_count',r.max_count,'expires_at',r.expires_at) FROM subscription_renewal_latest r WHERE r.subscription_id=s.id)),
         'due_at',s.due_at,'paid_until',s.paid_until,'plan_retired',json(CASE p.retired WHEN 1 THEN 'true' ELSE 'false' END))
         FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id WHERE s.merchant_id=?
         ORDER BY CASE s.status WHEN 'accepted' THEN 0 WHEN 'offered' THEN 1 ELSE 2 END,s.offered_at DESC,s.id LIMIT 30")
      .bind(&merchant).fetch_all(&mut *tx).await?.into_iter().map(decode).collect::<Result<Vec<_>,_>>()?;
    for row in &mut rows {
        let id=row["id"].as_str().ok_or_else(||bad("invalid_subscription_data"))?.to_owned();
        let (charges,next,count)=installments::charges(&mut tx,&id,None,false).await?;
        row["charges"]=json!(charges);
        row["charge_count"]=json!(count);
        row["charges_next_before"]=json!(next);
    }
    tx.commit().await?;
    Ok(Json(json!({"items":rows,"renewals_available":renewals::available()})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MerchantDecision {
    subscription_id: Uuid,
    operation: String,
    version: i64,
    confirmed: bool,
}

pub(crate) async fn merchant_decision(
    State(app): State<App>,
    Path(merchant): Path<Uuid>,
    h: HeaderMap,
    Json(body): Json<MerchantDecision>,
) -> Api<Json<Value>> {
    let hash = session(&h, true)?;
    let key = idem(&h)?;
    limit(&app, &h, "tariff-subscription-decision", 15).await?;
    let mut tx = app.db.begin_with("BEGIN IMMEDIATE").await?;
    let value = decide(&mut tx, &hash, &merchant.to_string(), key, &body).await?;
    tx.commit().await?;
    Ok(Json(value))
}

async fn decide(
    tx: &mut Transaction<'_, Sqlite>,
    hash: &[u8],
    merchant: &str,
    key: Uuid,
    body: &MerchantDecision,
) -> Api<Value> {
    if key.is_nil()
        || body.subscription_id.is_nil()
        || !matches!(body.operation.as_str(), "accept" | "decline" | "cancel")
        || (body.operation == "accept") != body.confirmed
        || !(1..=1_000_000_000).contains(&body.version)
    {
        return Err(bad("invalid_subscription_data"));
    }
    let actor: String = sqlx::query_scalar(OWNER)
        .bind(hash)
        .bind(merchant)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(NOT_FOUND)?;
    let id = body.subscription_id.to_string();
    let key = format!("merchant:{key}");
    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM tariff_subscriptions WHERE id=? AND merchant_id=?)",
    )
    .bind(&id)
    .bind(merchant)
    .fetch_one(&mut **tx)
    .await?;
    if !owned {
        return Err(NOT_FOUND);
    }
    let prior:Option<(String,String,i64,bool)>=sqlx::query_as(
        "SELECT subscription_id,operation,plan_version,confirmed FROM tariff_subscription_decisions WHERE actor_id=? AND idempotency_key=?")
        .bind(&actor).bind(&key).fetch_optional(&mut **tx).await?;
    if let Some((old_id, op, version, confirmed)) = prior {
        if old_id != id
            || op != body.operation
            || version != body.version
            || confirmed != body.confirmed
        {
            return Err(conflict("idempotency_conflict"));
        }
    } else {
        sqlx::query("INSERT INTO tariff_subscription_decisions(id,subscription_id,actor_id,idempotency_key,operation,plan_version,confirmed)
            VALUES(?,?,?,?,?,?,?)")
          .bind(Uuid::new_v4().to_string()).bind(&id).bind(actor).bind(&key).bind(&body.operation).bind(body.version).bind(body.confirmed)
          .execute(&mut **tx).await.map_err(write_error)?;
    }
    let status = match body.operation.as_str() {
        "accept" => "accepted",
        "decline" => "declined",
        _ => "cancelled",
    };
    Ok(json!({"id":id,"status":status}))
}
