//! Authentication, least-privilege roles and transactional audit for Control Center.
use super::{Api, ApiError, bad, conflict};
pub(crate) use crate::control_mini_access::{actor, require_mutation, step_up};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::{Sqlite, SqlitePool, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

const MAX_GRANT_COUNT: usize = 64;
const PAGE_SIZE: i64 = 25;

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}
fn valid_permission(s: &str) -> bool {
    s.len() <= 96
        && s.split_once('.')
            .is_some_and(|(section, action)| identifier(section) && identifier(action))
}
fn safe_text(s: &str, max_chars: usize) -> bool {
    !s.is_empty() && s.chars().count() <= max_chars && !s.chars().any(char::is_control)
}
pub(crate) fn configured_owner_telegram() -> Option<i64> {
    parse_owner_telegram(&std::env::var("TELEGRAM_OWNER_ID").ok()?)
}

fn parse_owner_telegram(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.is_empty() || value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

#[derive(Clone)]
pub(crate) struct ControlActor {
    pub(crate) user_id: String,
    pub(crate) label: String,
    pub(crate) role: String,
    pub(crate) grants: BTreeSet<String>,
    pub(crate) csrf: String,
    pub(crate) expires_at: i64,
}
impl ControlActor {
    pub(crate) fn csrf(&self) -> &str {
        &self.csrf
    }

    pub(crate) fn allows(&self, permission: &str) -> bool {
        if !valid_permission(permission) {
            return false;
        }
        let (section, action) = permission.split_once('.').expect("permission validated");
        if self.role == "owner" {
            return true;
        }
        if section == "admins" || (section == "audit" && self.role != "auditor") {
            return false;
        }
        if self.role == "auditor" && action != "read" {
            return false;
        }
        matches!(self.role.as_str(), "operator" | "auditor")
            && (permission == "overview.read"
                || (self.role == "auditor" && permission == "audit.read")
                || self.grants.contains(permission))
    }
}

pub(crate) struct AuditEvent<'a> {
    pub(crate) action: &'a str,
    pub(crate) target_kind: &'a str,
    pub(crate) target_id: &'a str,
    pub(crate) reason: &'a str,
    pub(crate) from_state: Option<&'a str>,
    pub(crate) to_state: Option<&'a str>,
}
pub(crate) async fn append_audit(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    event: AuditEvent<'_>,
) -> Api<()> {
    let reason = event.reason.trim();
    if !valid_permission(event.action)
        || !identifier(event.target_kind)
        || !safe_text(event.target_id, 128)
        || !safe_text(reason, 500)
        || reason.chars().count() < 3
        || [event.from_state, event.to_state]
            .into_iter()
            .flatten()
            .any(|s| !safe_text(s, 8192))
    {
        return Err(bad("invalid_audit_event"));
    }
    // Only the explicit before/after summary values from the handler are retained; never request bodies.
    sqlx::query(
        "INSERT INTO control_audit(id,actor_user_id,actor_label,actor_role,action,target_kind,
         target_id,reason,from_state,to_state) VALUES(?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&actor.user_id)
    .bind(&actor.label)
    .bind(&actor.role)
    .bind(event.action)
    .bind(event.target_kind)
    .bind(event.target_id)
    .bind(reason)
    .bind(event.from_state)
    .bind(event.to_state)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn admin_actions() -> Vec<Value> {
    let identity = json!({"key":"user_id","label":"ID существующего пользователя","type":"text","required":true});
    let role = json!({"key":"role","label":"Роль","type":"select","required":true,"default":"operator",
        "options":[{"value":"operator","label":"Оператор"},{"value":"auditor","label":"Аудитор"},
            {"value":"owner","label":"Владелец"}]});
    let permissions = json!({"key":"permissions","label":"Индивидуальные разрешения","type":"text","required":false});
    let mode = json!({"key":"permissions_mode","label":"Что сделать с текущими разрешениями",
        "type":"select","required":false,"default":"keep","options":[
            {"value":"keep","label":"Оставить как есть"},{"value":"replace","label":"Заменить на новый список"},
            {"value":"clear","label":"Удалить индивидуальные разрешения"}]});
    vec![
        json!({"id":"grant","label":"Назначить администратора","fields":[identity,role.clone(),permissions.clone()]}),
        json!({"id":"manage","label":"Изменить роль и разрешения","fields":[role,mode,permissions]}),
        json!({"id":"revoke","label":"Отозвать административный доступ"}),
        json!({"id":"revoke_console_sessions","label":"Завершить сеансы консоли"}),
    ]
}

pub(crate) fn sections() -> Vec<Value> {
    vec![
        json!({"id":"admins","label":"Администраторы","group":"Управление",
            "columns":[{"key":"username","label":"Пользователь"},{"key":"role_label","label":"Роль"},
                {"key":"active_console_sessions","label":"Активные сеансы консоли"},
                {"key":"created_at","label":"Дата назначения"}],"actions":&admin_actions()[..1]}),
        json!({"id":"audit","label":"Аудит","group":"Управление",
            "columns":[{"key":"action","label":"Действие"},{"key":"actor_label","label":"Администратор"},
                {"key":"target_kind","label":"Раздел"},{"key":"reason","label":"Причина"},
                {"key":"created_at","label":"Время"}]}),
    ]
}

fn parse_row(raw: String) -> Result<Value, sqlx::Error> {
    serde_json::from_str(&raw).map_err(|e| sqlx::Error::Decode(Box::new(e)))
}
const ADMIN_RECORD: &str = "
 json_object('id',u.id,'username',u.username,'role',m.role,
  'role_label',CASE m.role WHEN 'owner' THEN 'Владелец' WHEN 'operator' THEN 'Оператор' ELSE 'Аудитор' END,
  'created_at',m.created_at,'updated_at',m.updated_at,
  'mfa_enabled',json(CASE WHEN EXISTS(SELECT 1 FROM mfa_factors f WHERE f.user_id=u.id)
   THEN 'true' ELSE 'false' END),
 'permissions',coalesce((SELECT group_concat(permission,', ') FROM
   (SELECT permission FROM control_grants g WHERE g.user_id=u.id ORDER BY permission)),''),
  'permission_scope_label',CASE m.role WHEN 'owner' THEN 'Все разделы' WHEN 'operator' THEN 'Обзор и назначенные права'
    ELSE 'Обзор, аудит и назначенные права чтения' END,
  'active_console_sessions',(SELECT count(*) FROM control_mini_sessions c
    JOIN mfa_factors f ON f.user_id=c.user_id AND f.id=c.factor_id
    WHERE c.user_id=u.id AND c.expires_at>unixepoch()))";
const AUDIT_RECORD: &str = "
 json_object('id',id,'created_at',created_at,'actor_user_id',actor_user_id,
 'actor_label',actor_label,'actor_role',actor_role,'action',action,'target_kind',target_kind,
 'target_id',target_id,'reason',reason,'from_state',from_state,'to_state',to_state)";
const ADMIN_FROM: &str =
    "FROM control_memberships m JOIN users u ON u.id=m.user_id WHERE u.deleted_at IS NULL";
const ADMIN_SEARCH: &str = "AND instr(u.username||' '||m.role||' '||u.id||' '||
 (CASE m.role WHEN 'owner' THEN 'владелец' WHEN 'operator' THEN 'оператор' ELSE 'аудитор' END),?)>0";
const AUDIT_SEARCH: &str = "
 WHERE instr(lower(actor_label||' '||action||' '||target_kind||' '||target_id||' '||reason),lower(?))>0";

pub(crate) async fn list(
    db: &SqlitePool,
    section: &str,
    q: &str,
    page: u32,
    sort: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let (select, source, filter, order) = match section {
        "admins" => (
            ADMIN_RECORD,
            ADMIN_FROM,
            ADMIN_SEARCH,
            match sort {
                "username" => "u.username ASC",
                "-username" => "u.username DESC",
                "role" | "role_label" => "m.role ASC,u.username ASC",
                "-role" | "-role_label" => "m.role DESC,u.username ASC",
                "created_at" => "m.created_at ASC,u.id ASC",
                _ => "m.created_at DESC,u.id DESC",
            },
        ),
        "audit" => (
            AUDIT_RECORD,
            "FROM control_audit",
            AUDIT_SEARCH,
            match sort {
                "actor_label" => "actor_label ASC,created_at DESC,id DESC",
                "-actor_label" => "actor_label DESC,created_at DESC,id DESC",
                "action" => "action ASC,created_at DESC,id DESC",
                "-action" => "action DESC,created_at DESC,id DESC",
                "target_kind" => "target_kind ASC,created_at DESC,id DESC",
                "-target_kind" => "target_kind DESC,created_at DESC,id DESC",
                "reason" => "reason ASC,created_at DESC,id DESC",
                "-reason" => "reason DESC,created_at DESC,id DESC",
                "created_at" => "created_at ASC,id ASC",
                _ => "created_at DESC,id DESC",
            },
        ),
        _ => return Ok(None),
    };
    let page = page.max(1);
    let offset = (i64::from(page) - 1) * PAGE_SIZE;
    let q: String = if section == "admins" {
        q.trim().to_lowercase()
    } else {
        q.trim().to_owned()
    };
    let q: String = q.chars().take(100).collect();
    let mut tx = db.begin().await?;
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {source} {filter}"))
        .bind(&q)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query_scalar::<_, String>(&format!(
        "SELECT {select} {source} {filter} ORDER BY {order} LIMIT ? OFFSET ?",
    ))
    .bind(q)
    .bind(PAGE_SIZE)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(parse_row)
    .collect::<Result<Vec<_>, _>>()?;
    tx.commit().await?;
    Ok(Some(
        json!({"rows":rows,"total":total,"page":page,"page_size":PAGE_SIZE}),
    ))
}

pub(crate) async fn detail(
    db: &SqlitePool,
    section: &str,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let (query, mut actions): (String, Vec<Value>) = match section {
        "admins" => (
            format!("SELECT {ADMIN_RECORD} {ADMIN_FROM} AND u.id=?"),
            admin_actions()
                .into_iter()
                .filter(|a| a["id"] != "grant")
                .collect(),
        ),
        "audit" => (
            format!("SELECT {AUDIT_RECORD} FROM control_audit WHERE id=?"),
            Vec::new(),
        ),
        _ => return Ok(None),
    };
    let record = sqlx::query_scalar::<_, String>(&query)
        .bind(id)
        .fetch_optional(db)
        .await?;
    let Some(raw) = record else {
        return Ok(None);
    };
    let record = parse_row(raw)?;
    if let Some(manage) = actions.iter_mut().find(|action| action["id"] == "manage") {
        manage["fields"][0]["default"] = record["role"].clone();
    }
    Ok(Some(json!({"record":record,"actions":actions})))
}

fn permission_text<'a>(body: &'a Value, key: &str) -> Api<&'a str> {
    body.get(key)
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| bad("invalid_control_permissions"))
        })
        .transpose()
        .map(|value| value.unwrap_or("").trim())
}
fn valid_grant(permission: &str, role: &str) -> bool {
    valid_permission(permission)
        && !permission.starts_with("admins.")
        && !permission.starts_with("audit.")
        && role != "owner"
        && (role != "auditor" || permission.ends_with(".read"))
}
fn grants_from_input(body: &Value, role: &str) -> Api<BTreeSet<String>> {
    let raw = permission_text(body, "permissions")?;
    if raw.len() > 7500 {
        return Err(bad("invalid_control_permissions"));
    }
    let mut result = BTreeSet::new();
    for permission in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !valid_grant(permission, role) {
            return Err(bad("invalid_control_permissions"));
        }
        result.insert(permission.to_owned());
        if result.len() > MAX_GRANT_COUNT {
            return Err(bad("invalid_control_permissions"));
        }
    }
    Ok(result)
}
fn managed_grants(body: &Value, role: &str, previous: &BTreeSet<String>) -> Api<BTreeSet<String>> {
    let raw = permission_text(body, "permissions")?;
    match permission_text(body, "permissions_mode")? {
        "" | "keep" if raw.is_empty() => {
            if previous
                .iter()
                .any(|permission| !valid_grant(permission, role))
            {
                return Err(conflict("control_role_requires_permissions_change"));
            }
            Ok(previous.clone())
        }
        "replace" => {
            let grants = grants_from_input(body, role)?;
            if grants.is_empty() {
                return Err(bad("control_replacement_permissions_required"));
            }
            Ok(grants)
        }
        "clear" if raw.is_empty() => Ok(BTreeSet::new()),
        _ => Err(bad("invalid_control_permissions_mode")),
    }
}
fn membership_summary(role: &str, grants: &BTreeSet<String>) -> String {
    json!({"role":role,"permissions":grants}).to_string()
}

pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<crate::control_center::Mutation>> {
    use crate::control_center::Mutation;
    if section != "admins"
        || !matches!(
            action,
            "grant" | "manage" | "revoke" | "revoke_console_sessions"
        )
    {
        return Ok(None);
    }
    if actor.role != "owner" || !actor.allows(&format!("admins.{action}")) {
        return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
    }
    let target = if action == "grant" && id == "new" {
        body["user_id"]
            .as_str()
            .ok_or_else(|| bad("invalid_control_user"))?
    } else if action != "grant" {
        id
    } else {
        return Err(bad("invalid_control_action"));
    };
    let target = Uuid::parse_str(target)
        .map_err(|_| bad("invalid_control_user"))?
        .to_string();
    if target == actor.user_id {
        return Err(bad("control_self_change_forbidden"));
    }
    let previous: Option<String> =
        sqlx::query_scalar("SELECT role FROM control_memberships WHERE user_id=?")
            .bind(&target)
            .fetch_optional(&mut **tx)
            .await?;
    if action == "grant" && previous.is_some() {
        return Err(conflict("control_role_already_exists"));
    }
    if action != "grant" && previous.is_none() {
        return Err(ApiError(StatusCode::NOT_FOUND, "not_found"));
    }
    let previous_grants: BTreeSet<String> =
        sqlx::query_scalar::<_, String>("SELECT permission FROM control_grants WHERE user_id=?")
            .bind(&target)
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect();
    let from_state = previous
        .as_deref()
        .map(|role| membership_summary(role, &previous_grants));
    let to_state = match action {
        "grant" | "manage" => {
            let role = body["role"]
                .as_str()
                .map(str::trim)
                .filter(|s| matches!(*s, "owner" | "operator" | "auditor"))
                .ok_or_else(|| bad("invalid_control_role"))?;
            let permissions = if action == "manage" {
                managed_grants(body, role, &previous_grants)?
            } else {
                grants_from_input(body, role)?
            };
            let eligible: i64 = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM users u JOIN mfa_factors f ON f.user_id=u.id
                 JOIN telegram_links l ON l.user_id=u.id JOIN mini_consents c ON c.user_id=u.id
                 WHERE u.id=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
                 AND u.telegram_only=0 AND u.email IS NOT NULL AND u.email_verified=1
                 AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id))",
            )
            .bind(&target)
            .fetch_one(&mut **tx)
            .await?;
            if eligible != 1 {
                return Err(conflict(
                    "control_target_requires_verified_telegram_and_mfa",
                ));
            }
            sqlx::query(
                "INSERT INTO control_memberships(user_id,role) VALUES(?,?)
                 ON CONFLICT(user_id) DO UPDATE SET role=excluded.role,updated_at=unixepoch()",
            )
            .bind(&target)
            .bind(role)
            .execute(&mut **tx)
            .await?;
            if permissions != previous_grants {
                sqlx::query("DELETE FROM control_grants WHERE user_id=?")
                    .bind(&target)
                    .execute(&mut **tx)
                    .await?;
                for permission in &permissions {
                    sqlx::query("INSERT INTO control_grants(user_id,permission) VALUES(?,?)")
                        .bind(&target)
                        .bind(permission)
                        .execute(&mut **tx)
                        .await?;
                }
            }
            Some(membership_summary(role, &permissions))
        }
        "revoke" => {
            sqlx::query("DELETE FROM control_memberships WHERE user_id=?")
                .bind(&target)
                .execute(&mut **tx)
                .await?;
            Some("revoked".into())
        }
        "revoke_console_sessions" => {
            let count = sqlx::query("DELETE FROM control_mini_sessions WHERE user_id=?")
                .bind(&target)
                .execute(&mut **tx)
                .await?
                .rows_affected();
            Some(json!({"ended_console_sessions":count}).to_string())
        }
        _ => return Ok(None),
    };
    Ok(Some(Mutation {
        response: json!({"ok":true,"id":target}),
        from_state,
        to_state,
    }))
}

#[cfg(test)]
pub(crate) fn test_actor(user_id: String) -> ControlActor {
    ControlActor {
        user_id,
        label: "synthetic-staff".into(),
        role: "owner".into(),
        grants: BTreeSet::new(),
        csrf: String::new(),
        expires_at: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_permission_editor_does_not_remove_existing_grants() {
        let existing: BTreeSet<String> = ["payments.read", "payments.capture"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            managed_grants(&json!({"permissions":""}), "operator", &existing).unwrap(),
            existing
        );
        assert!(managed_grants(&json!({}), "auditor", &existing).is_err());
        assert!(
            managed_grants(
                &json!({"permissions":"payments.read"}),
                "operator",
                &existing
            )
            .is_err()
        );
        assert!(
            managed_grants(
                &json!({"permissions_mode":"replace","permissions":""}),
                "operator",
                &existing
            )
            .is_err()
        );
        assert!(
            managed_grants(&json!({"permissions_mode":"clear"}), "auditor", &existing)
                .unwrap()
                .is_empty()
        );
        let replaced = managed_grants(
            &json!({"permissions_mode":"replace","permissions":"payments.read"}),
            "auditor",
            &existing,
        )
        .unwrap();
        assert_eq!(replaced, BTreeSet::from(["payments.read".to_owned()]));
        assert_eq!(sections()[0]["actions"][0]["fields"][1]["type"], "select");
        assert_eq!(
            sections()[0]["actions"][0]["fields"][1]["options"][0]["label"],
            "Оператор"
        );
    }

    #[test]
    fn roles_are_default_deny_and_internal_permissions_are_reserved() {
        let mut a = test_actor(Uuid::new_v4().to_string());
        assert!(a.allows("admins.grant"));
        assert!(!a.allows("payments.*"));
        a.role = "operator".into();
        assert!(!a.allows("payments.capture"));
        a.grants = ["payments.capture", "audit.read", "admins.manage"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert!(a.allows("overview.read"));
        assert!(a.allows("payments.capture"));
        assert!(!a.allows("payments.refund"));
        assert!(!a.allows("admins.manage"));
        assert!(!a.allows("audit.read"));
        a.role = "auditor".into();
        assert!(!a.allows("payments.capture"));
        assert!(a.allows("audit.read"));
        assert!(!a.allows("admins.read"));
        assert!(grants_from_input(&json!({"permissions":"admin.*"}), "operator").is_err());
    }
}
