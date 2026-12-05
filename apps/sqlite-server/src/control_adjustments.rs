use crate::{Api, ApiError, bad, conflict, control_access::ControlActor, control_center::Mutation};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

const SECTION: &str = "financial-operations";
const PAGE: u32 = 25;
const COLUMNS: &[(&str, &str)] = &[
    ("kind", "Операция"),
    ("status", "Статус"),
    ("amount_minor", "Сумма, мин. ед."),
    ("currency", "Валюта"),
    ("book", "Банк"),
    ("source_id", "Со счёта"),
    ("target_id", "На счёт"),
    ("proposer", "Инициатор"),
    ("approver", "Проверил"),
    ("created_at", "Создано UTC"),
];

fn field(key: &str, label: &str, ty: &str, required: bool) -> Value {
    json!({"key":key,"label":label,"type":ty,"required":required})
}
fn operation(id: &str, label: &str, fields: Vec<Value>) -> Value {
    json!({"id":id,"label":label,"fields":fields})
}
pub(crate) fn sections() -> Vec<Value> {
    vec![
        json!({"id":SECTION,"label":"Финансовые операции","group":"payments","columns":
        COLUMNS.iter().map(|(key,label)|json!({"key":key,"label":label})).collect::<Vec<_>>(),
        "actions":[operation("create","Создать запрос на операцию",vec![
            json!({"key":"kind","label":"Тип операции","type":"select","required":true,"options":[
                {"value":"fund","label":"Внести свои средства в фонд корректировок"},
                {"value":"credit","label":"Начислить из фонда корректировок"},
                {"value":"debit","label":"Списать в фонд корректировок"},
                {"value":"transfer","label":"Перевести внутри банка"},
                {"value":"reserve","label":"Зарезервировать на счёте"}
            ]}),
            field("source_id","ID исходного счёта","text",true),
            field("target_id","ID счёта назначения; для начисления, списания и перевода","text",false),
            field("amount_minor","Сумма в минимальных единицах валюты","number",true),
        ])]}),
    ]
}

const SELECT:&str="SELECT json_object('id',p.id,'kind',p.kind,'status',p.status,'proposer',p.proposer,'approver',p.approver,
 'source_id',p.source_id,'target_id',p.target_id,'release_of',p.release_of,'amount_minor',p.amount_minor,
 'currency',p.currency,'book',p.book,'created_at',p.created_at,'reason',p.reason,'outcome_reason',p.outcome_reason,
 'decided_at',p.decided_at,'reserved',p.reserved,'settlement_id',p.settlement_id,'adjustment_fund_id',f.account_id,
 'adjustment_fund_balance_minor',CAST(b.balance AS TEXT))
 FROM control_adjustments_resource p LEFT JOIN control_adjustment_funds f ON f.book=p.book AND f.currency=p.currency
 LEFT JOIN account_balances b ON b.id=f.account_id";
const FILTER: &str =
    "(p.id LIKE ?1 ESCAPE '\\' OR p.kind LIKE ?1 ESCAPE '\\' OR p.status LIKE ?1 ESCAPE '\\' OR
 coalesce(p.currency,'') LIKE ?1 ESCAPE '\\' OR coalesce(p.book,'') LIKE ?1 ESCAPE '\\' OR
 coalesce(p.source_id,'') LIKE ?1 ESCAPE '\\' OR coalesce(p.target_id,'') LIKE ?1 ESCAPE '\\' OR
 p.proposer LIKE ?1 ESCAPE '\\' OR coalesce(p.approver,'') LIKE ?1 ESCAPE '\\')";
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
    let dir = if sort.starts_with('-') || sort.is_empty() {
        "DESC"
    } else {
        "ASC"
    };
    let col = if col == "amount_minor" {
        "CAST(p.amount_minor AS INTEGER)".into()
    } else {
        format!("p.{col}")
    };
    let page = page.max(1);
    let mut tx = db.begin().await?;
    let total: i64 = sqlx::query_scalar(&format!(
        "SELECT count(*) FROM control_adjustments_resource p WHERE {FILTER}"
    ))
    .bind(&search)
    .fetch_one(&mut *tx)
    .await?;
    let rows = sqlx::query_scalar::<_, String>(&format!(
        "{SELECT} WHERE {FILTER} ORDER BY {col} {dir},p.id DESC LIMIT ?2 OFFSET ?3"
    ))
    .bind(&search)
    .bind(i64::from(PAGE))
    .bind(i64::from(page - 1) * i64::from(PAGE))
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(decode)
    .collect::<Result<Vec<_>, _>>()?;
    tx.commit().await?;
    Ok(Some(
        json!({"rows":rows,"total":total,"page":page,"page_size":PAGE}),
    ))
}

async fn get(conn: &mut sqlx::SqliteConnection, id: &str) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(&format!("{SELECT} WHERE p.id=?"))
        .bind(id)
        .fetch_optional(conn)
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
    let mut conn = db.acquire().await?;
    Ok(get(&mut conn, id).await?.map(|record| {
        let actions = if record["status"] == "pending" {
            vec![
                operation("approve", "Подтвердить и провести операцию", vec![]),
                operation("reject", "Отклонить запрос", vec![]),
            ]
        } else if record["kind"] == "reserve" && record["reserved"] == 1 {
            vec![operation("release", "Запросить снятие резерва", vec![])]
        } else {
            vec![]
        };
        json!({"record":record,"actions":actions})
    }))
}

fn amount(body: &Value) -> Api<i64> {
    let v = &body["amount_minor"];
    v.as_i64()
        .or_else(|| {
            let v = v.as_str()?;
            (!v.is_empty() && v.len() <= 13 && v.bytes().all(|n| n.is_ascii_digit()))
                .then(|| v.parse().ok())
                .flatten()
        })
        .filter(|n| (1..=1_000_000_000_000).contains(n))
        .ok_or_else(|| bad("invalid_amount"))
}

fn account_id(body: &Value, key: &str) -> Api<Option<String>> {
    match &body[key] {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) if s.len() == 36 => Uuid::parse_str(s)
            .map(|v| Some(v.to_string()))
            .map_err(|_| bad("invalid_account_id")),
        _ => Err(bad("invalid_account_id")),
    }
}

fn reason(body: &Value) -> Api<&str> {
    body["reason"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 300 && !s.chars().any(char::is_control))
        .ok_or_else(|| bad("reason_required"))
}

fn write_error(e: sqlx::Error) -> ApiError {
    match e.as_database_error().map(|err| err.message()) {
        Some("adjustment_invalid") => bad("adjustment_invalid"),
        Some("adjustment_invalid_decision") => conflict("adjustment_state_changed"),
        Some("adjustment_account_closing") => conflict("adjustment_account_closing"),
        Some("insufficient funds or ledger limit") => conflict("insufficient_funds"),
        _ => e.into(),
    }
}

fn safe_state(v: &Value) -> String {
    json!({"status":v["status"],"kind":v["kind"],"amount_minor":v["amount_minor"],"currency":v["currency"],
        "id":v["id"],"reserved":v["reserved"],"settlement":v["settlement_id"]}).to_string()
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
    apply(tx, &actor.user_id, id, action, body).await
}

async fn apply(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    let mut result_id = id.to_owned();
    let before = if id == "new" {
        None
    } else {
        get(&mut **tx, id).await?
    };
    match (id, action) {
        ("new", "create") => {
            let kind = body["kind"]
                .as_str()
                .filter(|s| matches!(*s, "fund" | "credit" | "debit" | "transfer" | "reserve"))
                .ok_or_else(|| bad("invalid_adjustment_kind"))?;
            let src = account_id(body, "source_id")?.ok_or_else(|| bad("invalid_account_id"))?;
            let dst = account_id(body, "target_id")?;
            if dst.is_some() != matches!(kind, "credit" | "debit" | "transfer")
                || dst.as_deref() == Some(&src)
            {
                return Err(bad("invalid_account_id"));
            }
            result_id = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO control_adjustment_proposals(id,kind,proposer,source_id,target_id,amount_minor,reason) VALUES(?,?,?,?,?,?,?)")
                .bind(&result_id).bind(kind).bind(actor).bind(src).bind(dst).bind(amount(body)?).bind(reason(body)?)
                .execute(&mut **tx).await.map_err(write_error)?;
        }
        (_, "approve" | "reject") => {
            let Some(v) = before.as_ref() else {
                return Ok(None);
            };
            if v["status"] != "pending" {
                return Err(conflict("adjustment_state_changed"));
            }
            if v["proposer"] == actor {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "independent_approval_required",
                ));
            }
            sqlx::query("INSERT INTO control_adjustment_outcomes(id,proposal_id,approver,decision,reason) VALUES(?,?,?,?,?)")
                .bind(Uuid::new_v4().to_string()).bind(id).bind(actor).bind(action).bind(reason(body)?)
                .execute(&mut **tx).await.map_err(write_error)?;
        }
        (_, "release") => {
            let Some(v) = before.as_ref() else {
                return Ok(None);
            };
            if v["kind"] != "reserve" || v["reserved"] != 1 {
                return Err(conflict("adjustment_state_changed"));
            }
            result_id = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO control_adjustment_proposals(id,kind,proposer,release_of,amount_minor,reason)
                 SELECT ?,'release',?,p.id,p.amount_minor,? FROM control_adjustment_proposals p WHERE p.id=?")
                .bind(&result_id).bind(actor).bind(reason(body)?).bind(id)
                .execute(&mut **tx).await.map_err(write_error)?;
        }
        _ => return Ok(None),
    }
    let record = get(&mut **tx, &result_id)
        .await?
        .ok_or_else(|| conflict("adjustment_state_changed"))?;
    Ok(Some(Mutation {
        response: json!({"id":result_id,"record":record}),
        from_state: before.map(|v| safe_state(&v)),
        to_state: Some(safe_state(&record)),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn proposal_queue_approves_reserve_and_releases_to_same_account() {
        let path =
            std::env::temp_dir().join(format!("velora-adjustments-{}.sqlite3", Uuid::new_v4()));
        let db = crate::core::open(&path).await.unwrap();
        let a = crate::core::register(&db, "creator", "$argon2id$fixture", &[1; 32])
            .await
            .unwrap();
        let b = crate::core::register(&db, "checker", "$argon2id$fixture", &[2; 32])
            .await
            .unwrap();
        let mut tx = db.begin().await.unwrap();
        let request=apply(&mut tx,&a.user_id,"new","create",&json!({
            "kind":"reserve","source_id":a.account_id,"amount_minor":"91000","reason":"Fixture request"
        })).await.unwrap().unwrap();
        let id = request.response["id"].as_str().unwrap();
        let denied = apply(
            &mut tx,
            &a.user_id,
            id,
            "approve",
            &json!({"reason":"Own request"}),
        )
        .await
        .err()
        .unwrap();
        assert_eq!(denied.0, StatusCode::FORBIDDEN);
        let approved = apply(
            &mut tx,
            &b.user_id,
            id,
            "approve",
            &json!({"reason":"Independent verification"}),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(approved.response["record"]["reserved"], 1);
        let release = apply(
            &mut tx,
            &a.user_id,
            id,
            "release",
            &json!({"reason":"Release approved funds"}),
        )
        .await
        .unwrap()
        .unwrap();
        apply(
            &mut tx,
            &b.user_id,
            release.response["id"].as_str().unwrap(),
            "approve",
            &json!({"reason":"Verified independent release"}),
        )
        .await
        .unwrap()
        .unwrap();
        tx.commit().await.unwrap();
        let list = list(&db, SECTION, "release", 1, "-amount_minor")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(list["total"], 1);
        assert_eq!(list["rows"][0]["kind"], "release");
        assert_eq!(list["rows"][0]["amount_minor"], "91000");
        assert_eq!(
            detail(&db, SECTION, id).await.unwrap().unwrap()["record"]["reserved"],
            0
        );
        let balance: i64 = sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?")
            .bind(a.account_id)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(balance, 100000);
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
