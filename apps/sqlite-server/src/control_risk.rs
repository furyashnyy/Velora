use crate::{Api, bad, conflict, control_access::ControlActor, control_center::Mutation};
use serde_json::{Value, json};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

const PAGE: u32 = 25;
const MONEY_MAX: i64 = 1_000_000_000_000;

struct Resource {
    id: &'static str,
    label: &'static str,
    table: &'static str,
    columns: &'static [(&'static str, &'static str)],
    numeric: &'static [&'static str],
    search: &'static [&'static str],
}

const RESOURCES: &[Resource] = &[
    Resource {
        id: "limits",
        label: "Лимиты",
        table: "control_risk_limits_resource",
        columns: &[
            ("scope", "Область"),
            ("subject", "Субъект"),
            ("operation", "Операция"),
            ("currency", "Валюта"),
            ("max_minor", "Максимум, мин. ед."),
            ("enabled", "Активен"),
        ],
        numeric: &["max_minor"],
        search: &["scope", "subject", "operation", "currency"],
    },
    Resource {
        id: "tariffs",
        label: "Тарифы и комиссии",
        table: "control_risk_tariffs_resource",
        columns: &[
            ("currency", "Валюта"),
            ("scope", "Уровень"),
            ("merchant", "Мерчант"),
            ("merchant_id", "ID мерчанта"),
            ("card_bps", "VelCard, б. п."),
            ("qr_free_minor", "QR без комиссии до"),
            ("qr_one_minor", "QR 1% до"),
            ("qr_two_minor", "QR 2% до"),
            ("version", "Версия"),
            ("used_by_checkout", "Используется в кассе"),
        ],
        numeric: &["qr_free_minor", "qr_one_minor", "qr_two_minor"],
        search: &["currency", "merchant", "merchant_id", "scope"],
    },
    Resource {
        id: "treasury",
        label: "Казначейство",
        table: "control_risk_treasury_resource",
        columns: &[
            ("bank_name", "Банк"),
            ("currency", "Валюта"),
            ("central_bank", "Центральный банк"),
            ("reserve_minor", "Резерв"),
            ("reserve_liability_minor", "Обязательство по резерву"),
            ("deposit_minor", "Вклады"),
            ("equity_minor", "Капитал"),
            (
                "indicative_requirement_minor",
                "Расчётное требование к резерву",
            ),
            ("meets_indicative_requirement", "Соответствие требованию"),
            ("reconciled", "Резерв совпадает с обязательством"),
        ],
        numeric: &[
            "reserve_minor",
            "reserve_liability_minor",
            "deposit_minor",
            "equity_minor",
            "indicative_requirement_minor",
        ],
        search: &["bank_name", "bank", "central_bank", "currency"],
    },
    Resource {
        id: "antifraud",
        label: "Антифрод",
        table: "control_risk_fraud_resource",
        columns: &[
            ("kind", "Тип"),
            ("rule", "Правило"),
            ("status", "Статус"),
            ("threshold", "Порог"),
            ("payment_id", "Платёж"),
            ("score", "Риск, из 100"),
            ("amount_minor", "Сумма, мин. ед."),
            ("created_at", "Время UTC"),
        ],
        numeric: &["amount_minor"],
        search: &["rule", "kind", "status", "payment_id"],
    },
];

fn field(key: &str, label: &str, ty: &str, req: bool) -> Value {
    json!({"key":key,"label":label,"type":ty,"required":req})
}

fn action(id: &str, label: &str, fields: Vec<Value>) -> Value {
    json!({"id":id,"label":label,"fields":fields})
}

fn create_limit() -> Value {
    action(
        "create",
        "Добавить лимит",
        vec![
            field(
                "scope",
                "Область: global, user, bank, card, merchant, terminal, network",
                "text",
                true,
            ),
            field(
                "subject",
                "Идентификатор субъекта; для global: *, для network: card или fast_pay",
                "text",
                true,
            ),
            field(
                "operation",
                "Операция: authorization или transfer",
                "text",
                true,
            ),
            field(
                "currency",
                "Код виртуальной валюты, например SIM:VLR",
                "text",
                true,
            ),
            field(
                "max_minor",
                "Максимум за операцию, в минимальных единицах валюты",
                "number",
                true,
            ),
        ],
    )
}

fn tariff_fields() -> Vec<Value> {
    vec![
        field(
            "card_bps",
            "Комиссия VelCard, от 200 до 400 б. п.",
            "number",
            true,
        ),
        field(
            "qr_free_minor",
            "Velora Fast Pay без комиссии до, мин. ед.",
            "number",
            true,
        ),
        field(
            "qr_one_minor",
            "Velora Fast Pay 1% до, мин. ед.",
            "number",
            true,
        ),
        field(
            "qr_two_minor",
            "Velora Fast Pay 2% до, мин. ед.; выше 5%",
            "number",
            true,
        ),
    ]
}

fn create_tariff() -> Value {
    let mut fields = tariff_fields();
    fields.insert(0, field("merchant_id", "ID мерчанта", "text", true));
    action("create", "Добавить индивидуальный тариф", fields)
}

pub(crate) fn sections() -> Vec<Value> {
    RESOURCES.iter().map(|r| {
        let ops=match r.id {"limits"=>vec![create_limit()],"tariffs"=>vec![create_tariff()],_=>vec![]};
        json!({"id":r.id,"label":r.label,"group":"economy","columns":r.columns.iter()
               .map(|(key,label)|json!({"key":key,"label":label})).collect::<Vec<_>>(),"actions":ops})
    }).collect()
}

fn resource(id: &str) -> Option<&'static Resource> {
    RESOURCES.iter().find(|r| r.id == id)
}

fn projection(r: &Resource) -> String {
    std::iter::once("id")
        .chain(r.columns.iter().map(|(name, _)| *name))
        .map(|name| format!("'{name}',{name}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn like(q: &str) -> String {
    let escaped = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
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
    let Some(r) = resource(section) else {
        return Ok(None);
    };
    let desc = sort.starts_with('-');
    let key = sort.strip_prefix('-').unwrap_or(sort);
    let key = r
        .columns
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(k, _)| *k)
        .unwrap_or("id");
    let order = if r.numeric.contains(&key) {
        format!("CAST({key} AS INTEGER)")
    } else {
        key.to_owned()
    };
    let dir = if desc { "DESC" } else { "ASC" };
    let filter = std::iter::once("id")
        .chain(r.search.iter().copied())
        .map(|s| format!("coalesce({s},'') LIKE ?1 ESCAPE '\\'"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let q = like(q);
    let page = page.max(1);
    let mut tx = db.begin().await?;
    let count: i64 =
        sqlx::query_scalar(&format!("SELECT count(*) FROM {} WHERE {filter}", r.table))
            .bind(&q)
            .fetch_one(&mut *tx)
            .await?;
    let sql = format!(
        "SELECT json_object({}) FROM {} WHERE {filter} ORDER BY {order} {dir},id LIMIT ?2 OFFSET ?3",
        projection(r),
        r.table
    );
    let rows = sqlx::query_scalar::<_, String>(&sql)
        .bind(&q)
        .bind(i64::from(PAGE))
        .bind(i64::from(page - 1) * i64::from(PAGE))
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(decode)
        .collect::<Result<Vec<_>, _>>()?;
    tx.commit().await?;
    Ok(Some(
        json!({"rows":rows,"total":count,"page":page,"page_size":PAGE}),
    ))
}

async fn get(
    tx: &mut sqlx::SqliteConnection,
    r: &Resource,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let sql = format!(
        "SELECT json_object({}) FROM {} WHERE id=?",
        projection(r),
        r.table
    );
    sqlx::query_scalar::<_, String>(&sql)
        .bind(id)
        .fetch_optional(tx)
        .await?
        .map(decode)
        .transpose()
}

fn record_actions(section: &str, id: &str, v: &Value) -> Vec<Value> {
    match section {
        "limits" => {
            let switch = if v["enabled"] == 1 {
                action("disable", "Отключить", vec![])
            } else {
                action("enable", "Включить", vec![])
            };
            vec![
                action(
                    "update",
                    "Изменить сумму",
                    vec![field("max_minor", "Сумма, мин. ед.", "number", true)],
                ),
                switch,
            ]
        }
        "tariffs" => {
            let mut fields = tariff_fields();
            fields.push(field(
                "expected_version",
                "Текущая версия тарифа",
                "number",
                true,
            ));
            let mut actions = vec![action(
                "update",
                "Изменить тариф для новых авторизаций",
                fields,
            )];
            if v["scope"] == "merchant" {
                actions.push(if v["used_by_checkout"] == 1 {
                    action("disable", "Отключить и вернуться к общему тарифу", vec![])
                } else {
                    action("enable", "Включить индивидуальный тариф", vec![])
                });
            }
            actions
        }
        "antifraud" if v["kind"] == "rule" => {
            let switch = if v["status"] == "enabled" {
                action("disable", "Отключить", vec![])
            } else {
                action("enable", "Включить", vec![])
            };
            vec![
                action(
                    "update",
                    "Изменить порог",
                    vec![field(
                        "threshold",
                        if id == "authorization-velocity" {
                            "Число авторизаций за 10 минут по пользователю"
                        } else {
                            "Сумма авторизации VLR, мин. ед."
                        },
                        "number",
                        true,
                    )],
                ),
                switch,
            ]
        }
        "antifraud" if v["status"] == "open" => vec![
            action("clear", "Закрыть: отклонение не подтвердилось", vec![]),
            action("confirm", "Закрыть: отклонение подтверждено", vec![]),
        ],
        _ => vec![],
    }
}

pub(crate) async fn detail(
    db: &SqlitePool,
    section: &str,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(r) = resource(section) else {
        return Ok(None);
    };
    let mut conn = db.acquire().await?;
    Ok(get(&mut conn, r, id).await?.map(|record| {
        let actions = record_actions(section, id, &record);
        json!({"record":record,"actions":actions})
    }))
}

fn input(body: &Value, key: &str, max: usize) -> Api<String> {
    body[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= max && s.trim() == *s)
        .map(str::to_owned)
        .ok_or_else(|| bad("invalid_control_field"))
}

fn bounded(body: &Value, key: &str, min: i64, max: i64) -> Api<i64> {
    let v = &body[key];
    v.as_i64()
        .or_else(|| {
            let s = v.as_str()?;
            (!s.is_empty() && s.len() <= 13 && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse::<i64>().ok())
                .flatten()
        })
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| bad("invalid_control_number"))
}

pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    _actor: &ControlActor,
    section: &str,
    id: &str,
    verb: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    apply_mutation(tx, section, id, verb, body).await
}

async fn apply_mutation(
    tx: &mut Transaction<'_, Sqlite>,
    section: &str,
    id: &str,
    verb: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    let Some(r) = resource(section) else {
        return Ok(None);
    };
    let is_create = matches!(section, "limits" | "tariffs") && id == "new" && verb == "create";
    let before = if is_create {
        None
    } else {
        get(&mut **tx, r, id).await?
    };
    if !is_create
        && !before.as_ref().is_some_and(|record| {
            record_actions(section, id, record)
                .iter()
                .any(|a| a["id"] == verb)
        })
    {
        return Ok(None);
    }
    let mut result_id = id.to_owned();
    match (section, verb) {
        ("limits", "create") => {
            let scope = input(body, "scope", 10)?;
            let subject = input(body, "subject", 128)?;
            let op = input(body, "operation", 16)?;
            let currency = input(body, "currency", 7)?;
            if (op != "authorization" && op != "transfer")
                || (op == "authorization" && currency != "SIM:VLR")
            {
                return Err(bad("unsupported_limit_scope"));
            }
            if op == "transfer" && !matches!(scope.as_str(), "global" | "user" | "bank") {
                return Err(bad("unsupported_limit_scope"));
            }
            let subject_query = match scope.as_str() {
                "global" if subject == "*" => None,
                "user" => {
                    Some("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)")
                }
                "bank" => Some(
                    "SELECT EXISTS(SELECT 1 FROM institutions WHERE id=? AND kind='commercial_bank')",
                ),
                "card" => Some(
                    "SELECT EXISTS(SELECT 1 FROM virtual_cards WHERE id=? AND currency='SIM:VLR')",
                ),
                "merchant" => Some("SELECT EXISTS(SELECT 1 FROM merchants WHERE id=?)"),
                "terminal" => Some("SELECT EXISTS(SELECT 1 FROM payment_terminals WHERE id=?)"),
                "network" if matches!(subject.as_str(), "card" | "fast_pay") => None,
                _ => return Err(bad("unsupported_limit_scope")),
            };
            let currency_exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM currencies WHERE code=?)")
                    .bind(&currency)
                    .fetch_one(&mut **tx)
                    .await?;
            if !currency_exists {
                return Err(bad("unknown_currency"));
            }
            if let Some(sql) = subject_query {
                let found: bool = sqlx::query_scalar(sql)
                    .bind(&subject)
                    .fetch_one(&mut **tx)
                    .await?;
                if !found {
                    return Err(bad("unknown_limit_subject"));
                }
            }
            let n = bounded(body, "max_minor", 1, MONEY_MAX)?;
            result_id = Uuid::new_v4().to_string();
            let changed=sqlx::query("INSERT INTO control_financial_limits VALUES(?,?,?,?,?,?,1) ON CONFLICT(scope,subject,operation,currency) DO NOTHING")
                .bind(&result_id).bind(scope).bind(subject).bind(op).bind(currency).bind(n).execute(&mut **tx).await?;
            if changed.rows_affected() != 1 {
                return Err(conflict("limit_exists"));
            }
        }
        ("limits", "update") => {
            let n = bounded(body, "max_minor", 1, MONEY_MAX)?;
            sqlx::query("UPDATE control_financial_limits SET max_minor=? WHERE id=?")
                .bind(n)
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        ("limits", "enable" | "disable") => {
            sqlx::query("UPDATE control_financial_limits SET enabled=? WHERE id=?")
                .bind(verb == "enable")
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        ("tariffs", "update" | "create") => {
            let card = bounded(body, "card_bps", 200, 400)?;
            let qr0 = bounded(body, "qr_free_minor", 0, MONEY_MAX)?;
            let qr1 = bounded(body, "qr_one_minor", 1, MONEY_MAX)?;
            let qr2 = bounded(body, "qr_two_minor", 2, MONEY_MAX)?;
            if !(qr0 < qr1 && qr1 < qr2) {
                return Err(bad("tariff_threshold_order"));
            }
            let changed = if verb == "create" {
                let merchant = input(body, "merchant_id", 128)?;
                let valid: bool =
                    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM merchants WHERE id=?)")
                        .bind(&merchant)
                        .fetch_one(&mut **tx)
                        .await?;
                if !valid {
                    return Err(bad("unknown_tariff_merchant"));
                }
                result_id = format!("merchant:{merchant}");
                sqlx::query("INSERT INTO control_merchant_payment_tariffs(merchant_id,card_bps,qr_free_minor,qr_one_minor,qr_two_minor) VALUES(?,?,?,?,?) ON CONFLICT(merchant_id) DO NOTHING")
                    .bind(merchant).bind(card).bind(qr0).bind(qr1).bind(qr2).execute(&mut **tx).await?
            } else {
                let version = bounded(body, "expected_version", 1, 999_999_999)?;
                let (sql, key) = if let Some(merchant) = id.strip_prefix("merchant:") {
                    (
                        "UPDATE control_merchant_payment_tariffs SET card_bps=?,qr_free_minor=?,qr_one_minor=?,qr_two_minor=?,version=version+1 WHERE merchant_id=? AND version=?",
                        merchant,
                    )
                } else {
                    (
                        "UPDATE payment_tariffs SET card_bps=?,qr_free_minor=?,qr_one_minor=?,qr_two_minor=?,version=version+1 WHERE currency=? AND version=?",
                        id,
                    )
                };
                sqlx::query(sql)
                    .bind(card)
                    .bind(qr0)
                    .bind(qr1)
                    .bind(qr2)
                    .bind(key)
                    .bind(version)
                    .execute(&mut **tx)
                    .await?
            };
            if changed.rows_affected() != 1 {
                return Err(conflict(if verb == "create" {
                    "merchant_tariff_exists"
                } else {
                    "tariff_changed"
                }));
            }
        }
        ("tariffs", "enable" | "disable") => {
            let merchant = id
                .strip_prefix("merchant:")
                .ok_or_else(|| bad("invalid_control_field"))?;
            let changed=sqlx::query("UPDATE control_merchant_payment_tariffs SET enabled=?,version=version+1 WHERE merchant_id=? AND version<1000000000")
                .bind(verb=="enable").bind(merchant).execute(&mut **tx).await?;
            if changed.rows_affected() != 1 {
                return Err(conflict("tariff_changed"));
            }
        }
        ("antifraud", "update") => {
            let n = bounded(
                body,
                "threshold",
                1,
                if id == "authorization-velocity" {
                    1000
                } else {
                    MONEY_MAX
                },
            )?;
            sqlx::query("UPDATE control_fraud_rules SET threshold=? WHERE id=?")
                .bind(n)
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        ("antifraud", "enable" | "disable") => {
            sqlx::query("UPDATE control_fraud_rules SET enabled=? WHERE id=?")
                .bind(verb == "enable")
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        ("antifraud", "clear" | "confirm") => {
            let changed=sqlx::query("INSERT INTO control_fraud_resolutions(alert_id,outcome) VALUES(?,?) ON CONFLICT(alert_id) DO NOTHING")
                .bind(id).bind(if verb=="clear" {"cleared"} else {"confirmed"}).execute(&mut **tx).await?;
            if changed.rows_affected() != 1 {
                return Err(conflict("risk_alert_closed"));
            }
        }
        _ => return Ok(None),
    };
    let after = get(&mut **tx, r, &result_id)
        .await?
        .ok_or_else(|| conflict("control_record_changed"))?;
    Ok(Some(Mutation {
        response: json!({"id":result_id,"record":after}),
        from_state: before.map(|v| v.to_string()),
        to_state: Some(after.to_string()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn catalog_mutates_and_lists_exact_string_amounts_and_enforces_tariff_version() {
        let path = std::env::temp_dir().join(format!("velora-risk-{}.sqlite3", Uuid::new_v4()));
        let db = crate::core::open(&path).await.unwrap();
        let limit = {
            let mut tx = db.begin().await.unwrap();
            let out=apply_mutation(&mut tx,"limits","new","create",&json!({
                "scope":"global","subject":"*","operation":"authorization","currency":"SIM:VLR","max_minor":"1000000000000"
            })).await.unwrap().unwrap();
            assert!(out.from_state.is_none());
            tx.commit().await.unwrap();
            out.response["id"].as_str().unwrap().to_string()
        };
        let row = detail(&db, "limits", &limit).await.unwrap().unwrap();
        assert_eq!(row["record"]["max_minor"], "1000000000000");
        assert_eq!(row["actions"][1]["id"], "disable");
        assert_eq!(
            list(&db, "limits", "auth", 1, "-max_minor")
                .await
                .unwrap()
                .unwrap()["total"],
            1
        );
        assert_eq!(
            list(&db, "limits", "%", 1, "id").await.unwrap().unwrap()["total"],
            0
        );
        let mut tx = db.begin().await.unwrap();
        let body = json!({"card_bps":250,"qr_free_minor":0,"qr_one_minor":1,"qr_two_minor":2,"expected_version":1});
        let out = apply_mutation(&mut tx, "tariffs", "SIM:VLR", "update", &body)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(out.response["record"]["version"], 2);
        let err = apply_mutation(&mut tx, "tariffs", "SIM:VLR", "update", &body)
            .await
            .err()
            .expect("stale tariff edit must be rejected");
        assert_eq!(err.1, "tariff_changed");
        tx.commit().await.unwrap();
        assert_eq!(
            detail(&db, "tariffs", "SIM:VLR").await.unwrap().unwrap()["record"]["card_bps"],
            250
        );
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
