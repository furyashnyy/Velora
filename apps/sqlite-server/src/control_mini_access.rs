//! The console is a Telegram Mini App. Ordinary browser, bank and Mini-bank
//! credentials cannot substitute for this purpose-specific, short-lived session.
use super::{Api, ApiError, App, browser, core, password_permit, throttle};
use crate::control_access::{AuditEvent, ControlActor, append_audit, configured_owner_telegram};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use ring::{hmac, rand::{SecureRandom, SystemRandom}};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, Transaction};
use std::collections::BTreeSet;

const TTL: i64 = 300;
const COOKIE: &str = "__Host-velora_control";
const ENTRY_COOKIE: &str = "__Host-velora_control_entry";
const ENTRY_TTL: u64 = 300;
const ELIGIBLE: &str = "
 SELECT u.id,u.username,m.role,f.id FROM telegram_links l
 JOIN users u ON u.id=l.user_id
 JOIN mfa_factors f ON f.user_id=u.id
 JOIN mini_consents c ON c.user_id=u.id
 LEFT JOIN control_memberships m ON m.user_id=u.id
 WHERE l.telegram_id=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
 AND u.telegram_only=0 AND u.email IS NOT NULL AND u.email_verified=1
 AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)";
type Identity = (String, String, Option<String>, String);

fn denied() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "forbidden")
}
fn step_up_required() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "control_step_up_required")
}

fn trusted_bank_host<'a>(app: &App, h: &'a HeaderMap) -> Api<&'a str> {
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
    Ok(host)
}
fn same_origin(app: &App, h: &HeaderMap) -> Api<()> {
    let host = trusted_bank_host(app, h)?;
    if !h.contains_key(header::ORIGIN) || !browser::same_origin(h, host) {
        return Err(denied());
    }
    Ok(())
}
fn session_token(h: &HeaderMap) -> Api<&str> {
    if h.contains_key(header::AUTHORIZATION) {
        return Err(denied());
    }
    browser::cookie(h, COOKIE)
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(step_up_required)
}
fn digest(context: &[u8], data: &[u8]) -> Vec<u8> {
    let mut sha = Sha256::new();
    sha.update(context);
    sha.update(data);
    sha.finalize().to_vec()
}
fn token_hash(token: &str) -> Vec<u8> {
    digest(b"velora:control-mini-token:v1:", token.as_bytes())
}
fn csrf_for(token: &str) -> String {
    digest(b"velora:control-mini-csrf:v1:", token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn cookie(value: &str, age: i64) -> HeaderValue {
    // Partitioning lets Telegram Web's allowed frame keep its own session,
    // without sharing it with an unrelated top-level browser context.
    HeaderValue::from_str(&format!(
        "{COOKIE}={value}; Secure; HttpOnly; SameSite=None; Partitioned; Path=/; Max-Age={age}"
    ))
    .expect("generated cookie value")
}

fn key_available(app: &App) -> bool {
    app.mfa_key.is_some() && crate::telegram::bot_token().is_some()
}

async fn bootstrap_available(app: &App, telegram_id: i64) -> Api<bool> {
    if configured_owner_telegram() != Some(telegram_id) {
        return Ok(false);
    }
    let unavailable:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM control_bootstrap) OR EXISTS(SELECT 1 FROM control_memberships)")
        .fetch_one(&app.db).await?;
    Ok(unavailable == 0)
}

pub(crate) async fn eligible_telegram(app: &App, id: i64) -> bool {
    // Menu visibility only; does not create a session or prove a caller's identity.
    if id <= 0 || !key_available(app) {
        return false;
    }
    match sqlx::query_as::<_, Identity>(ELIGIBLE)
        .bind(id)
        .fetch_optional(&app.db)
        .await
    {
        Ok(Some((_, _, role, _))) => {
            role.is_some() || bootstrap_available(app, id).await.unwrap_or(false)
        }
        _ => false,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MenuLaunch {
    init_data: String,
}

pub(crate) async fn menu(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<MenuLaunch>,
) -> Api<Json<serde_json::Value>> {
    same_origin(&app, &h)?;
    let bot = crate::telegram::bot_token().ok_or_else(denied)?;
    let (telegram_id, _) =
        core::telegram::verify_init(&input.init_data, &bot).map_err(|_| denied())?;
    // A verified, current Telegram launch is required even for the menu hint.
    // The hint never returns credentials or bypasses the separate step-up.
    let identity: Option<(bool, bool, bool, bool, bool)> = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM control_memberships m WHERE m.user_id=u.id),
         u.email IS NOT NULL AND u.email_verified=1, u.telegram_only=0,
         EXISTS(SELECT 1 FROM mfa_factors f WHERE f.user_id=u.id),
         EXISTS(SELECT 1 FROM mini_consents c WHERE c.user_id=u.id)
         FROM telegram_links l JOIN users u ON u.id=l.user_id
         WHERE l.telegram_id=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
         AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)",
    )
    .bind(telegram_id)
    .fetch_optional(&app.db)
    .await?;
    let bootstrap = bootstrap_available(&app, telegram_id).await?;
    let setup = match identity {
        None if bootstrap => Some("link_telegram"),
        Some((member, email, password, mfa, consent)) if member || bootstrap => {
            if !email { Some("verify_email") }
            else if !password { Some("set_password") }
            else if !mfa { Some("enable_mfa") }
            else if !consent { Some("enable_mini") }
            else { return Ok(Json(json!({"visible":true,"setup":null}))); }
        }
        _ => return Ok(Json(json!({"visible":false}))),
    };
    Ok(Json(json!({"visible":true,"setup":setup})))
}

fn entry_key(key: &[u8; 32]) -> hmac::Key {
    let root = hmac::Key::new(hmac::HMAC_SHA256, key);
    let derived = hmac::sign(&root, b"velora:control-mini-entry:v1");
    hmac::Key::new(hmac::HMAC_SHA256, derived.as_ref())
}

fn unix_time() -> Option<u64> {
    Some(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs())
}

fn entry_id(key: &[u8; 32], value: &str, now: u64) -> Option<i64> {
    let (claims, signature) = value.split_once('~')?;
    if claims.len() > 42 || signature.len() != 64 || !signature.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let raw = (0..64).step_by(2)
        .map(|offset| u8::from_str_radix(&signature[offset..offset+2], 16))
        .collect::<Result<Vec<_>, _>>().ok()?;
    hmac::verify(&entry_key(key), claims.as_bytes(), &raw).ok()?;
    let (id, issued) = claims.split_once('.')?;
    let (id, issued) = (id.parse::<i64>().ok()?, issued.parse::<u64>().ok()?);
    (id > 0 && now.checked_sub(issued)? < ENTRY_TTL).then_some(id)
}

pub(crate) async fn page_allowed(app: &App, h: &HeaderMap) -> bool {
    let Some(key) = &app.mfa_key else { return false };
    let Some(value) = browser::cookie(h, ENTRY_COOKIE) else { return false };
    let Some(id) = unix_time().and_then(|now| entry_id(key, value, now)) else { return false };
    eligible_telegram(app, id).await
}

pub(crate) async fn enter(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<MenuLaunch>,
) -> Api<Response> {
    let hidden = || ApiError(StatusCode::NOT_FOUND, "not_found");
    same_origin(&app, &h).map_err(|_| hidden())?;
    let bot = crate::telegram::bot_token().ok_or_else(hidden)?;
    let (id, _) = core::telegram::verify_init(&input.init_data, &bot).map_err(|_| hidden())?;
    if !eligible_telegram(&app, id).await { return Err(hidden()); }
    let key = app.mfa_key.as_ref().ok_or_else(hidden)?;
    let claims = format!("{id}.{}", unix_time().ok_or_else(hidden)?);
    let signature: String = hmac::sign(&entry_key(key), claims.as_bytes()).as_ref()
        .iter().map(|b| format!("{b:02x}")).collect();
    // This cookie opens only the HTML login shell, not any control API.
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_str(&format!(
        "{ENTRY_COOKIE}={claims}~{signature}; Secure; HttpOnly; SameSite=None; Partitioned; Path=/; Max-Age={ENTRY_TTL}"
    )).expect("generated cookie value"));
    Ok(response)
}

async fn load(tx: &mut Transaction<'_, Sqlite>, token: &str) -> Api<ControlActor> {
    let hash = token_hash(token);
    let row: Option<(String, String, String, i64)> = sqlx::query_as(
        "SELECT u.id,u.username,m.role,s.expires_at FROM control_mini_sessions s
         JOIN users u ON u.id=s.user_id JOIN control_memberships m ON m.user_id=u.id
         JOIN mfa_factors f ON f.user_id=u.id AND f.id=s.factor_id
         JOIN telegram_links l ON l.user_id=u.id AND l.telegram_id=s.telegram_id
         JOIN mini_consents c ON c.user_id=u.id
         WHERE s.token_hash=? AND s.expires_at>unixepoch()
         AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL AND u.telegram_only=0
         AND u.email IS NOT NULL AND u.email_verified=1
         AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)",
    )
    .bind(hash)
    .fetch_optional(&mut **tx)
    .await?;
    let (user_id, label, role, expires_at) = row.ok_or_else(step_up_required)?;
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
        expires_at,
    })
}

pub(crate) async fn actor(app: &App, h: &HeaderMap) -> Api<ControlActor> {
    trusted_bank_host(app, h)?;
    if !key_available(app) {
        return Err(denied());
    }
    let token = session_token(h)?;
    let mut tx = app.db.begin().await?;
    let actor = load(&mut tx, token).await?;
    tx.commit().await?;
    Ok(actor)
}

pub(crate) async fn require_mutation(
    app: &App,
    tx: &mut Transaction<'_, Sqlite>,
    h: &HeaderMap,
    permission: &str,
) -> Api<ControlActor> {
    same_origin(app, h)?;
    if !key_available(app) {
        return Err(denied());
    }
    let actor = load(tx, session_token(h)?).await?;
    if !actor.allows(permission) {
        return Err(denied());
    }
    verify_csrf(&actor, h)?;
    Ok(actor)
}

fn verify_csrf(actor: &ControlActor, h: &HeaderMap) -> Api<()> {
    let provided = h.get("x-csrf-token").and_then(|v| v.to_str().ok());
    if !provided.is_some_and(|value| {
        value.len() == 64
            && Sha256::digest(value.as_bytes()) == Sha256::digest(actor.csrf().as_bytes())
    }) {
        return Err(ApiError(StatusCode::FORBIDDEN, "control_csrf"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StepUp {
    init_data: String,
    password: String,
    code: String,
}

pub(crate) async fn step_up(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<StepUp>,
) -> Api<Response> {
    let bot = crate::telegram::bot_token().ok_or_else(denied)?;
    step_up_with_bot(&app, &h, input, &bot).await
}

async fn step_up_with_bot(app: &App, h: &HeaderMap, input: StepUp, bot: &str) -> Api<Response> {
    same_origin(app, h)?;
    if h.contains_key(header::AUTHORIZATION) {
        return Err(denied());
    }
    let key = app.mfa_key.as_ref().ok_or_else(denied)?;
    let (telegram_id, signed_hash) =
        core::telegram::verify_init(&input.init_data, bot).map_err(|_| denied())?;
    let (user_id, _, current_role, _): Identity = sqlx::query_as(ELIGIBLE)
        .bind(telegram_id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(denied)?;
    if current_role.is_none() && !bootstrap_available(app, telegram_id).await? {
        return Err(denied());
    }
    throttle(app, "control-mini-step-up:global", 60).await?;
    throttle(app, &format!("control-mini-step-up:{user_id}"), 5).await?;
    let _permit = password_permit(app)?;
    let proof = core::auth::prepare_control_password(&app.db, &user_id, input.password).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1")
        .execute(&mut *tx)
        .await?;
    let (current_user, label, role, factor_id): Identity = sqlx::query_as(ELIGIBLE)
        .bind(telegram_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(denied)?;
    if current_user != user_id || current_role != role {
        return Err(denied());
    }

    sqlx::query("DELETE FROM control_mini_proofs WHERE expires_at<=unixepoch()")
        .execute(&mut *tx)
        .await?;
    let proof_hash = digest(b"velora:control-mini-proof:v1:", &signed_hash);
    if sqlx::query(
        "INSERT INTO control_mini_proofs VALUES(?,unixepoch()+360) ON CONFLICT DO NOTHING",
    )
    .bind(proof_hash)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        != 1
    {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "control_mini_launch_replayed",
        ));
    }
    let factor = core::auth::consume_control_mini_totp(
        &mut tx,
        telegram_id,
        &user_id,
        Some(key),
        proof,
        &input.code,
    )
    .await?;
    if factor != factor_id {
        return Err(denied());
    }

    if role.is_none() {
        if configured_owner_telegram() != Some(telegram_id) {
            return Err(denied());
        }
        let changed = sqlx::query(
            "INSERT INTO control_bootstrap(singleton,owner_user_id)
             SELECT 1,? WHERE NOT EXISTS(SELECT 1 FROM control_memberships)
             ON CONFLICT(singleton) DO NOTHING",
        )
        .bind(&user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(denied());
        }
        sqlx::query("INSERT INTO control_memberships(user_id,role) VALUES(?,'owner')")
            .bind(&user_id)
            .execute(&mut *tx)
            .await?;
        let owner = ControlActor {
            user_id: user_id.clone(),
            label,
            role: "owner".into(),
            grants: BTreeSet::new(),
            csrf: String::new(),
            expires_at: 0,
        };
        append_audit(
            &mut tx,
            &owner,
            AuditEvent {
                action: "admins.bootstrap",
                target_kind: "admins",
                target_id: &user_id,
                reason: "Authenticated initial owner configured by the operator",
                from_state: None,
                to_state: Some("owner"),
            },
        )
        .await?;
    }

    let mut secret = [0u8; 32];
    SystemRandom::new().fill(&mut secret).map_err(|_| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "control_session_unavailable",
        )
    })?;
    let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("DELETE FROM control_mini_sessions WHERE expires_at<=unixepoch()")
        .execute(&mut *tx)
        .await?;
    if let Ok(old) = session_token(h) {
        sqlx::query("DELETE FROM control_mini_sessions WHERE token_hash=?")
            .bind(token_hash(old))
            .execute(&mut *tx)
            .await?;
    }
    let expires_at: i64 = sqlx::query_scalar(
        "INSERT INTO control_mini_sessions(token_hash,user_id,telegram_id,factor_id,expires_at)
         VALUES(?,?,?,?,unixepoch()+?) RETURNING expires_at",
    )
    .bind(token_hash(&token))
    .bind(user_id)
    .bind(telegram_id)
    .bind(factor)
    .bind(TTL)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut response =
        Json(json!({"ok":true,"expires_in":TTL,"expires_at":expires_at})).into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cookie(&token, TTL));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

pub(crate) async fn logout(State(app): State<App>, h: HeaderMap) -> Api<Response> {
    same_origin(&app, &h)?;
    let token = session_token(&h)?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1")
        .execute(&mut *tx)
        .await?;
    let actor = load(&mut tx, token).await?;
    verify_csrf(&actor, &h)?;
    sqlx::query("DELETE FROM control_mini_sessions WHERE token_hash=?")
        .bind(token_hash(token))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let mut response = Json(json!({"ok":true})).into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cookie("", 0));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::hmac;
    use std::{
        sync::Arc,
        time::{SystemTime, UNIX_EPOCH},
    };
    const BOT: &str = "123456:synthetic-test-only";
    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }
    fn signed(id: i64, auth_date: u64, example: &str) -> String {
        let user = json!({"id":id,"first_name":"Synthetic"}).to_string();
        let data = format!("auth_date={auth_date}\nquery_id={example}\nuser={user}");
        let material = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, b"WebAppData"),
            BOT.as_bytes(),
        );
        let hash = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, material.as_ref()),
            data.as_bytes(),
        );
        let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("auth_date", &auth_date.to_string())
            .append_pair("query_id", example)
            .append_pair("user", &user)
            .append_pair("hash", &hex)
            .finish()
    }
    fn otp(secret: &str, counter: u64) -> String {
        let (mut value, mut bits) = (0u32, 0);
        let mut seed = Vec::new();
        for ch in secret.bytes() {
            let code = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
                .iter()
                .position(|v| *v == ch)
                .unwrap() as u32;
            value = (value << 5) | code;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                seed.push((value >> bits) as u8);
            }
        }
        let hash = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &seed),
            &counter.to_be_bytes(),
        );
        let digest = hash.as_ref();
        let offset = (digest[19] & 0x0f) as usize;
        let number =
            u32::from_be_bytes(digest[offset..offset + 4].try_into().unwrap()) & 0x7fff_ffff;
        format!("{:06}", number % 1_000_000)
    }

    async fn staff(
        db: &sqlx::SqlitePool,
        key: &[u8; 32],
        name: &str,
        tg: i64,
        role: bool,
    ) -> (String, String) {
        const PASSWORD: &str = "a-synthetic-password";
        let registration = core::auth::register_user(db, name, PASSWORD.into())
            .await
            .unwrap();
        let hashed_bank_session =
            Sha256::digest(registration["token"].as_str().unwrap().as_bytes());
        let uid: String = sqlx::query_scalar("SELECT id FROM users WHERE username=?")
            .bind(name)
            .fetch_one(db)
            .await
            .unwrap();
        sqlx::query("UPDATE users SET email=?,email_verified=1 WHERE id=?")
            .bind(format!("{name}@example.test"))
            .bind(&uid)
            .execute(db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,?)")
            .bind(&uid)
            .bind(tg)
            .execute(db)
            .await
            .unwrap();
        let factor = core::auth::begin(
            db,
            hashed_bank_session.as_slice(),
            Some(key),
            PASSWORD.into(),
        )
        .await
        .unwrap();
        let secret = factor["secret"].as_str().unwrap().to_string();
        core::auth::activate(
            db,
            hashed_bank_session.as_slice(),
            Some(key),
            &otp(&secret, now() / 30),
        )
        .await
        .unwrap();
        // MFA activation intentionally revokes earlier Mini consent for password accounts.
        sqlx::query("INSERT INTO mini_consents(user_id) VALUES(?) ON CONFLICT DO NOTHING")
            .bind(&uid)
            .execute(db)
            .await
            .unwrap();
        if role {
            sqlx::query("INSERT INTO control_memberships(user_id,role) VALUES(?,'owner')")
                .bind(&uid)
                .execute(db)
                .await
                .unwrap();
        }
        (uid, secret)
    }
    #[test]
    fn entry_ticket_rejects_modified_and_expired_claims() {
        let key = [11; 32];
        let claims = "54321.1000";
        let signature: String = hmac::sign(&entry_key(&key), claims.as_bytes()).as_ref()
            .iter().map(|b| format!("{b:02x}")).collect();
        let ticket = format!("{claims}~{signature}");
        assert_eq!(entry_id(&key, &ticket, 1299), Some(54321));
        assert_eq!(entry_id(&key, &ticket, 1300), None);
        assert_eq!(entry_id(&key, &ticket, 999), None);
        assert_eq!(entry_id(&key, &ticket.replace("54321", "54322"), 1000), None);
        assert_eq!(entry_id(&[12; 32], &ticket, 1000), None);
    }
    #[tokio::test]
    async fn signed_mini_launch_is_scope_bound_and_only_used_once() {
        let dir =
            std::env::temp_dir().join(format!("velora-control-mini-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let db = core::open(&dir.join("test.sqlite")).await.unwrap();
        let key = [19; 32];
        let (uid, secret) = staff(&db, &key, "mini_staff", 54321, true).await;
        let (_, ordinary_secret) = staff(&db, &key, "ordinary_member", 54322, false).await;
        let app = App {
            db: db.clone(),
            hosts: Arc::new(vec!["bank.example.test".into()]),
            password_slots: Arc::new(tokio::sync::Semaphore::new(1)),
            bank_host: Some("bank.example.test".into()),
            landing_host: None,
            services: Default::default(),
            mfa_key: Some(key),
        };
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("bank.example.test"));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://bank.example.test"),
        );
        h.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("{}={}", browser::SESSION, "a".repeat(64))).unwrap(),
        );
        assert!(matches!(
            session_token(&h),
            Err(ApiError(StatusCode::FORBIDDEN, "control_step_up_required"))
        ));
        let bad_origin = {
            let mut other = h.clone();
            other.insert(
                header::ORIGIN,
                HeaderValue::from_static("https://example.test"),
            );
            other
        };
        let request = |init_data: String, code: String| StepUp {
            init_data,
            password: "a-synthetic-password".into(),
            code,
        };
        let now = now();
        let fresh = signed(54321, now, "staff-launch");
        let code = otp(&secret, now / 30 + 1);
        assert!(matches!(
            step_up_with_bot(&app, &bad_origin, request(fresh.clone(), code.clone()), BOT).await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        assert!(matches!(
            step_up_with_bot(
                &app,
                &h,
                request(signed(54321, now - 301, "old"), code.clone()),
                BOT
            )
            .await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        assert!(matches!(
            step_up_with_bot(
                &app,
                &h,
                request(fresh.clone(), code.clone()),
                "different-token"
            )
            .await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        assert!(matches!(
            step_up_with_bot(
                &app,
                &h,
                request(
                    signed(54322, now, "ordinary"),
                    otp(&ordinary_secret, now / 30 + 1)
                ),
                BOT
            )
            .await,
            Err(ApiError(StatusCode::FORBIDDEN, "forbidden"))
        ));
        let response = step_up_with_bot(&app, &h, request(fresh.clone(), code.clone()), BOT)
            .await
            .unwrap();
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(
            cookie.contains("HttpOnly")
                && cookie.contains("Partitioned")
                && cookie.contains("Secure")
        );
        let cookie_header = cookie.split(';').next().unwrap();
        h.insert(
            header::COOKIE,
            HeaderValue::from_str(cookie_header).unwrap(),
        );
        let token = session_token(&h).unwrap().to_owned();
        let mut tx = db.begin().await.unwrap();
        let actor = load(&mut tx, &token).await.unwrap();
        assert_eq!(actor.user_id, uid);
        assert!(actor.expires_at > now as i64);
        assert!(verify_csrf(&actor, &h).is_err());
        h.insert("x-csrf-token", HeaderValue::from_str(actor.csrf()).unwrap());
        assert!(verify_csrf(&actor, &h).is_ok());
        let cookie_as_bank = Sha256::digest(token.as_bytes());
        let bank_authorized: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sessions WHERE token_hash=?")
                .bind(cookie_as_bank.as_slice())
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(bank_authorized, 0);
        append_audit(
            &mut tx,
            &actor,
            AuditEvent {
                action: "admins.test",
                target_kind: "admins",
                target_id: &uid,
                reason: "Synthetic audit case",
                from_state: None,
                to_state: Some("owner"),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        for statement in [
            "UPDATE control_audit SET reason='rewritten'",
            "DELETE FROM control_audit",
            "INSERT OR REPLACE INTO control_audit SELECT * FROM control_audit",
        ] {
            assert!(sqlx::query(statement).execute(&db).await.is_err());
        }
        assert!(matches!(
            step_up_with_bot(&app, &h, request(fresh, code), BOT).await,
            Err(ApiError(
                StatusCode::FORBIDDEN,
                "control_mini_launch_replayed"
            ))
        ));
        sqlx::query("DELETE FROM mini_consents WHERE user_id=?")
            .bind(&uid)
            .execute(&db)
            .await
            .unwrap();
        let mut tx = db.begin().await.unwrap();
        assert!(matches!(
            load(&mut tx, &token).await,
            Err(ApiError(StatusCode::FORBIDDEN, "control_step_up_required"))
        ));
        tx.rollback().await.unwrap();
        drop(app);
        db.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
