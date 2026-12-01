use super::*;
use axum::extract::{Path, Query};

fn owner_token(h: &HeaderMap) -> Api<&str> {
    let t=h.get(header::AUTHORIZATION).and_then(|v|v.to_str().ok()).and_then(|s|s.strip_prefix("Bearer ")).ok_or_else(unauthorized)?;
    if t.len()!=69||!t.starts_with("vown_")||!t[5..].bytes().all(|b|b.is_ascii_hexdigit()){return Err(unauthorized());}
    Ok(t)
}
pub(crate) async fn owner_id(app:&App,token:&str)->Api<i64>{
    if mini::launch_url(app).is_none(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_disabled"));}
    let id=core::telegram::owner_identity(&app.db,token).await?;
    if !owner::permitted(id){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    Ok(id)
}
// A regular Mini App token can discover the admin launch button, but cannot
// read administration data or perform mutations.
pub(crate) async fn linked_admin_id(app:&App,token:&str)->Api<i64>{
    if token.len()!=70||!token.starts_with("vmini_")||!token[6..].bytes().all(|b|b.is_ascii_hexdigit()){return Err(unauthorized());}
    let id:Option<i64>=sqlx::query_scalar("SELECT l.telegram_id FROM mini_sessions s JOIN telegram_links l ON l.user_id=s.user_id JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL AND u.email_verified=1").bind(Sha256::digest(token.as_bytes()).to_vec()).fetch_optional(&app.db).await?;
    let id=id.ok_or_else(unauthorized)?;
    if !owner::linked_permitted(app,id).await?{return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    Ok(id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AdminInit { init_data:String }
pub(crate) async fn exchange(State(app):State<App>,Json(b):Json<AdminInit>)->Api<Json<Value>>{
    if mini::launch_url(&app).is_none(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"mini_disabled"));}
    let bot=telegram::bot_token().ok_or_else(unauthorized)?;
    let (id,_)=core::telegram::verify_init(&b.init_data,&bot)?;
    if !owner::permitted(id){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    Ok(Json(core::telegram::owner_exchange(&app.db,&b.init_data,&bot,id).await?))
}
pub(crate) async fn overview(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:overview:{id}"), 60).await?;
    let raw: String = sqlx::query_scalar("SELECT json_object(
        'users',(SELECT count(*) FROM users WHERE deleted_at IS NULL),
        'deleted',(SELECT count(*) FROM users WHERE deleted_at IS NOT NULL),
        'suspended',(SELECT count(*) FROM admin_suspensions a JOIN users u ON u.id=a.user_id WHERE u.deleted_at IS NULL),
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

#[derive(Deserialize)]
pub(crate) struct UserQuery { page:Option<u32>, q:Option<String> }
const USER_JSON:&str="json_object('id',x.id,'username',x.username,'email',x.email,
    'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',x.created_at,'unixepoch'),
    'email_verified',json(CASE WHEN x.email_verified THEN 'true' ELSE 'false' END),
    'deletion_due_at',CASE WHEN x.deletion_due_at IS NOT NULL THEN strftime('%Y-%m-%dT%H:%M:%SZ',x.deletion_due_at,'unixepoch') END,
    'deleted',json(CASE WHEN x.deleted_at IS NOT NULL THEN 'true' ELSE 'false' END),
    'balance_minor',(SELECT CAST(COALESCE(sum(balance),0) AS TEXT) FROM account_balances WHERE owner_id=x.id AND kind='deposit' AND currency='SIM:VLR'),
    'telegram',(SELECT telegram_id FROM telegram_links WHERE user_id=x.id),
    'suspended',json(CASE WHEN EXISTS(SELECT 1 FROM admin_suspensions WHERE user_id=x.id) THEN 'true' ELSE 'false' END),
    'sessions',(SELECT count(*) FROM sessions WHERE user_id=x.id AND expires_at>unixepoch()),
    'mini_sessions',(SELECT count(*) FROM mini_sessions WHERE user_id=x.id AND expires_at>unixepoch()),
    'api_keys',(SELECT count(*) FROM developer_keys WHERE user_id=x.id AND revoked_at IS NULL AND expires_at>unixepoch()))";
pub(crate) async fn user_list(app:&App,page:u32,q:&str,size:u32)->Api<Value>{
    if page>100000 || q.chars().count()>128 || !(1..=50).contains(&size){return Err(bad("invalid_action"));}
    let filter="instr(lower(username),lower(?1))>0 OR instr(lower(COALESCE(email,'')),lower(?1))>0 OR id=?1 OR EXISTS(SELECT 1 FROM telegram_links l WHERE l.user_id=users.id AND CAST(l.telegram_id AS TEXT)=?1)";
    let sql=format!("SELECT {USER_JSON} FROM (SELECT * FROM users WHERE {filter} ORDER BY created_at DESC,id DESC LIMIT ?2 OFFSET ?3) x");
    let rows:Vec<String>=sqlx::query_scalar(&sql).bind(q).bind(i64::from(size)).bind(i64::from(page)*i64::from(size)).fetch_all(&app.db).await?;
    let total:i64=sqlx::query_scalar(&format!("SELECT count(*) FROM users WHERE {filter}")).bind(q).fetch_one(&app.db).await?;
    let items=rows.iter().map(|s|json_text(s).map(|v|with_protection(v.0))).collect::<Api<Vec<_>>>()?;
    Ok(json!({"items":items,"total":total,"page":page,"size":size}))
}
fn with_protection(mut v:Value)->Value{
    v["protected"]=json!(v["telegram"].as_i64().is_some_and(owner::permitted));v
}
pub(crate) async fn user_detail(app:&App,user:&str)->Api<Value>{
    let user=Uuid::parse_str(user).map_err(|_|bad("invalid_action"))?.to_string();
    let raw:Option<String>=sqlx::query_scalar(&format!("SELECT {USER_JSON} FROM users x WHERE x.id=?")).bind(&user).fetch_optional(&app.db).await?;
    Ok(with_protection(json_text(&raw.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?)?.0))
}
pub(crate) async fn user_change(app:&App,actor:i64,user:&str,action:&str)->Api<Value>{
    if !owner::permitted(actor){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    throttle(app,&format!("admin:user-change:{actor}"),15).await?;
    let user=Uuid::parse_str(user).map_err(|_|bad("invalid_action"))?.to_string();
    let mut tx=app.db.begin().await?;
    let row:Option<(Option<i64>,)>=sqlx::query_as("SELECT (SELECT telegram_id FROM telegram_links WHERE user_id=users.id) FROM users WHERE id=? AND deleted_at IS NULL").bind(&user).fetch_optional(&mut *tx).await?;
    let (tid,)=row.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
    if tid.is_some_and(owner::permitted){return Err(ApiError(StatusCode::FORBIDDEN,"protected_admin"));}
    let mut sessions=0u64;let mut mini=0u64;let mut keys=0u64;
    match action{
        "unsuspend"=>{sqlx::query("DELETE FROM admin_suspensions WHERE user_id=?").bind(&user).execute(&mut *tx).await?;},
        "suspend"|"revoke_sessions"|"revoke_all"=>{
            if action=="suspend"{sqlx::query("INSERT INTO admin_suspensions(user_id,telegram_admin_id) VALUES(?,?) ON CONFLICT(user_id) DO NOTHING").bind(&user).bind(actor).execute(&mut *tx).await?;}
            sessions=sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(&user).execute(&mut *tx).await?.rows_affected();
            mini=sqlx::query("DELETE FROM mini_sessions WHERE user_id=?").bind(&user).execute(&mut *tx).await?.rows_affected();
            if matches!(action,"suspend"|"revoke_all"){keys=sqlx::query("UPDATE developer_keys SET revoked_at=unixepoch() WHERE user_id=? AND revoked_at IS NULL").bind(&user).execute(&mut *tx).await?.rows_affected();
                sqlx::query("DELETE FROM telegram_oidc_grants WHERE telegram_id IN (SELECT telegram_id FROM telegram_links WHERE user_id=?)").bind(&user).execute(&mut *tx).await?;
            }
        },
        "revoke_mini"=>{
            sessions=sqlx::query("DELETE FROM sessions WHERE token_hash IN (SELECT b.token_hash FROM mini_bank_sessions b JOIN mini_sessions s ON s.token_hash=b.mini_token_hash WHERE s.user_id=?)").bind(&user).execute(&mut *tx).await?.rows_affected();
            mini=sqlx::query("DELETE FROM mini_sessions WHERE user_id=?").bind(&user).execute(&mut *tx).await?.rows_affected();
        },
        "revoke_keys"=>{keys=sqlx::query("UPDATE developer_keys SET revoked_at=unixepoch() WHERE user_id=? AND revoked_at IS NULL").bind(&user).execute(&mut *tx).await?.rows_affected();},
        _=>return Err(bad("invalid_action"))
    }
    sqlx::query("INSERT INTO admin_user_events(telegram_admin_id,user_id,action,sessions,mini_sessions,api_keys) VALUES(?,?,?,?,?,?)")
        .bind(actor).bind(&user).bind(action).bind(sessions as i64).bind(mini as i64).bind(keys as i64).execute(&mut *tx).await?;
    tx.commit().await?;
    tracing::info!(telegram_admin_id=actor,target_user_id=%user,action,sessions,mini,keys,"admin user access revoked");
    Ok(json!({"ok":true,"sessions":sessions,"mini_sessions":mini,"api_keys":keys}))
}
pub(crate) async fn users(State(app):State<App>,h:HeaderMap,Query(q):Query<UserQuery>)->Api<Json<Value>>{
    let id=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:users:{id}"),60).await?;
    Ok(Json(user_list(&app,q.page.unwrap_or(0),q.q.as_deref().unwrap_or("").trim(),20).await?))
}
pub(crate) async fn user(State(app):State<App>,h:HeaderMap,Path(id):Path<String>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:user:{actor}"),60).await?;
    Ok(Json(user_detail(&app,&id).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UserAction { confirm:bool }
pub(crate) async fn change_user(State(app):State<App>,h:HeaderMap,Path((id,action)):Path<(String,String)>,Json(b):Json<UserAction>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    Ok(Json(user_change(&app,actor,&id,&action).await?))
}
pub(crate) async fn audit_list(app:&App,page:u32,size:u32)->Api<Value>{
    if page>100000 || !(1..=50).contains(&size){return Err(bad("invalid_action"));}
    let rows:Vec<String>=sqlx::query_scalar("SELECT json_object('actor',e.telegram_admin_id,'user_id',e.user_id,'username',u.username,'action',e.action,'sessions',e.sessions,'mini_sessions',e.mini_sessions,'api_keys',e.api_keys,'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',e.created_at,'unixepoch')) FROM admin_user_events e JOIN users u ON u.id=e.user_id ORDER BY e.seq DESC LIMIT ? OFFSET ?").bind(i64::from(size)).bind(i64::from(page)*i64::from(size)).fetch_all(&app.db).await?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM admin_user_events").fetch_one(&app.db).await?;
    let items=rows.iter().map(|s|json_text(s).map(|v|v.0)).collect::<Api<Vec<_>>>()?;
    Ok(json!({"items":items,"total":total,"page":page,"size":size}))
}
pub(crate) async fn audit(State(app):State<App>,h:HeaderMap,Query(q):Query<UserQuery>)->Api<Json<Value>>{
    let id=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:audit:{id}"),30).await?;
    Ok(Json(audit_list(&app,q.page.unwrap_or(0),20).await?))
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
