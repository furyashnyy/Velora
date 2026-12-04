//! Authentication, least-privilege roles and transactional audit for Control Center.
use super::{
    Api, ApiError, App, bad, browser, conflict, core, password_permit, throttle, unauthorized,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

const GRANT_SECONDS: i64 = 300;
const MAX_GRANT_COUNT: usize = 64;
const PAGE_SIZE: i64 = 25;

fn denied() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "forbidden")
}
fn step_up_required() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "control_step_up_required")
}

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
fn configured_bootstrap() -> Option<Uuid> {
    std::env::var("VELORA_CONTROL_BOOTSTRAP_USER_ID")
        .ok()?
        .trim()
        .parse()
        .ok()
}
pub(crate) fn is_configured_bootstrap(id: &str) -> bool {
    configured_bootstrap().is_some_and(|configured| Uuid::parse_str(id).ok() == Some(configured))
}

fn browser_token(h: &HeaderMap) -> Api<&str> {
    // Refuse ambiguous identities and never accept JS-held, developer or Mini API tokens here.
    if h.contains_key(header::AUTHORIZATION) {
        return Err(unauthorized());
    }
    browser::session_cookie(h).ok_or_else(unauthorized)
}
fn require_origin(app: &App, h: &HeaderMap) -> Api<()> {
    let host = h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(denied)?;
    if app
        .bank_host
        .as_deref()
        .is_some_and(|expected| !host.eq_ignore_ascii_case(expected))
    {
        return Err(denied());
    }
    // Browser emits Origin for same-origin JSON POST, so do not rely on absence or Fetch-Site.
    if !h.contains_key(header::ORIGIN) || !browser::same_origin(h, host) {
        return Err(denied());
    }
    Ok(())
}
fn check_bank_host(app: &App, h: &HeaderMap) -> Api<()> {
    if let Some(expected) = &app.bank_host {
        let host = h
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(denied)?;
        if !host.eq_ignore_ascii_case(expected) {
            return Err(denied());
        }
    }
    Ok(())
}
fn csrf_for(token: &str) -> String {
    let mut sha = Sha256::new();
    sha.update(b"velora:control-csrf:v1:");
    sha.update(token.as_bytes());
    sha.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone)]
pub(crate) struct ControlActor {
    pub(crate) user_id: String,
    pub(crate) label: String,
    pub(crate) role: String,
    grants: BTreeSet<String>,
    csrf: String,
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

type SessionIdentity = (String, String, Option<String>, String);
const SESSION_IDENTITY: &str = "
 SELECT u.id,u.username,m.role,f.id FROM sessions s
 JOIN users u ON u.id=s.user_id
 JOIN mfa_factors f ON f.user_id=u.id
 LEFT JOIN control_memberships m ON m.user_id=u.id
 WHERE s.token_hash=? AND s.expires_at>unixepoch()
 AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
 AND u.telegram_only=0 AND (u.email IS NULL OR u.email_verified=1)
 AND NOT EXISTS (SELECT 1 FROM mini_bank_sessions b WHERE b.token_hash=s.token_hash)
 AND NOT EXISTS (SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)";

async fn identity_tx(tx: &mut Transaction<'_, Sqlite>, hash: &[u8]) -> Api<SessionIdentity> {
    sqlx::query_as(SESSION_IDENTITY)
        .bind(hash)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(denied)
}
async fn load_actor(tx: &mut Transaction<'_, Sqlite>, token: &str) -> Api<ControlActor> {
    let hash = Sha256::digest(token.as_bytes());
    let (user_id, label, role, factor_id) = identity_tx(tx, hash.as_slice()).await?;
    let role = role.ok_or_else(|| {
        if is_configured_bootstrap(&user_id) {
            step_up_required()
        } else {
            denied()
        }
    })?;
    let fresh: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM control_stepups
         WHERE token_hash=? AND factor_id=? AND expires_at>unixepoch())",
    )
    .bind(hash.as_slice())
    .bind(factor_id)
    .fetch_one(&mut **tx)
    .await?;
    if fresh != 1 {
        return Err(step_up_required());
    }
    let grants =
        sqlx::query_scalar::<_, String>("SELECT permission FROM control_grants WHERE user_id=?")
            .bind(&user_id)
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect();
    Ok(ControlActor {
        user_id,
        label,
        role,
        grants,
        csrf: csrf_for(token),
    })
}

pub(crate) async fn actor(app: &App, h: &HeaderMap) -> Api<ControlActor> {
    check_bank_host(app, h)?;
    if app.mfa_key.is_none() {
        return Err(denied());
    }
    let token = browser_token(h)?;
    let mut tx = app.db.begin().await?;
    let actor = load_actor(&mut tx, token).await?;
    tx.commit().await?;
    Ok(actor)
}

pub(crate) async fn require_mutation(
    app: &App,
    tx: &mut Transaction<'_, Sqlite>,
    h: &HeaderMap,
    permission: &str,
) -> Api<ControlActor> {
    require_origin(app, h)?;
    if app.mfa_key.is_none() {
        return Err(denied());
    }
    let actor = load_actor(tx, browser_token(h)?).await?;
    if !actor.allows(permission) {
        return Err(denied());
    }
    let provided = h.get("x-csrf-token").and_then(|v| v.to_str().ok());
    // Compare digests of independent, session-bound CSRF values. Neither value is logged.
    if !provided.is_some_and(|value| {
        value.len() == 64
            && Sha256::digest(value.as_bytes()) == Sha256::digest(actor.csrf().as_bytes())
    }) {
        return Err(ApiError(StatusCode::FORBIDDEN, "control_csrf"));
    }
    Ok(actor)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StepUp {
    password: String,
    code: String,
}

pub(crate) async fn step_up(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<StepUp>,
) -> Api<Json<Value>> {
    require_origin(&app, &h)?;
    let key = app.mfa_key.as_ref().ok_or_else(denied)?;
    let hash = Sha256::digest(browser_token(&h)?.as_bytes());
    let (user_id, _, current_role, _): SessionIdentity = sqlx::query_as(SESSION_IDENTITY)
        .bind(hash.as_slice())
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(denied)?;
    if current_role.is_none() && !is_configured_bootstrap(&user_id) {
        return Err(denied());
    }
    throttle(&app, "control-step-up:global", 60).await?;
    throttle(&app, &format!("control-step-up:{user_id}"), 5).await?;
    let _permit = password_permit(&app)?;
    let proof = core::auth::prepare_control_password(&app.db, &user_id, input.password).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1")
        .execute(&mut *tx)
        .await?;
    let (checked_user, label, role, factor_id) = identity_tx(&mut tx, hash.as_slice()).await?;
    if checked_user != user_id || role != current_role {
        return Err(denied());
    }
    let verified_factor = core::auth::consume_control_password_and_totp(
        &mut tx,
        hash.as_slice(),
        &user_id,
        Some(key),
        proof,
        &input.code,
    )
    .await?;
    if verified_factor != factor_id {
        return Err(denied());
    }
    if role.is_none() {
        if !is_configured_bootstrap(&user_id) {
            return Err(denied());
        }
        let n = sqlx::query(
            "INSERT INTO control_bootstrap(singleton,owner_user_id)
             SELECT 1,? WHERE NOT EXISTS(SELECT 1 FROM control_memberships)
             ON CONFLICT(singleton) DO NOTHING",
        )
        .bind(&user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n != 1 {
            return Err(denied());
        }
        sqlx::query("INSERT INTO control_memberships(user_id,role) VALUES(?,'owner')")
            .bind(&user_id)
            .execute(&mut *tx)
            .await?;
        let owner = ControlActor {
            user_id,
            label,
            role: "owner".into(),
            grants: BTreeSet::new(),
            csrf: String::new(),
        };
        append_audit(
            &mut tx,
            &owner,
            AuditEvent {
                action: "admins.bootstrap",
                target_kind: "admins",
                target_id: &owner.user_id,
                reason: "Authenticated initial owner configured by the operator",
                from_state: None,
                to_state: Some("owner"),
            },
        )
        .await?;
    }
    sqlx::query(
        "INSERT INTO control_stepups(token_hash,factor_id,expires_at) VALUES(?,?,unixepoch()+?)
         ON CONFLICT(token_hash) DO UPDATE SET factor_id=excluded.factor_id,expires_at=excluded.expires_at",
    ).bind(hash.as_slice()).bind(&verified_factor).bind(GRANT_SECONDS).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true,"expires_in":GRANT_SECONDS})))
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
  'active_console_sessions',(SELECT count(*) FROM control_stepups c
    JOIN sessions s ON s.token_hash=c.token_hash JOIN mfa_factors f ON f.user_id=s.user_id AND f.id=c.factor_id
    WHERE s.user_id=u.id AND min(s.expires_at,c.expires_at)>unixepoch()))";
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
        return Err(denied());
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
                 WHERE u.id=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
                 AND u.telegram_only=0 AND (u.email IS NULL OR u.email_verified=1)
                 AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id))",
            )
            .bind(&target)
            .fetch_one(&mut **tx)
            .await?;
            if eligible != 1 {
                return Err(conflict("control_target_requires_password_and_mfa"));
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
            let count = sqlx::query(
                "DELETE FROM control_stepups WHERE token_hash IN (SELECT token_hash FROM sessions WHERE user_id=?)",
            ).bind(&target).execute(&mut **tx).await?.rows_affected();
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use std::sync::Arc;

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

    #[tokio::test]
    async fn fenced_sessions_and_atomic_append_only_audit() {
        let dir = std::env::temp_dir().join(format!("velora-control-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let db = core::open(&dir.join("disposable.sqlite3")).await.unwrap();
        let app = App {
            db: db.clone(),
            hosts: Arc::new(vec!["bank.example.test".into()]),
            password_slots: Arc::new(tokio::sync::Semaphore::new(1)),
            bank_host: Some("bank.example.test".into()),
            landing_host: None,
            services: Default::default(),
            mfa_key: Some([9; 32]),
        };
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("bank.example.test"));
        assert!(matches!(
            actor(&app, &h).await,
            Err(ApiError(StatusCode::UNAUTHORIZED, _))
        ));
        let r = core::auth::register_user(&db, "test_staff", "synthetic-passphrase".into())
            .await
            .unwrap();
        let token = r["token"].as_str().unwrap();
        let hash = Sha256::digest(token.as_bytes());
        h.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("{}={token}", browser::SESSION)).unwrap(),
        );
        assert!(matches!(
            actor(&app, &h).await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        let user_id: String =
            sqlx::query_scalar("SELECT id FROM users WHERE username='test_staff'")
                .fetch_one(&db)
                .await
                .unwrap();
        let factor = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO mfa_factors(user_id,id,sealed,last_counter) VALUES(?,?,zeroblob(48),0)",
        )
        .bind(&user_id)
        .bind(&factor)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO control_memberships(user_id,role) VALUES(?,'owner')")
            .bind(&user_id)
            .execute(&db)
            .await
            .unwrap();
        assert!(matches!(
            actor(&app, &h).await,
            Err(ApiError(StatusCode::FORBIDDEN, "control_step_up_required"))
        ));
        sqlx::query("INSERT INTO control_stepups VALUES(?,?,unixepoch()+299)")
            .bind(hash.as_slice())
            .bind(&factor)
            .execute(&db)
            .await
            .unwrap();
        let owner = actor(&app, &h).await.unwrap();
        assert_eq!(owner.user_id, user_id);
        let mut tx = db.begin().await.unwrap();
        assert!(matches!(
            require_mutation(&app, &mut tx, &h, "admins.grant").await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://merchant.example.test"),
        );
        assert!(matches!(
            require_mutation(&app, &mut tx, &h, "admins.grant").await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://bank.example.test"),
        );
        assert!(matches!(
            require_mutation(&app, &mut tx, &h, "admins.grant").await,
            Err(ApiError(StatusCode::FORBIDDEN, "control_csrf"))
        ));
        h.insert("x-csrf-token", HeaderValue::from_str(owner.csrf()).unwrap());
        let owner = require_mutation(&app, &mut tx, &h, "admins.grant")
            .await
            .unwrap();
        let action = || AuditEvent {
            action: "admins.test",
            target_kind: "admins",
            target_id: &user_id,
            reason: "synthetic check",
            from_state: None,
            to_state: Some("owner"),
        };
        append_audit(&mut tx, &owner, action()).await.unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(
            list(&db, "audit", "synthetic", 1, "")
                .await
                .unwrap()
                .unwrap()["total"],
            0
        );
        let mut tx = db.begin().await.unwrap();
        append_audit(&mut tx, &owner, action()).await.unwrap();
        tx.commit().await.unwrap();
        let audit = list(&db, "audit", "synthetic", 1, "")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(audit["total"], 1);
        let entry = audit["rows"][0]["id"].as_str().unwrap();
        assert_eq!(
            detail(&db, "audit", entry).await.unwrap().unwrap()["record"]["to_state"],
            "owner"
        );
        assert!(
            sqlx::query("UPDATE control_audit SET reason='rewritten'")
                .execute(&db)
                .await
                .is_err()
        );
        assert!(
            sqlx::query("DELETE FROM control_audit")
                .execute(&db)
                .await
                .is_err()
        );
        assert!(
            sqlx::query("INSERT OR REPLACE INTO control_audit SELECT * FROM control_audit")
                .execute(&db)
                .await
                .is_err()
        );
        assert_eq!(
            list(&db, "admins", "test_staff", 1, "username")
                .await
                .unwrap()
                .unwrap()["rows"][0]["active_console_sessions"],
            1
        );
        sqlx::query("UPDATE control_memberships SET role='auditor' WHERE user_id=?")
            .bind(&user_id)
            .execute(&db)
            .await
            .unwrap();
        assert!(matches!(
            actor(&app, &h).await,
            Err(ApiError(StatusCode::FORBIDDEN, "control_step_up_required"))
        ));
        sqlx::query("DELETE FROM mfa_factors WHERE user_id=?")
            .bind(&user_id)
            .execute(&db)
            .await
            .unwrap();
        assert!(matches!(
            actor(&app, &h).await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        drop(app);
        db.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
