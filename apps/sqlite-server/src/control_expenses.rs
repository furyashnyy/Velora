//! An operating budget is neither a refundable commission reserve nor a revenue account.
//! Every balance movement is executed by a matching, independently approved settlement.
use crate::{Api, ApiError, bad, conflict, control_access::ControlActor, control_center::Mutation};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

const SECTION: &str = "platform-expenses";
const COLUMNS: &[(&str, &str)] = &[
    ("reference", "Номер документа"),
    ("kind", "Операция"),
    ("category", "Категория"),
    ("status", "Состояние"),
    ("book", "Банк"),
    ("currency", "Валюта"),
    ("amount_minor", "Сумма, мин. ед."),
    ("budget_balance_minor", "Остаток бюджета, мин. ед."),
    ("created_at", "Создано UTC"),
];
fn op(id: &str, label: &str, fields: Vec<Value>) -> Value {
    json!({"id":id,"label":label,"fields":fields})
}
fn fields(fund: bool) -> Vec<Value> {
    let mut v = vec![
        json!({"key":"account_id","label":if fund{"ID своего депозитного счёта для взноса"}else{"ID депозитного счёта получателя"},"type":"text","required":true}),
        json!({"key":"amount_minor","label":"Сумма в минимальных единицах валюты счёта","type":"text","required":true}),
        json!({"key":"reference","label":"Номер документа (латиница, цифры, . / - _)","type":"text","required":true}),
    ];
    if !fund {
        v.push(json!({"key":"category","label":"Статья расхода","type":"select","required":true,
  "options":[{"value":"infrastructure","label":"Инфраструктура"},{"value":"services","label":"Услуги"},{"value":"support","label":"Поддержка"},{"value":"other","label":"Другое"}]}));
    }
    v
}
pub(crate) fn sections() -> Vec<Value> {
    vec![
        json!({"id":SECTION,"label":"Операционные расходы","group":"operations","columns":COLUMNS.iter().map(|(key,label)|json!({"key":key,"label":label})).collect::<Vec<_>>(),
 "actions":[op("fund","Пополнить бюджет из своих средств",fields(true)),op("expense","Оплатить расход из бюджета",fields(false))]}),
    ]
}
const ROW:&str="json_object('id',id,'kind',kind,'reference',reference,'category',category,'account_id',account_id,'amount_minor',CAST(amount_minor AS TEXT),
 'currency',currency,'book',book,'budget_balance_minor',CAST(budget_balance_minor AS TEXT),'status',status,'reason',reason,'outcome_reason',outcome_reason,
 'proposer',proposer,'reviewer',reviewer,'created_at',created_at,'decided_at',decided_at,'settlement_id',settlement_id)";
const FILTER: &str = "instr(lower(reference),lower(?1)) OR instr(lower(id),lower(?1)) OR instr(lower(book),lower(?1)) OR instr(lower(currency),lower(?1)) OR instr(lower(category),lower(?1)) OR instr(lower(kind),lower(?1)) OR instr(lower(status),lower(?1)) OR instr(lower(account_id),lower(?1))";
fn decode(s: String) -> Result<Value, sqlx::Error> {
    serde_json::from_str(&s).map_err(|e| sqlx::Error::Decode(Box::new(e)))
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
    let page = page.max(1);
    let col = COLUMNS
        .iter()
        .find(|(k, _)| *k == sort.trim_start_matches('-'))
        .map_or("created_at", |(k, _)| *k);
    let dir = if sort.is_empty() || sort.starts_with('-') {
        "DESC"
    } else {
        "ASC"
    };
    let mut tx = db.begin().await?;
    let total: i64 = sqlx::query_scalar(&format!(
        "SELECT count(*) FROM operating_request_resource WHERE {FILTER}"
    ))
    .bind(q)
    .fetch_one(&mut *tx)
    .await?;
    let rows=sqlx::query_scalar::<_,String>(&format!("SELECT {ROW} FROM operating_request_resource WHERE {FILTER} ORDER BY {col} {dir},id LIMIT 25 OFFSET ?2")).bind(q).bind(i64::from(page-1)*25).fetch_all(&mut *tx).await?.into_iter().map(decode).collect::<Result<Vec<_>,_>>()?;
    tx.commit().await?;
    Ok(Some(
        json!({"rows":rows,"page":page,"page_size":25,"total":total}),
    ))
}
async fn get(c: &mut sqlx::SqliteConnection, id: &str) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(&format!(
        "SELECT {ROW} FROM operating_request_resource WHERE id=?"
    ))
    .bind(id)
    .fetch_optional(c)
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
    let mut c = db.acquire().await?;
    Ok(get(&mut c, id).await?.map(|record| {
        let a = if record["status"] == "pending" {
            vec![
                op("approve", "Подтвердить и провести", vec![]),
                op("reject", "Отклонить", vec![]),
            ]
        } else {
            vec![]
        };
        json!({"record":record,"actions":a})
    }))
}
fn write_error(e: sqlx::Error) -> ApiError {
    match e.as_database_error().map(|d| d.message()) {
        Some("independent_review_required") => {
            ApiError(StatusCode::FORBIDDEN, "independent_approval_required")
        }
        Some("operating_ineligible") => conflict("operating_account_ineligible"),
        Some("insufficient funds or ledger limit") => conflict("insufficient_funds"),
        Some(x) if x.contains("operating_requests.kind") => conflict("duplicate_expense_reference"),
        Some(x) if x.contains("operating_decisions.request_id") => {
            conflict("expense_already_decided")
        }
        _ => e.into(),
    }
}
fn state(r: &Value) -> String {
    json!({"id":r["id"],"kind":r["kind"],"status":r["status"],"currency":r["currency"],"amount_minor":r["amount_minor"],"settlement":r["settlement_id"]}).to_string()
}
pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if section != SECTION {
        return Ok(None);
    }
    let reason = body["reason"]
        .as_str()
        .map(str::trim)
        .filter(|s| (4..=300).contains(&s.chars().count()) && !s.chars().any(char::is_control))
        .ok_or_else(|| bad("reason_required"))?;
    let (rid, prior) = match (id, action) {
        ("new", "fund" | "expense") => {
            let acct = body["account_id"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| bad("invalid_account_id"))?;
            let v = &body["amount_minor"];
            let amount = v
                .as_i64()
                .or_else(|| {
                    let s = v.as_str()?;
                    if s.len() > 13 || !s.bytes().all(|n| n.is_ascii_digit()) {
                        return None;
                    }
                    s.parse().ok()
                })
                .filter(|v| (1..=1_000_000_000_000).contains(v))
                .ok_or_else(|| bad("invalid_amount"))?;
            let reference = body["reference"]
                .as_str()
                .map(str::trim)
                .filter(|s| {
                    (1..=64).contains(&s.len())
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._/-".contains(&b))
                })
                .ok_or_else(|| bad("invalid_document_reference"))?
                .to_ascii_uppercase();
            let cat = if action == "fund" {
                "funding"
            } else {
                body["category"]
                    .as_str()
                    .filter(|s| matches!(*s, "infrastructure" | "services" | "support" | "other"))
                    .ok_or_else(|| bad("invalid_expense_category"))?
            };
            let rid = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO operating_requests(id,kind,proposer,account_id,amount_minor,reference,category,reason) VALUES(?,?,?,?,?,?,?,?)")
      .bind(&rid).bind(action).bind(&actor.user_id).bind(acct.to_string()).bind(amount).bind(reference).bind(cat).bind(reason).execute(&mut **tx).await.map_err(write_error)?;
            (rid, None)
        }
        (_, "approve" | "reject") => {
            let Some(record) = get(&mut **tx, id).await? else {
                return Ok(None);
            };
            if record["proposer"] == actor.user_id {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "independent_approval_required",
                ));
            }
            if record["status"] != "pending" {
                return Err(conflict("expense_already_decided"));
            }
            sqlx::query("INSERT INTO operating_decisions(id,request_id,reviewer,decision,reason) VALUES(?,?,?,?,?)")
     .bind(Uuid::new_v4().to_string()).bind(id).bind(&actor.user_id).bind(action).bind(reason).execute(&mut **tx).await.map_err(write_error)?;
            (id.to_owned(), Some(state(&record)))
        }
        _ => return Ok(None),
    };
    let record = get(&mut **tx, &rid)
        .await?
        .ok_or_else(|| conflict("expense_state_changed"))?;
    Ok(Some(Mutation {
        from_state: prior,
        to_state: Some(state(&record)),
        response: json!({"id":rid,"status":record["status"],"record":record}),
    }))
}
