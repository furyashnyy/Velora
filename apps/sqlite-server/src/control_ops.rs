//! Read models and transactional actions for the console's operational domains.
//! The caller owns authority, fresh MFA, transaction commit, audit and idempotency.
use super::*;
use crate::{control_access::ControlActor, control_center::Mutation};
use sqlx::Row;

type Column = (&'static str, &'static str);
struct Spec {
    id: &'static str,
    label: &'static str,
    group: &'static str,
    columns: &'static [Column],
    query: &'static str,
    order: &'static str,
}
const PAGE: u32 = 25;
// Queries are code-owned constants; only search text, primary keys and limits are bound
// values. Sort fields must match the public column whitelist.
const SPECS: &[Spec] = &[
    Spec {
        id: "merchants",
        label: "Мерчанты",
        group: "participants",
        order: "created_at",
        columns: &[
            ("name", "Организация"),
            ("owner", "Владелец"),
            ("status", "Приём платежей"),
            ("terminals", "Кассы"),
            ("balance_minor", "Баланс, мин. ед."),
            ("currency", "Валюта"),
            ("created_at", "Регистрация"),
        ],
        query: "SELECT m.id,c.name,u.username AS owner,CASE WHEN r.merchant_id IS NULL THEN 'active' ELSE 'paused' END AS status,(SELECT count(*) FROM payment_terminals t WHERE t.merchant_id=m.id) AS terminals,CAST(a.balance AS TEXT) AS balance_minor,a.currency,m.created_at,m.company_id,m.tariff_version,CAST(m.fee AS TEXT) AS fee_minor FROM merchants m JOIN companies c ON c.id=m.company_id JOIN users u ON u.id=c.founder JOIN account_balances a ON a.id=c.account_id LEFT JOIN control_merchant_restrictions r ON r.merchant_id=m.id",
    },
    Spec {
        id: "acquiring",
        label: "Эквайринг",
        group: "payments",
        order: "name",
        columns: &[
            ("name", "Организация"),
            ("authorization", "Предавторизация"),
            ("authorization_minor", "Сумма, мин. ед."),
            ("version", "Версия"),
            ("updated_at", "Обновлено"),
        ],
        query: "SELECT m.id,c.name,CASE WHEN s.enabled=0 THEN 'disabled' ELSE 'enabled' END AS authorization,CAST(s.amount_minor AS TEXT) AS authorization_minor,s.version,s.updated_at FROM merchants m JOIN companies c ON c.id=m.company_id LEFT JOIN merchant_authorization_settings s ON s.merchant_id=m.id",
    },
    Spec {
        id: "web-pos",
        label: "Web POS",
        group: "payments",
        order: "created_at",
        columns: &[
            ("name", "Терминал"),
            ("merchant", "Мерчант"),
            ("live_keys", "Действующие ключи"),
            ("live_sessions", "Сессии"),
            ("created_at", "Регистрация"),
        ],
        query: "SELECT t.id,t.name,c.name AS merchant,(SELECT count(*) FROM terminal_credentials k WHERE k.terminal_id=t.id AND k.revoked_at IS NULL AND k.expires_at>unixepoch()) AS live_keys,(SELECT count(*) FROM terminal_web_sessions s JOIN terminal_credentials k ON k.id=s.credential_id WHERE k.terminal_id=t.id AND k.revoked_at IS NULL AND k.expires_at>unixepoch() AND s.expires_at>unixepoch()) AS live_sessions,t.created_at,t.merchant_id FROM payment_terminals t JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id",
    },
    Spec {
        id: "pos-credentials",
        label: "Ключи Web POS",
        group: "payments",
        order: "issued_at",
        columns: &[
            ("terminal", "Терминал"),
            ("status", "Статус"),
            ("sessions", "Сессии"),
            ("issued_at", "Выпущен"),
            ("expires_at", "Истекает"),
        ],
        query: "SELECT k.id,t.name AS terminal,CASE WHEN k.revoked_at IS NOT NULL THEN 'revoked' WHEN k.expires_at<=unixepoch() THEN 'expired' ELSE 'active' END AS status,(SELECT count(*) FROM terminal_web_sessions s WHERE s.credential_id=k.id AND s.expires_at>unixepoch() AND k.revoked_at IS NULL AND k.expires_at>unixepoch()) AS sessions,k.issued_at,k.expires_at,k.revoked_at,k.terminal_id FROM terminal_credentials k JOIN payment_terminals t ON t.id=k.terminal_id",
    },
    Spec {
        id: "support",
        label: "Поддержка",
        group: "operations",
        order: "updated_at",
        columns: &[
            ("subject", "Тема"),
            ("owner", "Пользователь"),
            ("assignee", "Сотрудник"),
            ("priority", "Приоритет"),
            ("status", "Статус"),
            ("updated_at", "Обновлено"),
        ],
        query: "SELECT t.id,t.subject,o.username AS owner,a.username AS assignee,COALESCE(p.priority,'normal') AS priority,t.status,t.updated_at,t.created_at,t.owner_id,t.agent_id FROM support_tickets t JOIN users o ON o.id=t.owner_id LEFT JOIN users a ON a.id=t.agent_id LEFT JOIN control_support_priorities p ON p.ticket_id=t.id",
    },
    Spec {
        id: "notifications",
        label: "Уведомления",
        group: "operations",
        order: "day",
        columns: &[
            ("day", "День, UTC"),
            ("category", "Категория"),
            ("events", "Внутренние события"),
            ("read_count", "Прочитано"),
        ],
        query: "SELECT date(i.created_at,'unixepoch')||':'||i.category AS id,date(i.created_at,'unixepoch') AS day,i.category,count(*) AS events,count(r.read_at) AS read_count FROM inbox_events i LEFT JOIN inbox_read r ON r.recipient=i.recipient AND r.event_id=i.event_id WHERE i.created_at>=unixepoch()-2592000 GROUP BY day,i.category",
    },
    Spec {
        id: "mobile-banking",
        label: "Мобильный банкинг",
        group: "operations",
        order: "id",
        columns: &[
            ("mode", "Режим Mini App"),
            ("active_sessions", "Сессии"),
            ("updated_at", "Обновлено"),
        ],
        query: "SELECT 'telegram' AS id,CASE WHEN f.enabled=1 THEN 'read_only' ELSE 'enabled_by_environment' END AS mode,(SELECT count(*) FROM mini_bank_sessions m JOIN sessions s ON s.token_hash=m.token_hash WHERE s.expires_at>unixepoch()) AS active_sessions,f.updated_at FROM (SELECT 1) LEFT JOIN control_runtime_flags f ON f.name='mini_full_bank_paused'",
    },
    Spec {
        id: "reports",
        label: "Отчётность",
        group: "operations",
        order: "day",
        columns: &[
            ("day", "День списания, UTC"),
            ("currency", "Валюта"),
            ("captures", "Списания"),
            ("gross_minor", "Оборот, мин. ед."),
            ("fees_minor", "Комиссии, мин. ед."),
        ],
        query: "SELECT date(e.created_at,'unixepoch') AS id,date(e.created_at,'unixepoch') AS day,'SIM:VLR' AS currency,count(*) AS captures,CAST(sum(a.captured_amount) AS TEXT) AS gross_minor,CAST(sum(a.fee_minor) AS TEXT) AS fees_minor FROM payment_actions e JOIN payment_actuals a ON a.id=e.payment_id WHERE e.action='captured' AND e.created_at>=unixepoch()-31622400 GROUP BY day",
    },
    Spec {
        id: "api-keys",
        label: "Ключи API",
        group: "operations",
        order: "created_at",
        columns: &[
            ("label", "Название"),
            ("owner", "Владелец"),
            ("scope", "Разрешение"),
            ("status", "Статус"),
            ("created_at", "Создан"),
            ("expires_at", "Истекает"),
        ],
        query: "SELECT k.id,k.label,u.username AS owner,k.scope,CASE WHEN k.revoked_at IS NOT NULL THEN 'revoked' WHEN k.expires_at<=unixepoch() THEN 'expired' ELSE 'active' END AS status,k.created_at,k.expires_at,k.revoked_at FROM developer_keys k JOIN users u ON u.id=k.user_id",
    },
    Spec {
        id: "webhooks",
        label: "Webhooks",
        group: "operations",
        order: "created_at",
        columns: &[
            ("kind", "Событие"),
            ("terminal_id", "Терминал"),
            ("status", "Статус"),
            ("attempts", "Попытки"),
            ("created_at", "Создано"),
            ("next_attempt_at", "Следующая попытка"),
        ],
        query: "SELECT e.id,json_extract(e.payload,'$.type') AS kind,e.terminal_id,CASE WHEN e.delivered_at IS NOT NULL THEN 'delivered' WHEN e.lease_until>unixepoch() THEN 'delivering' WHEN e.attempts>=12 THEN 'exhausted' WHEN t.version IS NULL THEN 'target_inactive' WHEN e.attempts>0 AND e.next_attempt_at>unixepoch() THEN 'retry' WHEN e.attempts>0 THEN 'queued' ELSE 'pending' END AS status,e.attempts,e.created_at,e.next_attempt_at,e.delivered_at FROM pay_webhook_events e LEFT JOIN pay_webhook_targets t ON t.terminal_id=e.terminal_id AND t.version=e.version",
    },
    Spec {
        id: "monitoring",
        label: "Мониторинг",
        group: "operations",
        order: "id",
        columns: &[
            ("id", "Задача"),
            ("failures", "Сбоев подряд"),
            ("last_success_at", "Последний успех"),
            ("last_count", "Объектов"),
            ("next_run_at", "Следующий запуск"),
        ],
        query: "SELECT name AS id,failures,last_success_at,last_count,next_run_at,last_attempt_at,last_error,period_seconds FROM maintenance_schedules",
    },
    Spec {
        id: "incidents",
        label: "Инциденты",
        group: "operations",
        order: "updated_at",
        columns: &[
            ("title", "Инцидент"),
            ("service", "Сервис"),
            ("severity", "Серьёзность"),
            ("state", "Состояние"),
            ("updated_at", "Обновлено"),
        ],
        query: "SELECT i.id,i.title,i.service,i.severity,i.state,i.details,u.username AS author,i.created_at,i.updated_at,i.resolved_at FROM control_incidents i JOIN users u ON u.id=i.created_by",
    },
    Spec {
        id: "simulator",
        label: "Симулятор",
        group: "control",
        order: "id",
        columns: &[
            ("name", "Валюта симуляции"),
            ("id", "Код"),
            ("decimals", "Точность"),
            ("institution_count", "Институтов"),
        ],
        query: "SELECT c.code AS id,c.name,c.decimals,(SELECT count(*) FROM institutions i WHERE i.currency=c.code) AS institution_count FROM currencies c",
    },
    Spec {
        id: "settings",
        label: "Конфигурация",
        group: "control",
        order: "id",
        columns: &[("id", "Параметр"), ("value", "Установленное значение")],
        query: "SELECT key AS id,CAST(value AS TEXT) AS value FROM settings",
    },
];

fn current(section: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.id == section)
}
fn field(key: &str, label: &str) -> Value {
    json!({"key":key,"label":label,"type":"text","required":true})
}
fn operation(id: &str, label: &str, fields: Vec<Value>) -> Value {
    json!({"id":id,"label":label,"fields":fields})
}
fn create_incident() -> Value {
    operation(
        "register",
        "Зарегистрировать инцидент",
        vec![
            field("title", "Заголовок"),
            field("service", "Затронутый сервис"),
            field("severity", "Серьёзность: minor, major или critical"),
            field("details", "Описание"),
        ],
    )
}
pub(crate) fn sections() -> Vec<Value> {
    SPECS.iter().map(|spec| {
        let mut v = json!({
            "id":spec.id,"label":spec.label,"group":spec.group,
            "columns":spec.columns.iter().map(|(key,label)|json!({"key":key,"label":label})).collect::<Vec<_>>(),
        });
        if spec.id == "incidents" {
            v["actions"] = json!([create_incident()]);
        }
        v
    }).collect()
}
fn sort_clause(spec: &Spec, requested: &str) -> String {
    let (key, direction) = if let Some(key) = requested.strip_prefix('-') {
        (key, "DESC")
    } else if let Some((key, dir)) = requested.split_once(':') {
        (key, if dir == "asc" { "ASC" } else { "DESC" })
    } else {
        (requested, "ASC")
    };
    match spec.columns.iter().find(|(column, _)| *column == key) {
        Some((column, _)) if column.ends_with("_minor") || *column == "value" => {
            format!("CAST(r.\"{column}\" AS INTEGER) {direction} NULLS LAST,r.id ASC")
        }
        Some((column, _)) => format!("r.\"{column}\" {direction} NULLS LAST,r.id ASC"),
        None => format!("r.\"{}\" DESC NULLS LAST,r.id ASC", spec.order),
    }
}
fn projection(row: &sqlx::sqlite::SqliteRow) -> Result<Value, sqlx::Error> {
    use sqlx::{Column, TypeInfo, ValueRef};
    let mut record = serde_json::Map::new();
    for (i, column) in row.columns().iter().enumerate() {
        let raw = row.try_get_raw(i)?;
        let value = if raw.is_null() {
            Value::Null
        } else {
            match raw.type_info().name() {
                "INTEGER" => json!(row.try_get::<i64, _>(i)?),
                "TEXT" => json!(row.try_get::<String, _>(i)?),
                _ => {
                    return Err(sqlx::Error::Protocol(format!(
                        "Unsupported control projection at {}",
                        column.name()
                    )));
                }
            }
        };
        record.insert(column.name().to_owned(), value);
    }
    Ok(Value::Object(record))
}
// SQLite's NOCASE only folds ASCII; a bound bracket pattern also handles Russian
// names and preserves literal wildcard characters in any search.
fn search_pattern(input: &str) -> String {
    let mut pattern = String::from("*");
    for c in input.trim().chars().take(100) {
        match c {
            '*' | '?' | '[' | ']' => {
                pattern.push('[');
                pattern.push(c);
                pattern.push(']');
            }
            _ => {
                let lower: Vec<_> = c.to_lowercase().collect();
                let upper: Vec<_> = c.to_uppercase().collect();
                if let ([lower], [upper]) = (&lower[..], &upper[..]) {
                    if lower != upper {
                        pattern.extend(['[', *lower, *upper, ']']);
                        continue;
                    }
                }
                pattern.push(c);
            }
        }
    }
    pattern.push('*');
    pattern
}
pub(crate) async fn list(
    db: &SqlitePool,
    section: &str,
    q: &str,
    page: u32,
    sort: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(spec) = current(section) else {
        return Ok(None);
    };
    let page = page.max(1);
    let q = search_pattern(q);
    let mut tx = db.begin().await?;
    let predicate = spec
        .columns
        .iter()
        .filter(|(k, _)| *k != "id")
        .map(|(k, _)| format!(" OR CAST(r.\"{k}\" AS TEXT) GLOB ?1"))
        .collect::<String>();
    let filtered = format!(
        "FROM ({}) r WHERE ?1='**' OR r.id GLOB ?1{}",
        spec.query, predicate
    );
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {filtered}"))
        .bind(&q)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query(&format!(
        "SELECT r.* {filtered} ORDER BY {} LIMIT ?2 OFFSET ?3",
        sort_clause(spec, sort)
    ))
    .bind(&q)
    .bind(i64::from(PAGE))
    .bind(i64::from(page - 1) * i64::from(PAGE))
    .fetch_all(&mut *tx)
    .await?;
    let rows = rows.iter().map(projection).collect::<Result<Vec<_>, _>>()?;
    tx.commit().await?;
    Ok(Some(
        json!({"rows":rows,"total":total,"page":page,"page_size":PAGE}),
    ))
}
pub(crate) async fn detail(
    db: &SqlitePool,
    section: &str,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(spec) = current(section) else {
        return Ok(None);
    };
    let mut tx = db.begin().await?;
    let Some(row) = sqlx::query(&format!("SELECT r.* FROM ({}) r WHERE r.id=?", spec.query))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(None);
    };
    let mut record = projection(&row)?;
    let actions = match section {
        "api-keys" | "pos-credentials" if record["status"] == "active" => {
            vec![operation("revoke", "Отозвать ключ", vec![])]
        }
        "merchants" if record["status"] == "active" => {
            vec![operation("pause", "Приостановить новые платежи", vec![])]
        }
        "merchants" => vec![operation("resume", "Возобновить приём платежей", vec![])],
        "support" => {
            let transcript=sqlx::query("SELECT m.id,u.username AS sender,m.sender_kind,m.body,m.created_at FROM support_messages m JOIN users u ON u.id=m.sender WHERE m.ticket=? ORDER BY m.created_at,m.id LIMIT 200")
                .bind(id).fetch_all(&mut *tx).await?;
            record["messages"] = json!(
                transcript
                    .iter()
                    .map(projection)
                    .collect::<Result<Vec<_>, _>>()?
            );
            let notes=sqlx::query("SELECT n.id,u.username AS author,n.note,n.created_at FROM control_support_notes n JOIN users u ON u.id=n.author_id WHERE n.ticket_id=? ORDER BY n.created_at DESC,n.id LIMIT 50")
                .bind(id).fetch_all(&mut *tx).await?;
            record["internal_notes"] = json!(
                notes
                    .iter()
                    .map(projection)
                    .collect::<Result<Vec<_>, _>>()?
            );
            if record["status"] == "open" {
                let mut actions = vec![
                    operation(
                        "assign",
                        "Назначить сотрудника",
                        vec![field("agent", "Логин сотрудника поддержки")],
                    ),
                    operation(
                        "priority",
                        "Изменить приоритет",
                        vec![field("priority", "Приоритет: low, normal, high или urgent")],
                    ),
                    operation(
                        "note",
                        "Добавить внутренний комментарий",
                        vec![field("note", "Не виден пользователю")],
                    ),
                    operation("close", "Закрыть обращение", vec![]),
                ];
                if record["agent_id"].is_string() {
                    actions.push(operation("unassign", "Снять назначение", vec![]));
                }
                actions
            } else {
                Vec::new()
            }
        }
        "webhooks" if record["status"] == "retry" => {
            vec![operation("retry", "Повторить доставку", vec![])]
        }
        "mobile-banking" if record["mode"] == "read_only" => vec![operation(
            "resume",
            "Возобновить банковские функции",
            vec![],
        )],
        "mobile-banking" => vec![operation("pause", "Оставить только просмотр", vec![])],
        "incidents" if record["state"] == "open" => vec![
            operation("investigate", "Начать расследование", vec![]),
            operation("resolve", "Завершить инцидент", vec![]),
        ],
        "incidents" if record["state"] == "investigating" => {
            vec![operation("resolve", "Завершить инцидент", vec![])]
        }
        "web-pos" => {
            let keys=sqlx::query("SELECT id,issued_at,expires_at,revoked_at FROM terminal_credentials WHERE terminal_id=? ORDER BY issued_at DESC,id LIMIT 25")
                .bind(id).fetch_all(&mut *tx).await?;
            record["credentials"] =
                json!(keys.iter().map(projection).collect::<Result<Vec<_>, _>>()?);
            Vec::new()
        }
        "monitoring" => {
            let runs=sqlx::query("SELECT id,started_at,finished_at,outcome,affected,error_class FROM maintenance_runs WHERE name=? ORDER BY finished_at DESC,id LIMIT 25")
                .bind(id).fetch_all(&mut *tx).await?;
            record["latest_runs"] =
                json!(runs.iter().map(projection).collect::<Result<Vec<_>, _>>()?);
            Vec::new()
        }
        _ => Vec::new(),
    };
    tx.commit().await?;
    Ok(Some(json!({"record":record,"actions":actions})))
}

fn text(body: &Value, key: &str, min: usize, max: usize) -> Api<String> {
    let v = body[key]
        .as_str()
        .map(str::trim)
        .ok_or_else(|| bad("invalid_control_field"))?;
    if !(min..=max).contains(&v.chars().count()) || v.chars().any(|c| c.is_control() && c != '\n') {
        return Err(bad("invalid_control_field"));
    }
    Ok(v.to_owned())
}
fn done(result: Value, from: Option<String>, to: &str) -> Option<Mutation> {
    Some(Mutation {
        response: result,
        from_state: from,
        to_state: Some(to.to_owned()),
    })
}
fn changed(n: u64) -> Api<()> {
    if n == 1 {
        Ok(())
    } else {
        Err(conflict("state_changed"))
    }
}
pub(crate) async fn mini_full_bank_allowed(db: &SqlitePool) -> bool {
    sqlx::query_scalar::<_,i64>("SELECT NOT EXISTS(SELECT 1 FROM control_runtime_flags WHERE name='mini_full_bank_paused' AND enabled=1)")
        .fetch_one(db).await.is_ok_and(|ready| ready==1)
}
pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    match (section, action) {
        ("api-keys", "revoke") => {
            changed(sqlx::query("UPDATE developer_keys SET revoked_at=unixepoch() WHERE id=? AND revoked_at IS NULL AND expires_at>unixepoch()")
                .bind(id).execute(&mut **tx).await?.rows_affected())?;
            Ok(done(
                json!({"id":id,"status":"revoked"}),
                Some("active".into()),
                "revoked",
            ))
        }
        ("pos-credentials", "revoke") => {
            changed(sqlx::query("UPDATE terminal_credentials SET revoked_at=unixepoch() WHERE id=? AND revoked_at IS NULL AND expires_at>unixepoch()")
                .bind(id).execute(&mut **tx).await?.rows_affected())?;
            sqlx::query(
                "INSERT INTO terminal_device_events(id,credential_id,action) VALUES(?,?,'revoked')",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(id)
            .execute(&mut **tx)
            .await?;
            let n = sqlx::query("DELETE FROM terminal_web_sessions WHERE credential_id=?")
                .bind(id)
                .execute(&mut **tx)
                .await?
                .rows_affected();
            Ok(done(
                json!({"id":id,"status":"revoked","sessions_terminated":n}),
                Some("active".into()),
                "revoked",
            ))
        }
        ("merchants", "pause" | "resume") => {
            let pause = action == "pause";
            let affected = if pause {
                sqlx::query("INSERT INTO control_merchant_restrictions(merchant_id) SELECT id FROM merchants WHERE id=? ON CONFLICT(merchant_id) DO NOTHING")
                    .bind(id).execute(&mut **tx).await?.rows_affected()
            } else {
                sqlx::query("DELETE FROM control_merchant_restrictions WHERE merchant_id=?")
                    .bind(id)
                    .execute(&mut **tx)
                    .await?
                    .rows_affected()
            };
            changed(affected)?;
            let (before, after) = if pause {
                ("active", "paused")
            } else {
                ("paused", "active")
            };
            Ok(done(
                json!({"id":id,"status":after}),
                Some(before.into()),
                after,
            ))
        }
        ("support", "note") => {
            let note = text(body, "note", 1, 1000)?;
            let nid = Uuid::new_v4().to_string();
            changed(sqlx::query("INSERT INTO control_support_notes(id,ticket_id,author_id,note) SELECT ?,id,?,? FROM support_tickets WHERE id=? AND status='open' AND (SELECT count(*) FROM control_support_notes WHERE ticket_id=?)<200")
                .bind(&nid).bind(&actor.user_id).bind(note).bind(id).bind(id).execute(&mut **tx).await?.rows_affected())?;
            sqlx::query("UPDATE support_tickets SET updated_at=unixepoch() WHERE id=?")
                .bind(id)
                .execute(&mut **tx)
                .await?;
            Ok(done(
                json!({"id":id,"note_id":nid}),
                Some("open".into()),
                "open",
            ))
        }
        ("support", "assign") => {
            let login = text(body, "agent", 1, 100)?;
            let previous: Option<Option<String>>=sqlx::query_scalar("SELECT a.username FROM support_tickets t LEFT JOIN users a ON a.id=t.agent_id WHERE t.id=? AND t.status='open'")
                .bind(id).fetch_optional(&mut **tx).await?;
            let previous = previous.ok_or_else(|| conflict("state_changed"))?;
            let found:Option<(String,String)>=sqlx::query_as(
                "SELECT u.id,u.username FROM users u JOIN support_agents a ON a.user_id=u.id WHERE u.username=? COLLATE NOCASE AND u.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)")
                .bind(login).fetch_optional(&mut **tx).await?;
            let Some((agent_id, login)) = found else {
                return Err(bad("support_agent_unavailable"));
            };
            changed(sqlx::query("UPDATE support_tickets SET agent_id=?,updated_at=unixepoch() WHERE id=? AND status='open' AND owner_id<>? AND agent_id IS NOT ?")
                .bind(&agent_id).bind(id).bind(&agent_id).bind(&agent_id).execute(&mut **tx).await?.rows_affected())?;
            Ok(done(json!({"id":id,"assignee":login}), previous, &login))
        }
        ("support", "unassign") => {
            let previous:Option<String>=sqlx::query_scalar("SELECT a.username FROM support_tickets t JOIN users a ON a.id=t.agent_id WHERE t.id=? AND t.status='open'")
                .bind(id).fetch_optional(&mut **tx).await?;
            changed(sqlx::query("UPDATE support_tickets SET agent_id=NULL,updated_at=unixepoch() WHERE id=? AND status='open' AND agent_id IS NOT NULL")
                .bind(id).execute(&mut **tx).await?.rows_affected())?;
            Ok(done(
                json!({"id":id,"assignee":null}),
                previous,
                "unassigned",
            ))
        }
        ("support", "priority") => {
            let priority = text(body, "priority", 1, 16)?;
            if !matches!(priority.as_str(), "low" | "normal" | "high" | "urgent") {
                return Err(bad("invalid_control_field"));
            }
            let previous:Option<String>=sqlx::query_scalar("SELECT COALESCE(p.priority,'normal') FROM support_tickets t LEFT JOIN control_support_priorities p ON p.ticket_id=t.id WHERE t.id=? AND t.status='open'")
                .bind(id).fetch_optional(&mut **tx).await?;
            let previous = previous.ok_or_else(|| conflict("state_changed"))?;
            if previous == priority {
                return Err(conflict("state_changed"));
            }
            sqlx::query("INSERT INTO control_support_priorities(ticket_id,priority) VALUES(?,?) ON CONFLICT(ticket_id) DO UPDATE SET priority=excluded.priority,updated_at=unixepoch()")
                .bind(id).bind(&priority).execute(&mut **tx).await?;
            sqlx::query("UPDATE support_tickets SET updated_at=unixepoch() WHERE id=?")
                .bind(id)
                .execute(&mut **tx)
                .await?;
            Ok(done(
                json!({"id":id,"priority":priority}),
                Some(previous),
                &priority,
            ))
        }
        ("support", "close") => {
            changed(sqlx::query("UPDATE support_tickets SET status='closed',updated_at=unixepoch() WHERE id=? AND status='open'")
                .bind(id).execute(&mut **tx).await?.rows_affected())?;
            Ok(done(
                json!({"id":id,"status":"closed"}),
                Some("open".into()),
                "closed",
            ))
        }
        ("webhooks", "retry") => {
            // Expedite an existing scheduled retry; no destination changes, lease reset,
            // attempt-count reset, direct outbound request, or replay of delivered events.
            changed(sqlx::query("UPDATE pay_webhook_events AS e SET next_attempt_at=unixepoch() WHERE e.id=? AND e.delivered_at IS NULL AND e.lease_until<=unixepoch() AND e.attempts BETWEEN 1 AND 11 AND e.next_attempt_at>unixepoch() AND EXISTS(SELECT 1 FROM pay_webhook_targets t WHERE t.terminal_id=e.terminal_id AND t.version=e.version)")
                .bind(id).execute(&mut **tx).await?.rows_affected())?;
            Ok(done(
                json!({"id":id,"status":"queued"}),
                Some("retry".into()),
                "queued",
            ))
        }
        ("mobile-banking", "pause" | "resume") if id == "telegram" => {
            let paused = action == "pause";
            let existing:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM control_runtime_flags WHERE name='mini_full_bank_paused' AND enabled=1)")
                .fetch_one(&mut **tx).await?;
            if (existing == 1) == paused {
                return Err(conflict("state_changed"));
            }
            sqlx::query("INSERT INTO control_runtime_flags(name,enabled) VALUES('mini_full_bank_paused',?) ON CONFLICT(name) DO UPDATE SET enabled=excluded.enabled,updated_at=unixepoch()")
                .bind(paused).execute(&mut **tx).await?;
            let terminated = if paused {
                sqlx::query("DELETE FROM sessions WHERE token_hash IN (SELECT token_hash FROM mini_bank_sessions)")
                    .execute(&mut **tx).await?.rows_affected()
            } else {
                0
            };
            let before = if paused {
                "enabled_by_environment"
            } else {
                "read_only"
            };
            let after = if paused {
                "read_only"
            } else {
                "enabled_by_environment"
            };
            Ok(done(
                json!({"id":id,"mode":after,"sessions_terminated":terminated}),
                Some(before.into()),
                after,
            ))
        }
        ("incidents", "register") if id == "new" => {
            let title = text(body, "title", 3, 100)?;
            let service = text(body, "service", 2, 64)?;
            let severity = text(body, "severity", 1, 16)?;
            let details = text(body, "details", 3, 2000)?;
            if !matches!(severity.as_str(), "minor" | "major" | "critical") {
                return Err(bad("invalid_control_field"));
            }
            let id = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO control_incidents(id,title,service,severity,details,created_by) VALUES(?,?,?,?,?,?)")
                .bind(&id).bind(title).bind(service).bind(severity).bind(details).bind(&actor.user_id).execute(&mut **tx).await?;
            Ok(done(json!({"id":id,"status":"open"}), None, "open"))
        }
        ("incidents", "investigate" | "resolve") => {
            let before: Option<String> =
                sqlx::query_scalar("SELECT state FROM control_incidents WHERE id=?")
                    .bind(id)
                    .fetch_optional(&mut **tx)
                    .await?;
            let before = before.ok_or_else(|| conflict("state_changed"))?;
            let after = if action == "investigate" && before == "open" {
                "investigating"
            } else if action == "resolve" && matches!(before.as_str(), "open" | "investigating") {
                "resolved"
            } else {
                return Err(conflict("state_changed"));
            };
            changed(sqlx::query("UPDATE control_incidents SET state=?,updated_at=unixepoch(),resolved_at=CASE WHEN ?='resolved' THEN unixepoch() END WHERE id=? AND state=?")
                .bind(after).bind(after).bind(id).bind(&before).execute(&mut **tx).await?.rows_affected())?;
            Ok(done(json!({"id":id,"status":after}), Some(before), after))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queries_and_actual_write_workflows() {
        let path =
            std::env::temp_dir().join(format!("velora-control-ops-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let owner = core::register(&db, "example_ops", "$argon2id$fixture", &[81; 32])
            .await
            .unwrap();
        let agent = core::register(&db, "support_ops", "$argon2id$fixture", &[82; 32])
            .await
            .unwrap();
        let actor = ControlActor {
            user_id: owner.user_id.clone(),
            label: "Example Ops".into(),
            role: "owner".into(),
        };
        sqlx::query("INSERT INTO support_agents(user_id) VALUES(?)")
            .bind(&agent.user_id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO support_tickets(id,owner_id,subject,status) VALUES('sample',?,'Карта [тест]*','open')")
            .bind(&owner.user_id).execute(&db).await.unwrap();
        let developer = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO developer_keys(id,user_id,label,scope,token_hash,expires_at) VALUES(?,?,'Fixture','accounts:read',?,unixepoch()+600)")
            .bind(&developer).bind(&owner.user_id).bind([13u8;32].to_vec()).execute(&db).await.unwrap();
        // Exercise every query against the real, fully migrated schema.
        for spec in SPECS {
            let result = list(&db, spec.id, "", 1, "__not_a_column__")
                .await
                .unwrap_or_else(|e| panic!("section {}: {e}", spec.id))
                .unwrap();
            assert_eq!(result["page_size"], 25);
            if let Some(first) = result["rows"].as_array().unwrap().first() {
                assert!(
                    detail(&db, spec.id, first["id"].as_str().unwrap())
                        .await
                        .unwrap()
                        .is_some(),
                    "{}",
                    spec.id
                );
            }
        }
        let found = list(&db, "support", "кАрТа [тЕсТ]*", 1, "subject:asc")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found["total"], 1);
        assert_eq!(
            list(&db, "support", "[not here]", 1, "subject:desc")
                .await
                .unwrap()
                .unwrap()["total"],
            0
        );
        let mut tx = db.begin().await.unwrap();
        let assign = mutate(
            &mut tx,
            &actor,
            "support",
            "sample",
            "assign",
            &json!({"agent":"SUPPORT_OPS"}),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(assign.response["assignee"], "support_ops");
        let p = mutate(
            &mut tx,
            &actor,
            "support",
            "sample",
            "priority",
            &json!({"priority":"urgent"}),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(p.from_state.as_deref(), Some("normal"));
        assert_eq!(p.to_state.as_deref(), Some("urgent"));
        mutate(&mut tx, &actor, "support", "sample", "close", &json!({}))
            .await
            .unwrap()
            .unwrap();
        let revoked = mutate(
            &mut tx,
            &actor,
            "api-keys",
            &developer,
            "revoke",
            &json!({}),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(revoked.response["status"], "revoked");
        let inc=mutate(&mut tx,&actor,"incidents","new","register",&json!({
            "title":"Test scheduler alert","service":"scheduler","severity":"major","details":"Sandbox only."
        })).await.unwrap().unwrap();
        let inc = inc.response["id"].as_str().unwrap();
        mutate(&mut tx, &actor, "incidents", inc, "investigate", &json!({}))
            .await
            .unwrap()
            .unwrap();
        mutate(&mut tx, &actor, "incidents", inc, "resolve", &json!({}))
            .await
            .unwrap()
            .unwrap();
        let paused = mutate(
            &mut tx,
            &actor,
            "mobile-banking",
            "telegram",
            "pause",
            &json!({}),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(paused.to_state.as_deref(), Some("read_only"));
        tx.commit().await.unwrap();
        assert!(!mini_full_bank_allowed(&db).await);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sessions")
                .fetch_one(&db)
                .await
                .unwrap(),
            2,
            "normal bank sessions survive maintenance"
        );
        let key_detail = detail(&db, "api-keys", &developer).await.unwrap().unwrap();
        assert_eq!(key_detail["record"]["status"], "revoked");
        assert!(key_detail["record"].get("token_hash").is_none());
        assert_eq!(key_detail["actions"], json!([]));
        assert_eq!(
            detail(&db, "incidents", inc).await.unwrap().unwrap()["record"]["state"],
            "resolved"
        );
        assert_eq!(
            detail(&db, "support", "sample").await.unwrap().unwrap()["actions"],
            json!([])
        );
        let mut tx = db.begin().await.unwrap();
        assert!(
            mutate(&mut tx, &actor, "support", "sample", "unassign", &json!({}))
                .await
                .is_err()
        );
        assert!(
            mutate(
                &mut tx,
                &actor,
                "api-keys",
                &developer,
                "revoke",
                &json!({})
            )
            .await
            .is_err()
        );
        mutate(
            &mut tx,
            &actor,
            "mobile-banking",
            "telegram",
            "resume",
            &json!({}),
        )
        .await
        .unwrap()
        .unwrap();
        tx.commit().await.unwrap();
        assert!(mini_full_bank_allowed(&db).await);
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
