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
const DAILY_REPORTS: &str = "SELECT date(e.created_at,'unixepoch') AS id,date(e.created_at,'unixepoch') AS day,'SIM:VLR' AS currency,count(*) AS captures,CAST(sum(a.captured_amount) AS TEXT) AS gross_minor,CAST(sum(a.fee_minor) AS TEXT) AS fees_minor FROM payment_actions e JOIN payment_actuals a ON a.id=e.payment_id WHERE e.action='captured' AND e.created_at>=unixepoch()-31622400 GROUP BY day";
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
        id: "notice-templates",
        label: "Шаблоны уведомлений",
        group: "operations",
        order: "updated_at",
        columns: &[
            ("title", "Заголовок"),
            ("status", "Состояние"),
            ("version", "Версия"),
            ("updated_at", "Обновлено"),
        ],
        query: "SELECT id,title,body,CASE active WHEN 1 THEN 'active' ELSE 'archived' END AS status,version,updated_at FROM control_notice_templates",
    },
    Spec {
        id: "notice-campaigns",
        label: "Рассылки внутри банка",
        group: "operations",
        order: "created_at",
        columns: &[
            ("title", "Сообщение"),
            ("state", "Состояние"),
            ("expected_count", "Выбрано"),
            ("received", "Внутри банка"),
            ("created_at", "Подготовлено"),
        ],
        query: "SELECT c.id,c.title,c.body,CASE WHEN c.state='planned' AND c.expires_at<=unixepoch() THEN 'expired' ELSE c.state END AS state,c.expected_count,(SELECT count(*) FROM control_notice_campaign_recipients r WHERE r.campaign_id=c.id AND r.status='in_inbox') AS received,c.created_at,c.expires_at,c.resolved_at,c.template_id,c.template_version,u.username AS operator FROM control_notice_campaigns c JOIN users u ON u.id=c.requested_by",
    },
    Spec {
        id: "sent-notices",
        label: "Отправленные уведомления",
        group: "operations",
        order: "created_at",
        columns: &[
            ("title", "Заголовок"),
            ("recipient", "Пользователь"),
            ("status", "Состояние"),
            ("created_at", "Отправлено"),
        ],
        query: "SELECT n.id,n.title,n.body,u.username AS recipient,CASE WHEN r.read_at IS NOT NULL THEN 'read' ELSE 'in_inbox' END AS status,n.created_at,r.read_at,n.template_id,n.template_version FROM control_inbox_notices n JOIN users u ON u.id=n.recipient LEFT JOIN inbox_read r ON r.recipient=n.recipient AND r.event_id=('control:'||n.id)",
    },
    Spec {
        id: "notice-deliveries",
        label: "Доставка уведомлений",
        group: "operations",
        order: "created_at",
        columns: &[
            ("channel", "Канал"),
            ("recipient", "Пользователь"),
            ("state", "Состояние"),
            ("attempts", "Попытки"),
            ("created_at", "Поставлено в очередь"),
        ],
        query: "SELECT d.id,d.channel,u.username AS recipient,d.state,d.attempts,d.created_at,d.updated_at,d.result_class,d.next_attempt_at,d.notice_id FROM control_notice_deliveries d JOIN control_inbox_notices n ON n.id=d.notice_id JOIN users u ON u.id=n.recipient",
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
        query: DAILY_REPORTS,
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
            ("label", "Показатель или задача"),
            ("source", "Источник"),
            ("value", "Значение"),
            ("unit", "Ед."),
            ("failures", "Сбоев подряд"),
            ("last_success_at", "Последний успех"),
            ("last_count", "Объектов"),
            ("next_run_at", "Следующий запуск"),
        ],
        query: "SELECT name AS id,name AS label,'scheduler' AS source,NULL AS value,NULL AS unit,NULL AS description,failures,last_success_at,last_count,next_run_at,last_attempt_at,last_error,period_seconds FROM maintenance_schedules UNION ALL SELECT json_extract(value,'$.id'),json_extract(value,'$.label'),'process',json_extract(value,'$.value'),json_extract(value,'$.unit'),json_extract(value,'$.description'),NULL,NULL,NULL,NULL,NULL,NULL,NULL FROM json_each(?1)",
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
        id: "backups",
        label: "Локальные снимки SQLite",
        group: "control",
        order: "created_at",
        columns: &[
            ("state", "Состояние"),
            ("created_at", "Запрошен"),
            ("finished_at", "Завершён"),
            ("bytes", "Размер, байт"),
            ("operator", "Администратор"),
        ],
        query: "SELECT b.id,b.state,b.created_at,b.finished_at,b.bytes,b.error_class,u.username AS operator FROM control_backups b JOIN users u ON u.id=b.requested_by",
    },
    Spec {
        id: "scenarios",
        label: "Сценарии симулятора",
        group: "control",
        order: "created_at",
        columns: &[
            ("profile", "Профиль"),
            ("state", "Состояние"),
            (
                "base_version",
                "Версия на момент предварительного просмотра",
            ),
            ("after_hold_seconds", "Резерв, с"),
            ("created_at", "Подготовлен"),
        ],
        query: "SELECT s.id,s.profile,CASE WHEN s.state='planned' AND s.expires_at<=unixepoch() THEN 'expired' ELSE s.state END AS state,s.base_version,s.applied_version,s.before_enabled,s.before_hold_seconds,s.after_enabled,s.after_hold_seconds,s.created_at,s.expires_at,s.resolved_at,u.username AS operator FROM control_scenarios s JOIN users u ON u.id=s.requested_by",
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
        if spec.id == "notice-templates" {
            v["actions"]=json!([operation("register","Создать шаблон", vec![
                field("title","Заголовок"),field("body","Текст уведомления")
            ])]);
        }
        if spec.id == "backups" && crate::control_backup::enabled() {
            v["actions"]=json!([operation("create","Создать локальный снимок базы",vec![])]);
        }
        if spec.id == "scenarios" && crate::control_scenarios::enabled() {
            v["actions"]=json!([crate::control_scenarios::can_plan()]);
        }
        if spec.id == "notice-campaigns" {
            v["actions"]=json!([crate::control_notice_campaign::plan_action()]);
        }
        if spec.id == "reports" {
            v["export_url"]=json!("/api/v1/control/resources/reports/export");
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
fn runtime_rows(section: &str) -> String {
    if section == "monitoring" {
        diagnostics::process_metrics().to_string()
    } else {
        "[]".into()
    }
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
    let source = runtime_rows(section);
    let mut tx = db.begin().await?;
    let predicate = spec
        .columns
        .iter()
        .filter(|(k, _)| *k != "id")
        .map(|(k, _)| format!(" OR CAST(r.\"{k}\" AS TEXT) GLOB ?2"))
        .collect::<String>();
    let filtered = format!(
        "FROM ({}) r WHERE ?2='**' OR r.id GLOB ?2{}",
        spec.query, predicate
    );
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {filtered}"))
        .bind(&source)
        .bind(&q)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query(&format!(
        "SELECT r.* {filtered} ORDER BY {} LIMIT ?3 OFFSET ?4",
        sort_clause(spec, sort)
    ))
    .bind(&source)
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
pub(crate) async fn export_reports(db: &SqlitePool) -> Api<Response> {
    let rows=sqlx::query_as::<_,(String,String,String,i64,String,String)>(&format!(
        "SELECT id,day,currency,captures,gross_minor,fees_minor FROM ({DAILY_REPORTS}) ORDER BY day DESC LIMIT 367"
    )).fetch_all(db).await?;
    let mut csv = String::from("day_utc,currency,captures,gross_minor,fees_minor\r\n");
    // All columns are formatted SQLite date/validated currency or exact decimal
    // integers. No user-provided strings or formula injection in this export.
    for (_, day, currency, captures, gross, fees) in rows {
        csv.push_str(&format!("{day},{currency},{captures},{gross},{fees}\r\n"));
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=velora-captures.csv",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        csv,
    )
        .into_response())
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
    let Some(row) = sqlx::query(&format!("SELECT r.* FROM ({}) r WHERE r.id=?2", spec.query))
        .bind(runtime_rows(section))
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
        "notice-templates" if record["status"] == "active" => {
            use crate::control_notice_delivery::Channel;
            let mut actions = vec![
                operation(
                    "revise",
                    "Изменить шаблон",
                    vec![
                        field("title", "Новый заголовок"),
                        field("body", "Новый текст"),
                    ],
                ),
                operation(
                    "send",
                    "Отправить в банк",
                    vec![field("recipient", "Логин получателя")],
                ),
                operation("archive", "Архивировать", vec![]),
            ];
            for (channel, id, label) in [
                (
                    Channel::Email,
                    "send-email",
                    "Отправить на подтверждённую почту",
                ),
                (
                    Channel::Telegram,
                    "send-telegram",
                    "Отправить в привязанный Telegram",
                ),
            ] {
                if channel.enabled() {
                    actions.push(operation(
                        id,
                        label,
                        vec![
                            field("recipient", "Логин одного получателя"),
                            field("confirmation", "Для отправки вне банка введите ОТПРАВИТЬ"),
                        ],
                    ));
                }
            }
            actions
        }
        "notice-deliveries" => {
            let attempts=sqlx::query("SELECT attempt,started_at,finished_at,result_class FROM control_notice_attempts WHERE delivery_id=? ORDER BY attempt")
                .bind(id).fetch_all(&mut *tx).await?;
            record["attempt_history"] = json!(
                attempts
                    .iter()
                    .map(projection)
                    .collect::<Result<Vec<_>, _>>()?
            );
            Vec::new()
        }
        "notice-campaigns" => {
            crate::control_notice_campaign::describe(&mut tx, &mut record, id).await?;
            crate::control_notice_campaign::actions(&record)
        }
        "scenarios" => {
            crate::control_scenarios::describe(&mut record);
            crate::control_scenarios::action_list(&record)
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
        "monitoring" if record["source"] == "scheduler" => {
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
        ("notice-campaigns", _) => {
            crate::control_notice_campaign::mutate(tx, actor, id, action, body).await
        }

        ("scenarios", _) => crate::control_scenarios::mutate(tx, actor, id, action, body).await,

        ("backups", "create") if id == "new" => {
            if actor.role != "owner" {
                return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
            }
            let job = crate::control_backup::enqueue(tx, &actor.user_id).await?;
            Ok(done(json!({"id":job,"status":"queued"}), None, "queued"))
        }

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
        ("notice-templates", "register") if id == "new" => {
            let title = text(body, "title", 3, 100)?;
            let message = text(body, "body", 3, 1200)?;
            let tid = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO control_notice_templates(id,title,body,updated_by) VALUES(?,?,?,?)",
            )
            .bind(&tid)
            .bind(title)
            .bind(message)
            .bind(&actor.user_id)
            .execute(&mut **tx)
            .await?;
            Ok(done(
                json!({"id":tid,"version":1,"status":"active"}),
                None,
                "version:1",
            ))
        }
        ("notice-templates", "revise" | "archive") => {
            let before: Option<i64> = sqlx::query_scalar(
                "SELECT version FROM control_notice_templates WHERE id=? AND active=1",
            )
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
            let before = before.ok_or_else(|| conflict("state_changed"))?;
            let after = before
                .checked_add(1)
                .ok_or_else(|| conflict("state_changed"))?;
            let description = if action == "archive" {
                changed(sqlx::query("UPDATE control_notice_templates SET active=0,version=?,updated_by=?,updated_at=unixepoch() WHERE id=? AND version=? AND active=1")
                    .bind(after).bind(&actor.user_id).bind(id).bind(before).execute(&mut **tx).await?.rows_affected())?;
                "archived".to_string()
            } else {
                let title = text(body, "title", 3, 100)?;
                let message = text(body, "body", 3, 1200)?;
                changed(sqlx::query("UPDATE control_notice_templates SET title=?,body=?,version=?,updated_by=?,updated_at=unixepoch() WHERE id=? AND version=? AND active=1 AND (title<>? OR body<>?)")
                    .bind(&title).bind(&message).bind(after).bind(&actor.user_id).bind(id).bind(before).bind(&title).bind(&message)
                    .execute(&mut **tx).await?.rows_affected())?;
                format!("version:{after}")
            };
            Ok(done(
                json!({"id":id,"version":after,"status":if action=="archive"{"archived"}else{"active"}}),
                Some(format!("version:{before}")),
                &description,
            ))
        }
        ("notice-templates", "send" | "send-email" | "send-telegram") => {
            let channel = crate::control_notice_delivery::Channel::from_action(action);
            if channel.is_some() && text(body, "confirmation", 1, 16)? != "ОТПРАВИТЬ" {
                return Err(bad("external_notice_confirmation_required"));
            }
            let recipient = text(body, "recipient", 3, 32)?.to_ascii_lowercase();
            let uid:Option<String>=sqlx::query_scalar("SELECT id FROM users WHERE username=? AND deleted_at IS NULL AND deletion_requested_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=users.id)")
                .bind(&recipient).fetch_optional(&mut **tx).await?;
            let uid = uid.ok_or_else(|| bad("notification_recipient_unavailable"))?;
            let cap:i64=sqlx::query_scalar("SELECT count(*) FROM control_inbox_notices WHERE recipient=? AND created_at>=unixepoch()-86400")
                .bind(&uid).fetch_one(&mut **tx).await?;
            if cap >= 20 {
                return Err(conflict("notification_recipient_limit"));
            }
            let nid = Uuid::new_v4().to_string();
            changed(sqlx::query("INSERT INTO control_inbox_notices(id,recipient,template_id,template_version,title,body,authored_by) SELECT ?,?,id,version,title,body,? FROM control_notice_templates WHERE id=? AND active=1")
                .bind(&nid).bind(&uid).bind(&actor.user_id).bind(id).execute(&mut **tx).await?.rows_affected())?;
            if let Some(channel) = channel {
                let delivery =
                    crate::control_notice_delivery::enqueue(tx, &nid, &uid, channel).await?;
                Ok(done(
                    json!({"id":id,"notice_id":nid,"delivery_id":delivery,"status":"queued"}),
                    Some("active".into()),
                    "queued",
                ))
            } else {
                Ok(done(
                    json!({"id":id,"notice_id":nid,"status":"in_inbox"}),
                    Some("active".into()),
                    "published",
                ))
            }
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
        let monitoring = list(&db, "monitoring", "", 1, "source:asc")
            .await
            .unwrap()
            .unwrap();
        let rows = monitoring["rows"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["source"] == "scheduler"));
        assert!(rows.iter().any(|r| r["source"] == "process"
            && r["id"] == "process:uptime"
            && r["value"].is_string()));
        let clock = detail(&db, "monitoring", "process:uptime")
            .await
            .unwrap()
            .unwrap();
        assert!(clock["record"]["description"].is_string());
        assert_eq!(clock["actions"], json!([]));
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
    #[tokio::test]
    async fn pause_restricts_new_acquiring_but_preserves_capture_refund_and_report() {
        let path =
            std::env::temp_dir().join(format!("velora-control-pay-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let seller = core::register(&db, "merchant_fixture", "$argon2id$fixture", &[51; 32])
            .await
            .unwrap();
        let buyer = core::register(&db, "buyer_fixture", "$argon2id$fixture", &[52; 32])
            .await
            .unwrap();
        let third = core::register(&db, "third_fixture", "$argon2id$fixture", &[53; 32])
            .await
            .unwrap();
        let sid = Uuid::parse_str(&seller.account_id).unwrap();
        core::transfer(
            &db,
            &[52; 32],
            Uuid::new_v4(),
            Uuid::parse_str(&buyer.account_id).unwrap(),
            sid,
            50_000,
        )
        .await
        .unwrap();
        core::transfer(
            &db,
            &[53; 32],
            Uuid::new_v4(),
            Uuid::parse_str(&third.account_id).unwrap(),
            sid,
            100_000,
        )
        .await
        .unwrap();
        fn id(v: &Value) -> Uuid {
            Uuid::parse_str(v["id"].as_str().unwrap()).unwrap()
        }
        let company =
            id(
                &core::business::establish(&db, &[51; 32], Uuid::new_v4(), "Fixture Company", 1)
                    .await
                    .unwrap(),
            );
        let merchant =
            id(
                &core::network::register_merchant(&db, &[51; 32], Uuid::new_v4(), company, 1)
                    .await
                    .unwrap(),
            );
        let terminal = id(&core::network::register_terminal(
            &db,
            &[51; 32],
            Uuid::new_v4(),
            merchant,
            1,
            "Fixture POS",
        )
        .await
        .unwrap());
        let prepare = || {
            core::network::create(
                &db,
                &[51; 32],
                Uuid::new_v4(),
                terminal,
                10_000,
                "Fixture intent",
                Default::default(),
            )
        };
        let capturable = id(&prepare().await.unwrap());
        let pending = id(&prepare().await.unwrap());
        let card = id(&core::business::issue_card(
            &db,
            &[52; 32],
            Uuid::new_v4(),
            "azure",
            "velora",
            "SIM:VLR",
        )
        .await
        .unwrap());
        core::network::step(
            &db,
            &[52; 32],
            capturable,
            "authorize",
            Some(card),
            Some(10_000),
        )
        .await
        .unwrap();
        let actor = ControlActor {
            user_id: seller.user_id.clone(),
            label: "Example Ops".into(),
            role: "owner".into(),
        };
        let mut tx = db.begin().await.unwrap();
        mutate(
            &mut tx,
            &actor,
            "merchants",
            &merchant.to_string(),
            "pause",
            &json!({}),
        )
        .await
        .unwrap()
        .unwrap();
        tx.commit().await.unwrap();
        let blocked = |e: core::Error| matches!(e,core::Error::Db(sqlx::Error::Database(db)) if db.message()=="merchant_acquiring_paused");
        assert!(blocked(prepare().await.unwrap_err()));
        assert!(blocked(
            core::network::step(
                &db,
                &[52; 32],
                pending,
                "authorize",
                Some(card),
                Some(10_000)
            )
            .await
            .unwrap_err()
        ));
        assert!(blocked(
            core::network::register_terminal(
                &db,
                &[51; 32],
                Uuid::new_v4(),
                merchant,
                1,
                "Second POS"
            )
            .await
            .unwrap_err()
        ));
        assert_eq!(
            core::network::step(&db, &[51; 32], capturable, "capture", None, None)
                .await
                .unwrap()["status"],
            "captured"
        );
        assert_eq!(
            core::network::step(&db, &[51; 32], capturable, "refund", None, None)
                .await
                .unwrap()["status"],
            "refunded"
        );
        let csv = export_reports(&db).await.unwrap();
        assert_eq!(csv.headers()[header::CACHE_CONTROL], "no-store");
        let body = axum::body::to_bytes(csv.into_body(), 65536).await.unwrap();
        assert!(
            std::str::from_utf8(&body)
                .unwrap()
                .contains(",SIM:VLR,1,10000,200\r\n")
        );
        let mut tx = db.begin().await.unwrap();
        mutate(
            &mut tx,
            &actor,
            "merchants",
            &merchant.to_string(),
            "resume",
            &json!({}),
        )
        .await
        .unwrap()
        .unwrap();
        tx.commit().await.unwrap();
        core::network::step(
            &db,
            &[52; 32],
            pending,
            "authorize",
            Some(card),
            Some(10_000),
        )
        .await
        .unwrap();
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
    #[tokio::test]
    async fn notice_uses_recipient_scoped_inbox_read_and_preserves_sent_snapshot() {
        let path =
            std::env::temp_dir().join(format!("velora-control-notice-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let operator = core::register(&db, "notice_admin", "$argon2id$fixture", &[54; 32])
            .await
            .unwrap();
        core::register(&db, "notice_recipient", "$argon2id$fixture", &[55; 32])
            .await
            .unwrap();
        let actor = ControlActor {
            user_id: operator.user_id,
            label: "Notice operator".into(),
            role: "owner".into(),
        };
        let mut tx = db.begin().await.unwrap();
        let template = mutate(
            &mut tx,
            &actor,
            "notice-templates",
            "new",
            "register",
            &json!({
                "title":"Test notice","body":"Only <text> in bank."
            }),
        )
        .await
        .unwrap()
        .unwrap();
        let tid = template.response["id"].as_str().unwrap();
        let notice = mutate(
            &mut tx,
            &actor,
            "notice-templates",
            tid,
            "send",
            &json!({"recipient":"notice_recipient"}),
        )
        .await
        .unwrap()
        .unwrap();
        let nid = notice.response["notice_id"].as_str().unwrap();
        mutate(
            &mut tx,
            &actor,
            "notice-templates",
            tid,
            "revise",
            &json!({"title":"New template","body":"New revision only."}),
        )
        .await
        .unwrap()
        .unwrap();
        mutate(
            &mut tx,
            &actor,
            "notice-templates",
            tid,
            "archive",
            &json!({}),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(
            mutate(
                &mut tx,
                &actor,
                "notice-templates",
                tid,
                "send",
                &json!({"recipient":"notice_recipient"})
            )
            .await
            .is_err()
        );
        tx.commit().await.unwrap();
        let id = format!("control:{nid}");
        let snapshot = core::inbox::snapshot(&db, &[55; 32]).await.unwrap();
        let found = snapshot["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["event_id"] == id)
            .unwrap();
        assert_eq!(found["notice_title"], "Test notice");
        assert_eq!(found["notice_body"], "Only <text> in bank.");
        assert!(core::inbox::mark(&db, &[54; 32], Some(&id)).await.is_err());
        core::inbox::mark(&db, &[55; 32], Some(&id)).await.unwrap();
        assert_eq!(
            detail(&db, "sent-notices", nid).await.unwrap().unwrap()["record"]["status"],
            "read"
        );
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
