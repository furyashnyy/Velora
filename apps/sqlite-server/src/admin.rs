use super::*;
use axum::extract::Path;

fn owner_token(h: &HeaderMap) -> Api<&str> {
    let t=bearer(h)?;
    if t.len()!=70||!t.starts_with("vmini_")||!t[6..].bytes().all(|b|b.is_ascii_hexdigit()){return Err(unauthorized());}
    Ok(t)
}

pub(crate) async fn owner_id(app:&App,token:&str)->Api<i64>{
    if mini::launch_url(app).is_none(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_disabled"));}
    if token.len()!=70||!token.starts_with("vmini_")||!token[6..].bytes().all(|b|b.is_ascii_hexdigit()){return Err(unauthorized());}
    let id:Option<i64>=sqlx::query_scalar("SELECT l.telegram_id FROM mini_sessions s JOIN telegram_links l ON l.user_id=s.user_id JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL AND u.email_verified=1").bind(Sha256::digest(token.as_bytes()).to_vec()).fetch_optional(&app.db).await?;
    let id=id.ok_or_else(unauthorized)?;
    if !owner::linked_permitted(app,id).await?{return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    Ok(id)
}

pub(crate) async fn overview(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:overview:{id}"), 60).await?;
    let raw: String = sqlx::query_scalar("SELECT json_object(
        'users',(SELECT count(*) FROM users WHERE deleted_at IS NULL),
        'deleted',(SELECT count(*) FROM users WHERE deleted_at IS NOT NULL),
        'pending_deletion',(SELECT count(*) FROM users WHERE deletion_due_at IS NOT NULL AND deleted_at IS NULL),
        'sessions',(SELECT count(*) FROM sessions WHERE expires_at>unixepoch()),
        'accounts',(SELECT count(*) FROM accounts),
        'deposits_minor',(SELECT CAST(COALESCE(sum(balance),0) AS TEXT) FROM account_balances WHERE kind='deposit' AND currency='SIM:VLR'),
        'journals',(SELECT count(*) FROM journal),
        'outbox',(SELECT count(*) FROM outbox),
        'cards',(SELECT count(*) FROM virtual_cards),
        'companies',(SELECT count(*) FROM companies),
        'banks',(SELECT count(*) FROM institutions WHERE kind='commercial_bank'),
        'version',?1,
        'as_of',strftime('%Y-%m-%dT%H:%M:%SZ','now'))")
        .bind(env!("CARGO_PKG_VERSION")).fetch_one(&app.db).await?;
    Ok(json_text(&raw)?)
}

pub(crate) async fn users(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:users:{id}"), 30).await?;
    let raw: String = sqlx::query_scalar("SELECT json_object('items',json(COALESCE((
        SELECT json_group_array(json_object(
          'username',x.username,'email',x.email,'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',x.created_at,'unixepoch'),
          'email_verified',json(CASE WHEN x.email_verified THEN 'true' ELSE 'false' END),
          'deletion_due_at',CASE WHEN x.deletion_due_at IS NOT NULL THEN strftime('%Y-%m-%dT%H:%M:%SZ',x.deletion_due_at,'unixepoch') END,
          'deleted',json(CASE WHEN x.deleted_at IS NOT NULL THEN 'true' ELSE 'false' END),
          'balance_minor',(SELECT CAST(COALESCE(sum(balance),0) AS TEXT) FROM account_balances WHERE owner_id=x.id AND kind='deposit' AND currency='SIM:VLR'),
          'telegram',(SELECT telegram_id FROM telegram_links WHERE user_id=x.id)
        )) FROM (SELECT * FROM users ORDER BY created_at DESC,id DESC LIMIT 50) x),'[]')),'as_of',strftime('%Y-%m-%dT%H:%M:%SZ','now'))").fetch_one(&app.db).await?;
    Ok(json_text(&raw)?)
}

pub(crate) async fn finance(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:finance:{id}"), 30).await?;
    let raw: String = sqlx::query_scalar("SELECT json_object(
        'currencies',json(COALESCE((SELECT json_group_array(json_object('currency',currency,'balance_minor',CAST(total AS TEXT))) FROM (SELECT currency,sum(balance) AS total FROM account_balances WHERE kind='deposit' GROUP BY currency ORDER BY currency)),'[]')),
        'transfers',(SELECT count(*) FROM transfers),
        'rtgs',(SELECT count(*) FROM rtgs_transfers),
        'payments',(SELECT count(*) FROM payment_intents),
        'cards',(SELECT count(*) FROM virtual_cards),
        'companies',(SELECT count(*) FROM companies),
        'outbox',(SELECT count(*) FROM outbox),
        'as_of',strftime('%Y-%m-%dT%H:%M:%SZ','now'))").fetch_one(&app.db).await?;
    Ok(json_text(&raw)?)
}

pub(crate) async fn jobs(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:jobs:{id}"), 30).await?;
    Ok(Json(core::maintenance::status(&app.db).await?))
}

pub(crate) async fn schema(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:schema:{id}"), 30).await?;
    let raw: String = sqlx::query_scalar("SELECT json_object('version',max(version),'applied',count(*),'failed',count(*) FILTER(WHERE NOT success),'as_of',strftime('%Y-%m-%dT%H:%M:%SZ','now')) FROM _sqlx_migrations").fetch_one(&app.db).await?;
    Ok(json_text(&raw)?)
}

pub(crate) async fn action(State(app): State<App>, Path(action): Path<String>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:action:{id}"), 10).await?;
    let result = match action.as_str() {
        "maintenance" => {
            let mut done = Vec::new();
            for _ in 0..5 {
                match core::maintenance::run_due(&app.db).await? { Some(v) => done.push(v), None => break }
            }
            json!({"ok": true, "ran": done})
        }
        "cleanup" => {
            let (sessions, events, attempts) = core::security::cleanup(&app.db).await?;
            core::auth::cleanup(&app.db).await?;
            json!({"ok": true, "sessions": sessions, "events": events, "attempts": attempts})
        }
        "purge" => json!({"ok": true, "accounts": core::account::purge_due(&app.db).await?}),
        _ => return Err(bad("invalid_action")),
    };
    tracing::info!(telegram_owner_id = id, action = action.as_str(), "owner Mini App action");
    Ok(Json(result))
}
