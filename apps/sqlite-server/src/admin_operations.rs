//! Telegram-administrator operations. HTTP entry points are restricted to the
//! separately authenticated owner console; the actor is a real linked account.
use super::*;
use axum::extract::{Path,Query};

fn operation_id(s:&str)->Api<String>{Ok(Uuid::parse_str(s).map_err(|_|bad("invalid_action"))?.to_string())}
fn reason(s:&str)->Api<&str>{let s=s.trim();if !(5..=500).contains(&s.chars().count())||s.chars().any(char::is_control){return Err(bad("invalid_reason"));}Ok(s)}
async fn writer(app:&App)->Api<Transaction<'_,Sqlite>>{
 let mut tx=app.db.begin().await?;
 sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;Ok(tx)
}
async fn reviewer(tx:&mut Transaction<'_,Sqlite>,actor:i64)->Api<String>{
 sqlx::query_scalar("SELECT u.id FROM telegram_links l JOIN users u ON u.id=l.user_id WHERE l.telegram_id=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL AND u.email_verified=1 AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)")
 .bind(actor).fetch_optional(&mut **tx).await?.ok_or(ApiError(StatusCode::FORBIDDEN,"admin_link_required"))
}
async fn prior(tx:&mut Transaction<'_,Sqlite>,key:&str,actor:i64,action:&str,request:&Value)->Api<Option<Value>>{
 let row:Option<(i64,String,String)>=sqlx::query_as("SELECT telegram_admin_id,action,fields FROM admin_operations WHERE operation_id=?").bind(key).fetch_optional(&mut **tx).await?;
 if let Some((a,k,raw))=row{let v=json_text(&raw)?.0;if a!=actor||k!=action||v["request"]!=*request{return Err(conflict("idempotency_conflict"));}return Ok(Some(v["result"].clone()));}
 Ok(None)
}
async fn record(tx:&mut Transaction<'_,Sqlite>,key:&str,actor:i64,kind:&str,target:&str,label:&str,action:&str,request:Value,result:Value)->Api<()>{
 sqlx::query("INSERT INTO admin_operations(operation_id,telegram_admin_id,target_kind,target_id,target_label,action,fields) VALUES(?,?,?,?,?,?,?)")
 .bind(key).bind(actor).bind(kind).bind(target).bind(label).bind(action).bind(json!({"request":request,"result":result}).to_string()).execute(&mut **tx).await?;Ok(())
}
fn pair(book:&str,currency:&str,debit:&str,credit:&str,n:i64)->Value{json!({"id":Uuid::new_v4().to_string(),"book":book,"currency":currency,"debit":debit,"credit":credit,"amount":n})}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BalanceEdit{operation_id:String,account_id:String,expected_minor:String,new_minor:String,reason:String,confirm:bool}
pub(crate) async fn balance(State(app):State<App>,h:HeaderMap,Path(user):Path<String>,Json(b):Json<BalanceEdit>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:financial:{actor}"),15).await?;
 if !b.confirm{return Err(bad("confirmation_required"));}
 let key=operation_id(&b.operation_id)?;let user=operation_id(&user)?;let account=operation_id(&b.account_id)?;
 let reason=reason(&b.reason)?;
 let parse_balance=|s:&str|->Api<i64>{if s.is_empty()||s.len()>19||!s.bytes().all(|c|c.is_ascii_digit()){return Err(bad("invalid_amount"));}s.parse::<i64>().map_err(|_|bad("invalid_amount"))};
 let expected=parse_balance(&b.expected_minor)?;let desired=parse_balance(&b.new_minor)?;
 let delta=desired.checked_sub(expected).ok_or_else(||bad("invalid_amount"))?;
 if expected<0||desired<0||delta==0||!(-1_000_000_000_000..=1_000_000_000_000).contains(&delta){return Err(bad("invalid_amount"));}
 let request=json!({"user_id":user,"account_id":account,"expected_minor":expected.to_string(),"new_minor":desired.to_string(),"reason":reason});
 let mut tx=writer(&app).await?;
 if let Some(v)=prior(&mut tx,&key,actor,"balance",&request).await?{return Ok(Json(v));}
 let reviewer=reviewer(&mut tx,actor).await?;
 let row:Option<(String,String,i64,String)>=sqlx::query_as("SELECT a.book,a.currency,a.balance,u.username FROM account_balances a JOIN users u ON u.id=a.owner_id WHERE a.id=? AND u.id=? AND a.kind='deposit' AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL").bind(&account).bind(&user).fetch_optional(&mut *tx).await?;
 let (book,currency,current,label)=row.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 if current!=expected{return Err(conflict("state_changed"));}
 // Match each issuance/withdrawal with central bank reserves. The existing
 // settlement triggers also verify final reserve reconciliation.
 let mapping:Option<(String,String,String,String,i64,i64)>=sqlx::query_as("SELECT a.id,l.id,l.book,f.equity,a.balance,l.balance FROM bank_reserve_accounts r JOIN account_balances a ON a.id=r.asset_id JOIN account_balances l ON l.id=r.liability_id JOIN cb_facilities f ON f.cb=l.book WHERE r.bank_id=?1 AND a.currency=?2
 UNION ALL SELECT a.id,l.id,l.book,f.equity,a.balance,l.balance FROM fx_reserves r JOIN account_balances a ON a.id=r.asset JOIN account_balances l ON l.id=r.liability JOIN cb_facilities f ON f.cb=l.book WHERE a.book=?1 AND r.currency=?2 LIMIT 1").bind(&book).bind(&currency).fetch_optional(&mut *tx).await?;
 let (asset,liability,cb,equity,asset_balance,liability_balance)=mapping.ok_or_else(||bad("reserve_mapping_missing"))?;
 let n=delta.abs();
 if delta<0&&(asset_balance.checked_neg().unwrap_or(0)<n||liability_balance<n){return Err(conflict("insufficient_bank_reserves"));}
 let (event,pairs)=if delta>0{("admin_balance_credit",vec![pair(&cb,&currency,&equity,&liability,n),pair(&book,&currency,&asset,&account,n)])}else{("admin_balance_debit",vec![pair(&book,&currency,&account,&asset,n),pair(&cb,&currency,&liability,&equity,n)])};
 sqlx::query("INSERT INTO admin_balance_changes(id,telegram_admin_id,reviewer,account_id,delta,before_minor,after_minor,reason) VALUES(?,?,?,?,?,?,?,?)").bind(&key).bind(actor).bind(&reviewer).bind(&account).bind(delta).bind(expected).bind(desired).bind(reason).execute(&mut *tx).await?;
 sqlx::query("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,?,?,?)").bind(&key).bind(event).bind(&reviewer).bind(json!(pairs).to_string()).execute(&mut *tx).await?;
 let actual:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?").bind(&account).fetch_one(&mut *tx).await?;
 if actual!=desired{return Err(conflict("state_changed"));}
 sqlx::query("INSERT INTO outbox(id,event_type,payload) VALUES(?,?,?)").bind(&key).bind(event).bind(json!({"user_id":user,"account_id":account,"amount_minor":delta.to_string()}).to_string()).execute(&mut *tx).await?;
 let result=json!({"ok":true,"id":key,"balance_minor":actual.to_string(),"currency":currency});
 record(&mut tx,&key,actor,"user",&user,&label,"balance",request,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}
pub(crate) async fn bank_terms(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
 let _=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 let raw:String=sqlx::query_scalar("SELECT json_object('fee_minor',CAST((SELECT value FROM settings WHERE key='bank_fee_minor') AS TEXT),'capital_minor',CAST((SELECT value FROM settings WHERE key='bank_capital_minor') AS TEXT),'collateral_minor',CAST((SELECT value FROM settings WHERE key='bank_collateral_minor') AS TEXT),'version',(SELECT value FROM settings WHERE key='bank_tariff_version'))").fetch_one(&app.db).await?;
 json_text(&raw)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BankCreate{operation_id:String,founder:String,name:String,version:i64,reason:String,confirm:bool}
pub(crate) async fn create_bank(State(app):State<App>,h:HeaderMap,Json(b):Json<BankCreate>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:financial:{actor}"),15).await?;
 if !b.confirm{return Err(bad("confirmation_required"));}
 let key=operation_id(&b.operation_id)?;let name=b.name.trim();let founder=b.founder.trim();let reason=reason(&b.reason)?;
 if !(3..=64).contains(&name.chars().count())||name.chars().any(char::is_control){return Err(bad("invalid_bank_name"));}
 let request=json!({"founder":founder,"name":name,"version":b.version,"reason":reason});
 let mut tx=writer(&app).await?;
 if let Some(v)=prior(&mut tx,&key,actor,"create_bank",&request).await?{return Ok(Json(v));}
 let reviewer=reviewer(&mut tx,actor).await?;
 let row:Option<(String,String,i64)>=sqlx::query_as("SELECT u.id,a.id,a.balance FROM users u JOIN account_balances a ON a.owner_id=u.id WHERE u.username=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL AND a.book='velora' AND a.currency='SIM:VLR' AND a.kind='deposit' AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)").bind(founder).fetch_optional(&mut *tx).await?;
 let (founder_id,source,balance)=row.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 if reviewer==founder_id{return Err(ApiError(StatusCode::FORBIDDEN,"separate_reviewer_required"));}
 let (fee,capital,collateral,version):(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT value FROM settings WHERE key='bank_fee_minor'),(SELECT value FROM settings WHERE key='bank_capital_minor'),(SELECT value FROM settings WHERE key='bank_collateral_minor'),(SELECT value FROM settings WHERE key='bank_tariff_version')").fetch_one(&mut *tx).await?;
 if version!=b.version{return Err(conflict("tariff_changed"));}
 if balance<fee+capital+collateral{return Err(conflict("insufficient_funds"));}
 if sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM institutions WHERE lower(name)=lower(?1)) OR EXISTS(SELECT 1 FROM bank_applications WHERE name_key=?2 AND status IN ('under_review','active'))").bind(name).bind(name.to_lowercase()).fetch_one(&mut *tx).await?!=0{return Err(conflict("bank_name_unavailable"));}
 let capital_account=Uuid::new_v4().to_string();let collateral_account=Uuid::new_v4().to_string();
 for id in [&capital_account,&collateral_account]{sqlx::query("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')").bind(id).execute(&mut *tx).await?;}
 sqlx::query("INSERT INTO bank_applications(id,founder,name,name_key,idem,tariff_version,fee,capital,collateral,source,capital_account,collateral_account) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)").bind(&key).bind(&founder_id).bind(name).bind(name.to_lowercase()).bind(&key).bind(version).bind(fee).bind(capital).bind(collateral).bind(&source).bind(&capital_account).bind(&collateral_account).execute(&mut *tx).await?;
 sqlx::query("INSERT INTO admin_bank_reviews(application_id,reviewer,telegram_admin_id,decision,reason) VALUES(?,?,?,'approve',?)").bind(&key).bind(&reviewer).bind(actor).bind(reason).execute(&mut *tx).await?;
 sqlx::query("INSERT INTO bank_decisions(application_id,reviewer,decision,reason) VALUES(?,?,'approve',?)").bind(&key).bind(&reviewer).bind(reason).execute(&mut *tx).await?;
 let bank=format!("bank-{key}");
 let result=json!({"ok":true,"institution_id":bank,"status":"active"});
 record(&mut tx,&key,actor,"bank",&bank,name,"create_bank",request,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}
#[derive(Deserialize)]
pub(crate) struct Page{page:Option<u32>}
pub(crate) async fn applications(State(app):State<App>,h:HeaderMap,Query(q):Query<Page>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:applications:{actor}"),60).await?;
 let page=q.page.unwrap_or(0);if page>100000{return Err(bad("invalid_action"));}
 let rows:Vec<String>=sqlx::query_scalar("SELECT json_object('id',a.id,'name',a.name,'founder',u.username,'status',a.status,'fee_minor',CAST(a.fee AS TEXT),'capital_minor',CAST(a.capital AS TEXT),'collateral_minor',CAST(a.collateral AS TEXT),'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',a.created_at,'unixepoch')) FROM bank_applications a JOIN users u ON u.id=a.founder ORDER BY (a.status='under_review') DESC,a.created_at DESC,a.id LIMIT 20 OFFSET ?").bind(i64::from(page)*20).fetch_all(&app.db).await?;
 let items=rows.iter().map(|r|json_text(r).map(|v|v.0)).collect::<Api<Vec<_>>>()?;
 let total:i64=sqlx::query_scalar("SELECT count(*) FROM bank_applications").fetch_one(&app.db).await?;
 Ok(Json(json!({"items":items,"total":total,"size":20,"page":page})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Review{operation_id:String,decision:String,reason:String,confirm:bool}
pub(crate) async fn review_bank(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<Review>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:financial:{actor}"),15).await?;
 if !b.confirm||!matches!(b.decision.as_str(),"approve"|"reject"){return Err(bad("invalid_action"));}
 let key=operation_id(&b.operation_id)?;let id=operation_id(&id)?;let reason=reason(&b.reason)?;
 let request=json!({"application_id":id,"decision":b.decision,"reason":reason});
 let mut tx=writer(&app).await?;
 if let Some(v)=prior(&mut tx,&key,actor,"review_bank",&request).await?{return Ok(Json(v));}
 let reviewer=reviewer(&mut tx,actor).await?;
 let row:Option<(String,String,String)>=sqlx::query_as("SELECT founder,name,status FROM bank_applications WHERE id=?").bind(&id).fetch_optional(&mut *tx).await?;
 let (founder,name,status)=row.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 if status!="under_review"{return Err(conflict("state_changed"));}
 if reviewer==founder{return Err(ApiError(StatusCode::FORBIDDEN,"separate_reviewer_required"));}
 sqlx::query("INSERT INTO admin_bank_reviews VALUES(?,?,?,?,?)").bind(&id).bind(&reviewer).bind(actor).bind(&b.decision).bind(reason).execute(&mut *tx).await?;
 sqlx::query("INSERT INTO bank_decisions(application_id,reviewer,decision,reason) VALUES(?,?,?,?)").bind(&id).bind(&reviewer).bind(&b.decision).bind(reason).execute(&mut *tx).await?;
 let result=json!({"ok":true,"status":if b.decision=="approve"{"active"}else{"rejected"}});
 record(&mut tx,&key,actor,"bank",&id,&name,"review_bank",request,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}
