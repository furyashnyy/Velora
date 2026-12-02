use super::*;
use axum::extract::{Path, Query};

pub(crate) fn owner_token(h: &HeaderMap) -> Api<&str> {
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
        'deleted',(SELECT count(*) FROM users WHERE deleted_at IS NOT NULL AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=users.id)),
        'suspended',(SELECT count(*) FROM admin_suspensions a JOIN users u ON u.id=a.user_id WHERE u.deleted_at IS NULL),
        'pending_deletion',(SELECT count(*) FROM users u WHERE u.deletion_due_at IS NOT NULL AND u.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)),
        'sessions',(SELECT count(*) FROM sessions WHERE expires_at>unixepoch()),
        'accounts',(SELECT count(*) FROM accounts),
        'deposits_minor',(SELECT CAST(COALESCE(sum(balance),0) AS TEXT) FROM account_balances WHERE kind='deposit' AND currency='SIM:VLR'),
        'journals',(SELECT count(*) FROM journal),
        'outbox',(SELECT count(*) FROM outbox),
        'cards',(SELECT count(*) FROM virtual_cards),
        'companies',(SELECT count(*) FROM companies),
        'banks',(SELECT count(*) FROM institutions WHERE kind='commercial_bank'),
        'bank_reviews',(SELECT count(*) FROM bank_applications WHERE status='under_review'),
        'support_queue',(SELECT count(*) FROM support_tickets WHERE status='open' AND agent_id IS NULL),
        'unverified',(SELECT count(*) FROM users u WHERE u.deleted_at IS NULL AND u.deletion_due_at IS NULL AND u.email_verified=0 AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)),
        'version',?1,
        'as_of',strftime('%Y-%m-%dT%H:%M:%SZ','now'))")
        .bind(env!("CARGO_PKG_VERSION")).fetch_one(&app.db).await?;
    let mut v=json_text(&raw)?.0;
    v["recovery_available"]=json!(email::recovery_enabled(&app) && owner::recovery_owner(id)
        && core::owner_recovery::eligible(&app.db,id).await?);
    Ok(Json(v))
}
pub(crate) async fn issue_recovery(State(app):State<App>,h:HeaderMap,Json(b):Json<UserAction>)->Api<Json<Value>>{
    if !email::recovery_enabled(&app){return Err(ApiError(StatusCode::NOT_FOUND,"not_found"));}
    let token=owner_token(&h)?;
    let owner=owner_id(&app,token).await?;
    if !owner::recovery_owner(owner){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    if !b.confirm{return Err(bad("confirmation_required"));}
    let code=core::owner_recovery::issue(&app.db,owner,token).await?;
    Ok(Json(json!({"code":code,"expires_in":core::owner_recovery::TTL})))
}

#[derive(Deserialize)]
pub(crate) struct UserQuery { page:Option<u32>, q:Option<String>, status:Option<String> }
const USER_JSON:&str="json_object('id',x.id,'username',x.username,'email',x.email,
    'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',x.created_at,'unixepoch'),
    'email_verified',json(CASE WHEN x.email_verified THEN 'true' ELSE 'false' END),
    'deletion_due_at',CASE WHEN x.deletion_due_at IS NOT NULL THEN strftime('%Y-%m-%dT%H:%M:%SZ',x.deletion_due_at,'unixepoch') END,
    'deleted',json(CASE WHEN x.deleted_at IS NOT NULL THEN 'true' ELSE 'false' END),
    'balance_minor',(SELECT CAST(COALESCE(sum(balance),0) AS TEXT) FROM account_balances WHERE owner_id=x.id AND kind='deposit' AND currency='SIM:VLR'),
    'telegram',(SELECT telegram_id FROM telegram_links WHERE user_id=x.id),
    'telegram_only',json(CASE WHEN x.telegram_only=1 THEN 'true' ELSE 'false' END),
    'suspended',json(CASE WHEN EXISTS(SELECT 1 FROM admin_suspensions WHERE user_id=x.id) THEN 'true' ELSE 'false' END),
    'sessions',(SELECT count(*) FROM sessions WHERE user_id=x.id AND expires_at>unixepoch()),
    'mini_sessions',(SELECT count(*) FROM mini_sessions WHERE user_id=x.id AND expires_at>unixepoch()),
    'api_keys',(SELECT count(*) FROM developer_keys WHERE user_id=x.id AND revoked_at IS NULL AND expires_at>unixepoch()))";
pub(crate) async fn user_list(app:&App,page:u32,q:&str,size:u32)->Api<Value>{
    filtered_users(app,page,q,"all",size).await
}
const USER_FILTER:&str="NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=users.id)
 AND (instr(lower(username),lower(?1))>0 OR instr(lower(COALESCE(email,'')),lower(?1))>0 OR id=?1 OR EXISTS(SELECT 1 FROM telegram_links l WHERE l.user_id=users.id AND CAST(l.telegram_id AS TEXT)=?1))
 AND (?2='all' OR ?2=CASE WHEN deleted_at IS NOT NULL THEN 'deleted'
 WHEN EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=users.id) THEN 'suspended'
 WHEN deletion_due_at IS NOT NULL THEN 'pending_deletion'
 WHEN email_verified=0 THEN 'unverified' ELSE 'active' END)";
async fn filtered_users(app:&App,page:u32,q:&str,status:&str,size:u32)->Api<Value>{
    if page>100000 || q.chars().count()>128 || !(1..=50).contains(&size)
       || !matches!(status,"all"|"active"|"suspended"|"pending_deletion"|"unverified"|"deleted"){
        return Err(bad("invalid_action"));
    }
    let mut tx=app.db.begin().await?;
    let total:i64=sqlx::query_scalar(&format!("SELECT count(*) FROM users WHERE {USER_FILTER}")).bind(q).bind(status).fetch_one(&mut *tx).await?;
    let page=clamp_page(page,total,size);
    let sql=format!("SELECT {USER_JSON} FROM (SELECT * FROM users WHERE {USER_FILTER} ORDER BY created_at DESC,id DESC LIMIT ?3 OFFSET ?4) x");
    let rows:Vec<String>=sqlx::query_scalar(&sql).bind(q).bind(status).bind(i64::from(size)).bind(i64::from(page)*i64::from(size)).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let items=rows.iter().map(|s|json_text(s).map(|v|with_protection(v.0))).collect::<Api<Vec<_>>>()?;
    Ok(json!({"items":items,"total":total,"page":page,"size":size}))
}
pub(crate) fn clamp_page(page:u32,total:i64,size:u32)->u32{
    i64::from(page).min(total.saturating_sub(1).max(0)/i64::from(size)) as u32
}
fn with_protection(mut v:Value)->Value{
    v["protected"]=json!(v["telegram"].as_i64().is_some_and(owner::permitted));v
}
pub(crate) async fn user_detail(app:&App,user:&str)->Api<Value>{
    let user=Uuid::parse_str(user).map_err(|_|bad("invalid_action"))?.to_string();
    let raw:Option<String>=sqlx::query_scalar(&format!("SELECT {USER_JSON} FROM users x WHERE x.id=? AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=x.id)")).bind(&user).fetch_optional(&app.db).await?;
    let mut v=with_protection(json_text(&raw.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?)?.0);
    let raw:String=sqlx::query_scalar("SELECT json_object('accounts',json(COALESCE((SELECT json_group_array(json_object('id',a.id,'bank',i.name,'currency',a.currency,'balance_minor',CAST(a.balance AS TEXT))) FROM account_balances a JOIN institutions i ON i.id=a.book WHERE a.owner_id=?1 AND a.kind='deposit'),'[]')),
    'cards',json(COALESCE((SELECT json_group_array(json_object('id',c.id,'currency',c.currency,'design',c.design,'status',c.status,'version',c.version,'expires_at',strftime('%Y-%m-%dT%H:%M:%SZ',c.expires_at,'unixepoch'),'admin_locked',json(CASE WHEN EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=c.id) THEN 'true' ELSE 'false' END))) FROM virtual_cards c WHERE c.owner_id=?1),'[]')),
    'regulator',json(CASE WHEN EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?1) THEN 'true' ELSE 'false' END),
    'support',json(CASE WHEN EXISTS(SELECT 1 FROM support_agents WHERE user_id=?1) THEN 'true' ELSE 'false' END),
    'cb_roles',json(COALESCE((SELECT json_group_array(json_object('bank',p.cb,'name',i.name,'proposer',json(CASE WHEN EXISTS(SELECT 1 FROM cb_members m WHERE m.cb=p.cb AND m.user_id=?1 AND m.role='proposer') THEN 'true' ELSE 'false' END),'reviewer',json(CASE WHEN EXISTS(SELECT 1 FROM cb_members m WHERE m.cb=p.cb AND m.user_id=?1 AND m.role='reviewer') THEN 'true' ELSE 'false' END))) FROM cb_policy p JOIN institutions i ON i.id=p.cb),'[]')))").bind(&user).fetch_one(&app.db).await?;
    merge(&mut v,json_text(&raw)?.0)?;Ok(v)
}
pub(crate) async fn user_change(app:&App,actor:i64,user:&str,action:&str)->Api<Value>{
    if !owner::permitted(actor){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    throttle(app,&format!("admin:user-change:{actor}"),15).await?;
    let user=Uuid::parse_str(user).map_err(|_|bad("invalid_action"))?.to_string();
    let mut tx=app.db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;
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
    Ok(Json(filtered_users(&app,q.page.unwrap_or(0),q.q.as_deref().unwrap_or("").trim(),q.status.as_deref().unwrap_or("all"),20).await?))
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
async fn edit_event(tx:&mut Transaction<'_,Sqlite>,actor:i64,kind:&str,id:&str,label:&str,action:&str,fields:Value)->Api<()>{
    sqlx::query("INSERT INTO admin_edit_events(telegram_admin_id,target_kind,target_id,target_label,action,fields) VALUES(?,?,?,?,?,?)")
      .bind(actor).bind(kind).bind(id).bind(label).bind(action).bind(fields.to_string()).execute(&mut **tx).await?;
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UserEdit { username:String, email:Option<String>, expected_username:String, expected_email:Option<String>, confirm:bool }
pub(crate) async fn edit_user(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<UserEdit>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:edit:{actor}"),15).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    let id=Uuid::parse_str(&id).map_err(|_|bad("invalid_action"))?.to_string();
    let name=b.username.trim();
    if !(3..=32).contains(&name.len())||!name.bytes().all(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||c==b'_')||name.starts_with("deleted_"){return Err(bad("invalid_username"));}
    let email=match b.email.as_deref(){Some(s)=>Some(core::email_auth::normalize_email(s).ok_or_else(||bad("invalid_email"))?),None=>None};
    let mut tx=app.db.begin().await?;
    // Obtain SQLite write lock before reading versions and permission-sensitive fields.
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;
    let old:Option<(String,Option<String>,i64,Option<i64>)>=sqlx::query_as("SELECT username,email,telegram_only,(SELECT telegram_id FROM telegram_links WHERE user_id=users.id) FROM users WHERE id=? AND deleted_at IS NULL").bind(&id).fetch_optional(&mut *tx).await?;
    let (old_name,old_email,telegram_only,tid)=old.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
    if tid.is_some_and(owner::permitted){return Err(ApiError(StatusCode::FORBIDDEN,"protected_admin"));}
    if old_name!=b.expected_username||old_email!=b.expected_email{return Err(conflict("state_changed"));}
    let changed_email=old_email!=email;
    let changed_name=old_name!=name;
    if !changed_name&&!changed_email{return Ok(Json(json!({"ok":true,"changed":false})));}
    // E-mail is an authentication identity: do not permit removal or automatic verification.
    if changed_email&&email.is_none(){return Err(bad("email_required"));}
    if changed_name && sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM users WHERE username=? AND id<>?)").bind(name).bind(&id).fetch_one(&mut *tx).await?!=0{return Err(conflict("username_unavailable"));}
    if changed_email && sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM users WHERE email=? AND id<>?)").bind(email.as_deref()).bind(&id).fetch_one(&mut *tx).await?!=0{return Err(conflict("email_unavailable"));}
    sqlx::query("UPDATE users SET username=?,email=?,email_verified=CASE WHEN ? THEN 0 ELSE email_verified END WHERE id=?").bind(name).bind(email.as_deref()).bind(changed_email).bind(&id).execute(&mut *tx).await?;
    if changed_email{
        if telegram_only==0{
            sqlx::query("INSERT INTO admin_email_reverify(user_id,email) VALUES(?,?) ON CONFLICT(user_id) DO UPDATE SET email=excluded.email").bind(&id).bind(email.as_deref()).execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM email_codes WHERE email=? OR email=?").bind(old_email.as_deref()).bind(email.as_deref()).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM mini_email_challenges WHERE user_id=?").bind(&id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(&id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM mini_sessions WHERE user_id=?").bind(&id).execute(&mut *tx).await?;
        sqlx::query("UPDATE developer_keys SET revoked_at=unixepoch() WHERE user_id=? AND revoked_at IS NULL").bind(&id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM telegram_oidc_grants WHERE telegram_id IN (SELECT telegram_id FROM telegram_links WHERE user_id=?)").bind(&id).execute(&mut *tx).await?;
    }
    edit_event(&mut tx,actor,"user",&id,name,"edit_user",json!({"username":changed_name,"email":changed_email})).await?;
    tx.commit().await?;
    // Telegram-only accounts use their existing Mini App e-mail verification screen.
    // Password accounts receive a verification code through the normal verification path.
    let mut sent=false;
    if changed_email&&telegram_only==0{
        if let Some(address)=email.as_deref(){
            if let Ok(code)=core::email_auth::admin_verification_code(&app.db,address).await{
                sent=mail::send_code(address,"verify",&code).await.is_ok();
            }
        }
    }
    Ok(Json(json!({"ok":true,"changed":true,"email_changed":changed_email,"email_sent":sent,"telegram_only":telegram_only==1})))
}
const BANK_FIELDS:&str="json_object('id',i.id,'name',i.name,'kind',i.kind,'currency',i.currency,
 'deposit_license',(SELECT status FROM institution_licenses WHERE institution_id=i.id AND kind='deposit'),
 'reserve_minor',(SELECT CAST(reserve_minor AS TEXT) FROM bank_reserve_report WHERE id=i.id),
 'equity_minor',(SELECT CAST(equity_minor AS TEXT) FROM bank_reserve_report WHERE id=i.id),
 'deposit_minor',(SELECT CAST(COALESCE(sum(balance),0) AS TEXT) FROM account_balances WHERE book=i.id AND kind='deposit'),
 'customers',(SELECT count(*) FROM accounts WHERE book=i.id AND kind='deposit'),
 'founder',(SELECT u.username FROM bank_applications a JOIN users u ON u.id=a.founder WHERE a.institution_id=i.id))";
pub(crate) async fn banks(State(app):State<App>,h:HeaderMap,Query(q):Query<UserQuery>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:banks:{actor}"),60).await?;
    let page=q.page.unwrap_or(0);let q=q.q.as_deref().unwrap_or("").trim();
    if page>100000||q.chars().count()>128{return Err(bad("invalid_action"));}
    let filter="i.kind IN ('commercial_bank','central_bank') AND (instr(lower(i.name),lower(?1))>0 OR instr(lower(i.id),lower(?1))>0 OR instr(i.currency,upper(?1))>0)";
    let rows:Vec<String>=sqlx::query_scalar(&format!("SELECT {BANK_FIELDS} FROM institutions i WHERE {filter} ORDER BY i.kind,i.name,i.id LIMIT 20 OFFSET ?2")).bind(q).bind(i64::from(page)*20).fetch_all(&app.db).await?;
    let total:i64=sqlx::query_scalar(&format!("SELECT count(*) FROM institutions i WHERE {filter}")).bind(q).fetch_one(&app.db).await?;
    let items=rows.iter().map(|r|json_text(r).map(|v|v.0)).collect::<Api<Vec<_>>>()?;
    Ok(Json(json!({"items":items,"page":page,"size":20,"total":total})))
}
async fn bank_value(app:&App,id:&str)->Api<Value>{
    let raw:Option<String>=sqlx::query_scalar(&format!("SELECT {BANK_FIELDS} FROM institutions i WHERE i.id=? AND i.kind IN ('commercial_bank','central_bank')")).bind(id).fetch_optional(&app.db).await?;
    let mut v=json_text(&raw.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?)?.0;
    let raw:String=sqlx::query_scalar("SELECT json_object(
      'licenses',json(COALESCE((SELECT json_group_array(json_object('kind',kind,'status',status)) FROM institution_licenses WHERE institution_id=?1),'[]')),
      'staff',json(COALESCE((SELECT json_group_array(json_object('user_id',s.user_id,'username',u.username,'role',s.role,'status',s.status,'version',s.version)) FROM bank_staff s JOIN users u ON u.id=s.user_id WHERE s.bank=?1),'[]')),
      'products',json(COALESCE((SELECT json_group_array(json_object('id',id,'name',name,'kind',kind,'version',version,'rate_bps',rate_bps,'days',days,'min_minor',CAST(min_minor AS TEXT),'max_minor',CAST(max_minor AS TEXT),'archived',archived)) FROM bank_product_drafts WHERE bank=?1),'[]')),
      'policy',json((SELECT json_object('key_bps',key_bps,'deposit_bps',deposit_bps,'lending_bps',lending_bps,'reserve_bps',reserve_bps,'version',version) FROM cb_policy WHERE cb=?1)))").bind(id).fetch_one(&app.db).await?;
    merge(&mut v,json_text(&raw)?.0)?;
    Ok(v)
}
pub(crate) async fn bank(State(app):State<App>,h:HeaderMap,Path(id):Path<String>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:bank:{actor}"),60).await?;
    Ok(Json(bank_value(&app,&id).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BankEdit {name:String,expected_name:String,deposit_license:Option<String>,expected_license:Option<String>,confirm:bool}
pub(crate) async fn edit_bank(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<BankEdit>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:edit:{actor}"),15).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    let name=b.name.trim();
    if !(3..=64).contains(&name.chars().count())||name.chars().any(char::is_control){return Err(bad("invalid_bank_name"));}
    let mut tx=app.db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;
    let old:Option<(String,String,Option<String>)>=sqlx::query_as("SELECT name,kind,(SELECT status FROM institution_licenses WHERE institution_id=institutions.id AND kind='deposit') FROM institutions WHERE id=? AND kind IN ('commercial_bank','central_bank')").bind(&id).fetch_optional(&mut *tx).await?;
    let (old_name,kind,old_license)=old.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
    if old_name!=b.expected_name||old_license!=b.expected_license{return Err(conflict("state_changed"));}
    if name!=old_name && sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM institutions WHERE lower(name)=lower(?) AND id<>?) OR EXISTS(SELECT 1 FROM bank_applications WHERE lower(name)=lower(?) AND status='under_review')").bind(name).bind(&id).bind(name).fetch_one(&mut *tx).await?!=0{return Err(conflict("bank_name_unavailable"));}
    if b.deposit_license!=old_license{
        if kind!="commercial_bank"||!matches!(old_license.as_deref(),Some("active"|"suspended"))||!matches!(b.deposit_license.as_deref(),Some("active"|"suspended")){return Err(bad("invalid_license"));}
        sqlx::query("UPDATE institution_licenses SET status=? WHERE institution_id=? AND kind='deposit'").bind(b.deposit_license.as_deref()).bind(&id).execute(&mut *tx).await?;
    }
    if name!=old_name{sqlx::query("UPDATE institutions SET name=? WHERE id=?").bind(name).bind(&id).execute(&mut *tx).await?;}
    if name!=old_name||b.deposit_license!=old_license{edit_event(&mut tx,actor,"bank",&id,name,"edit_bank",json!({"name":name!=old_name,"license":b.deposit_license!=old_license})).await?;}
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StaffEdit {user_id:Option<String>,username:Option<String>,version:i64,role:String,status:String,confirm:bool}
pub(crate) async fn edit_staff(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<StaffEdit>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:edit:{actor}"),15).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    if !matches!(b.role.as_str(),"analyst"|"product_manager")||!matches!(b.status.as_str(),"active"|"revoked"|"invited")||!(0..1_000_000_000).contains(&b.version){return Err(bad("invalid_action"));}
    let mut tx=app.db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;
    let bank:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM institutions WHERE id=? AND kind='commercial_bank')").bind(&id).fetch_one(&mut *tx).await?;
    if bank==0{return Err(bad("invalid_action"));}
    let target:Option<String>=match (&b.user_id,&b.username){
       (Some(uid),None)=>sqlx::query_scalar("SELECT id FROM users WHERE id=? AND deleted_at IS NULL").bind(uid).fetch_optional(&mut *tx).await?,
       (None,Some(name))=>sqlx::query_scalar("SELECT id FROM users WHERE username=? AND deleted_at IS NULL AND deletion_due_at IS NULL").bind(name.trim()).fetch_optional(&mut *tx).await?,
       _=>return Err(bad("invalid_action"))
    };
    let target=target.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
    if sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM bank_applications WHERE institution_id=? AND founder=? AND status='active')").bind(&id).bind(&target).fetch_one(&mut *tx).await?!=0{return Err(bad("invalid_action"));}
    let old:Option<(String,i64)>=sqlx::query_as("SELECT status,version FROM bank_staff WHERE bank=? AND user_id=?").bind(&id).bind(&target).fetch_optional(&mut *tx).await?;
    if old.as_ref().map_or(0,|v|v.1)!=b.version{return Err(conflict("state_changed"));}
    if old.is_none(){
        if b.status!="invited"{return Err(bad("invalid_action"));}
        let full:i64=sqlx::query_scalar("SELECT (SELECT count(*) FROM bank_staff WHERE bank=?) >= (SELECT value FROM settings WHERE key='bank_staff_limit')").bind(&id).fetch_one(&mut *tx).await?;
        if full!=0{return Err(conflict("limit"));}
    }else if let Some((status,_))=&old{
        // The customer must accept their own invitation, even when it was
        // created by a global administrator. Keep the existing role lifecycle.
        if !matches!((status.as_str(),b.status.as_str()),("invited","invited"|"revoked")|("active","active"|"revoked")|("declined"|"revoked","invited")){return Err(bad("invalid_action"));}
    }
    sqlx::query("INSERT INTO bank_staff(bank,user_id,role,status,version) VALUES(?,?,?,?,?) ON CONFLICT(bank,user_id) DO UPDATE SET role=excluded.role,status=excluded.status,version=excluded.version,updated_at=unixepoch()").bind(&id).bind(&target).bind(&b.role).bind(&b.status).bind(b.version+1).execute(&mut *tx).await?;
    edit_event(&mut tx,actor,"bank",&id,&id,"edit_staff",json!({"user_id":target,"role":b.role,"status":b.status})).await?;
    tx.commit().await?;Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProductEdit {id:String,version:i64,kind:Option<String>,name:String,rate_bps:i64,days:i64,min_minor:String,max_minor:String,archived:bool,confirm:bool}
pub(crate) async fn edit_product(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<ProductEdit>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:edit:{actor}"),15).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    let name=b.name.trim();let min=amount(&b.min_minor)?;let max=amount(&b.max_minor)?;
    if !(3..=80).contains(&name.chars().count())||name.chars().any(char::is_control)||!(0..=10000).contains(&b.rate_bps)||!(1..=365).contains(&b.days)||min<=0||max<min||max>1_000_000_000||!(0..1_000_000_000).contains(&b.version){return Err(bad("invalid_action"));}
    let product=Uuid::parse_str(&b.id).map_err(|_|bad("invalid_action"))?.to_string();
    let mut tx=app.db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;
    if sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM institutions WHERE id=? AND kind='commercial_bank')").bind(&id).fetch_one(&mut *tx).await?==0{return Err(bad("invalid_action"));}
    let old:Option<(i64,String,i64)>=sqlx::query_as("SELECT version,kind,archived FROM bank_product_drafts WHERE bank=? AND id=?").bind(&id).bind(&product).fetch_optional(&mut *tx).await?;
    if old.as_ref().map_or(0,|v|v.0)!=b.version||old.as_ref().is_some_and(|v|v.2!=0){return Err(conflict("state_changed"));}
    let kind=b.kind.as_deref().or_else(||old.as_ref().map(|v|v.1.as_str())).ok_or_else(||bad("invalid_action"))?;
    if !matches!(kind,"saving"|"loan"){return Err(bad("invalid_action"));}
    if old.is_none(){
        if b.archived{return Err(bad("invalid_action"));}
        let full:i64=sqlx::query_scalar("SELECT (SELECT count(*) FROM bank_product_drafts WHERE bank=?) >= (SELECT value FROM settings WHERE key='bank_draft_limit')").bind(&id).fetch_one(&mut *tx).await?;
        if full!=0{return Err(conflict("limit"));}
    }
    sqlx::query("INSERT INTO bank_product_drafts(bank,id,version,kind,name,rate_bps,days,min_minor,max_minor,archived) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(bank,id) DO UPDATE SET version=excluded.version,kind=excluded.kind,name=excluded.name,rate_bps=excluded.rate_bps,days=excluded.days,min_minor=excluded.min_minor,max_minor=excluded.max_minor,archived=excluded.archived").bind(&id).bind(&product).bind(b.version+1).bind(kind).bind(name).bind(b.rate_bps).bind(b.days).bind(min).bind(max).bind(b.archived).execute(&mut *tx).await?;
    edit_event(&mut tx,actor,"bank",&id,&id,"edit_product",json!({"product_id":b.id,"archived":b.archived})).await?;
    tx.commit().await?;Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PolicyEdit {version:i64,key_bps:i64,deposit_bps:i64,lending_bps:i64,reserve_bps:i64,reason:String,confirm:bool}
pub(crate) async fn edit_policy(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<PolicyEdit>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:edit:{actor}"),15).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    let reason=b.reason.trim();
    if !(5..=500).contains(&reason.chars().count())||reason.chars().any(char::is_control)||!(0..=10000).contains(&b.key_bps)||!(0..=b.key_bps).contains(&b.deposit_bps)||!(b.key_bps..=10000).contains(&b.lending_bps)||!(0..=10000).contains(&b.reserve_bps)||!(1..1_000_000_000).contains(&b.version){return Err(bad("invalid_policy"));}
    let mut tx=app.db.begin().await?;
    let n=sqlx::query("UPDATE cb_policy SET key_bps=?,deposit_bps=?,lending_bps=?,reserve_bps=?,version=version+1,updated_at=unixepoch() WHERE cb=? AND version=?").bind(b.key_bps).bind(b.deposit_bps).bind(b.lending_bps).bind(b.reserve_bps).bind(&id).bind(b.version).execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(conflict("state_changed"));}
    // An administrative policy override is not a fabricated member proposal.
    // The policy history permits NULL for the proposal reference.
    sqlx::query("INSERT INTO cb_policy_history(cb,version,key_bps,deposit_bps,lending_bps,reserve_bps,effective_at,proposal) SELECT cb,version,key_bps,deposit_bps,lending_bps,reserve_bps,updated_at,NULL FROM cb_policy WHERE cb=?").bind(&id).execute(&mut *tx).await?;
    let label:String=sqlx::query_scalar("SELECT name FROM institutions WHERE id=?").bind(&id).fetch_one(&mut *tx).await?;
    edit_event(&mut tx,actor,"bank",&id,&label,"edit_policy",json!({"version":b.version+1,"key_bps":b.key_bps,"deposit_bps":b.deposit_bps,"lending_bps":b.lending_bps,"reserve_bps":b.reserve_bps,"reason":reason})).await?;
    tx.commit().await?;Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LicenseEdit {kind:String,status:String,expected_status:String,confirm:bool}
pub(crate) async fn edit_license(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<LicenseEdit>)->Api<Json<Value>>{
    let actor=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:edit:{actor}"),15).await?;
    if !b.confirm{return Err(bad("confirmation_required"));}
    if !matches!(b.status.as_str(),"active"|"suspended")||!matches!(b.expected_status.as_str(),"active"|"suspended")||b.kind.len()>64{return Err(bad("invalid_license"));}
    let mut tx=app.db.begin().await?;
    let n=sqlx::query("UPDATE institution_licenses SET status=? WHERE institution_id=? AND kind=? AND status=? AND EXISTS(SELECT 1 FROM institutions WHERE id=? AND kind IN ('commercial_bank','central_bank'))").bind(&b.status).bind(&id).bind(&b.kind).bind(&b.expected_status).bind(&id).execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(conflict("state_changed"));}
    let label:String=sqlx::query_scalar("SELECT name FROM institutions WHERE id=?").bind(&id).fetch_one(&mut *tx).await?;
    edit_event(&mut tx,actor,"bank",&id,&label,"edit_license",json!({"kind":b.kind,"from":b.expected_status,"to":b.status})).await?;
    tx.commit().await?;Ok(Json(json!({"ok":true})))
}
const AUDIT_EVENTS:&str="WITH events(time,seq,source,actor,kind,target_id,label,action,fields) AS (
 SELECT e.created_at,e.seq,0,e.telegram_admin_id,'user',e.user_id,u.username,e.action,json_object('sessions',e.sessions,'mini_sessions',e.mini_sessions,'api_keys',e.api_keys) FROM admin_user_events e JOIN users u ON u.id=e.user_id
 UNION ALL SELECT created_at,seq,1,telegram_admin_id,target_kind,target_id,target_label,action,fields FROM admin_edit_events
 UNION ALL SELECT created_at,seq,2,telegram_admin_id,target_kind,target_id,target_label,action,fields FROM admin_operations
 UNION ALL SELECT e.created_at,e.seq,3,e.owner_id,'user',e.user_id,u.username,e.action,'{}' FROM owner_recovery_events e JOIN users u ON u.id=e.user_id
)";
const AUDIT_FILTER:&str="(?1='all' OR kind=?1) AND (?2='' OR instr(lower(label),lower(?2))>0 OR target_id=?2 OR CAST(actor AS TEXT)=?2)";
const AUDIT_PAYLOAD:&str="json_object('actor',actor,'username',label,'user_id',CASE WHEN source=0 THEN target_id END,'target_kind',kind,'target_id',target_id,'action',action,'fields',json(fields),'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',time,'unixepoch'),'source',source,'seq',seq,'sessions',CASE WHEN source=0 THEN json_extract(fields,'$.sessions') END,'mini_sessions',CASE WHEN source=0 THEN json_extract(fields,'$.mini_sessions') END,'api_keys',CASE WHEN source=0 THEN json_extract(fields,'$.api_keys') END)";
pub(crate) async fn audit_list(app:&App,page:u32,size:u32)->Api<Value>{
    filtered_audit(app,page,size,"all","").await
}
async fn filtered_audit(app:&App,page:u32,size:u32,kind:&str,q:&str)->Api<Value>{
    if page>100000 || !(1..=50).contains(&size) || q.chars().count()>128
       || !matches!(kind,"all"|"user"|"bank"|"system"){return Err(bad("invalid_action"));}
    let mut tx=app.db.begin().await?;
    let total:i64=sqlx::query_scalar(&format!("{AUDIT_EVENTS} SELECT count(*) FROM events WHERE {AUDIT_FILTER}")).bind(kind).bind(q).fetch_one(&mut *tx).await?;
    let page=clamp_page(page,total,size);
    let rows:Vec<String>=sqlx::query_scalar(&format!("{AUDIT_EVENTS} SELECT {AUDIT_PAYLOAD} FROM events WHERE {AUDIT_FILTER} ORDER BY time DESC,source DESC,seq DESC LIMIT ?3 OFFSET ?4"))
        .bind(kind).bind(q).bind(i64::from(size)).bind(i64::from(page)*i64::from(size)).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let items=rows.iter().map(|s|json_text(s).map(|v|v.0)).collect::<Api<Vec<_>>>()?;
    Ok(json!({"items":items,"total":total,"page":page,"size":size}))
}
#[derive(Deserialize)]
pub(crate) struct AuditQuery { page:Option<u32>, q:Option<String>, kind:Option<String> }
pub(crate) async fn audit(State(app):State<App>,h:HeaderMap,Query(q):Query<AuditQuery>)->Api<Json<Value>>{
    let id=owner_id(&app,owner_token(&h)?).await?;
    throttle(&app,&format!("admin:audit:{id}"),30).await?;
    Ok(Json(filtered_audit(&app,q.page.unwrap_or(0),20,q.kind.as_deref().unwrap_or("all"),q.q.as_deref().unwrap_or("").trim()).await?))
}
pub(crate) async fn finance(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:finance:{id}"), 30).await?;
    let raw: String = sqlx::query_scalar("SELECT json_object(
        'currencies',json(COALESCE((SELECT json_group_array(json_object('currency',currency,'balance_minor',CAST(total AS TEXT))) FROM (SELECT currency,sum(balance) AS total FROM account_balances WHERE kind='deposit' GROUP BY currency ORDER BY currency)),'[]')),
        'transfers',(SELECT count(*) FROM transfers)+(SELECT count(*) FROM card_transfer_receipts r JOIN settlement_batches b ON b.id=r.id WHERE b.event_type='transfer'),
        'rtgs',(SELECT count(*) FROM rtgs_transfers)+(SELECT count(*) FROM card_transfer_receipts r JOIN settlement_batches b ON b.id=r.id WHERE b.event_type='rtgs'),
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SystemAction { confirm:bool }
async fn record_system_action(app:&App,actor:i64,operation:&str,label:&str,event:&str,fields:Value)->Api<()>{
    sqlx::query("INSERT INTO admin_operations(operation_id,telegram_admin_id,target_kind,target_id,target_label,action,fields) VALUES(?,?,'system',?,?,?,?)")
      .bind(Uuid::new_v4().to_string()).bind(actor).bind(operation).bind(label).bind(event).bind(fields.to_string()).execute(&app.db).await?;
    Ok(())
}
pub(crate) async fn action(State(app): State<App>, Path(action): Path<String>, h: HeaderMap, Json(body):Json<SystemAction>) -> Api<Json<Value>> {
    let id = owner_id(&app, owner_token(&h)?).await?;
    throttle(&app, &format!("admin:action:{id}"), 10).await?;
    if !body.confirm{return Err(bad("confirmation_required"));}
    let label=match action.as_str(){
        "maintenance"=>"Фоновые задачи",
        "cleanup"=>"Очистка служебных записей",
        "purge"=>"Удаление просроченных аккаунтов",
        _=>return Err(bad("invalid_action")),
    };
    // These jobs own separate transactions. Record the request before executing
    // them, then append a completion record instead of mutating the audit row.
    let operation=Uuid::new_v4().to_string();
    record_system_action(&app,id,&operation,label,"system_request",json!({"action":action})).await?;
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
    record_system_action(&app,id,&operation,label,"system_completed",json!({"result":result})).await?;
    tracing::info!(telegram_owner_id=id, action=action.as_str(), operation_id=%operation,"owner Mini App action");
    Ok(Json(result))
}
