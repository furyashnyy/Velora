//! Telegram-administrator operations. HTTP entry points are restricted to the
//! separately authenticated owner console; the actor is an isolated non-interactive administrative principal.
use super::*;
use axum::extract::{Path,Query};

fn operation_id(s:&str)->Api<String>{Ok(Uuid::parse_str(s).map_err(|_|bad("invalid_action"))?.to_string())}
fn reason(s:&str)->Api<&str>{let s=s.trim();if !(5..=500).contains(&s.chars().count())||s.chars().any(char::is_control){return Err(bad("invalid_reason"));}Ok(s)}
async fn writer(app:&App)->Api<Transaction<'_,Sqlite>>{
 let mut tx=app.db.begin().await?;
 sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1").execute(&mut *tx).await?;Ok(tx)
}
async fn reviewer(tx:&mut Transaction<'_,Sqlite>,actor:i64)->Api<String>{
 if !owner::permitted(actor){return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
 if let Some(id)=sqlx::query_scalar::<_,String>("SELECT user_id FROM admin_principals WHERE telegram_admin_id=?").bind(actor).fetch_optional(&mut **tx).await?{return Ok(id);}
 let id=Uuid::new_v4().to_string();
 let username=format!("sysadm_{}",&id.replace('-', "")[..24]);
 sqlx::query("INSERT INTO users(id,username,password_hash,telegram_only,email_verified,deleted_at) VALUES(?,?,'$argon2id$disabled-system-principal',1,0,unixepoch())").bind(&id).bind(&username).execute(&mut **tx).await?;
 sqlx::query("INSERT INTO admin_principals(telegram_admin_id,user_id) VALUES(?,?)").bind(actor).bind(&id).execute(&mut **tx).await?;
 Ok(id)
}
async fn distinct_founder(tx:&mut Transaction<'_,Sqlite>,actor:i64,founder:&str)->Api<()>{
 let same:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM telegram_links WHERE user_id=? AND telegram_id=?)").bind(founder).bind(actor).fetch_one(&mut **tx).await?;
 if same!=0{return Err(ApiError(StatusCode::FORBIDDEN,"separate_reviewer_required"));}Ok(())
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
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:bank-terms:{actor}"),60).await?;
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
 distinct_founder(&mut tx,actor,&founder_id).await?;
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
pub(crate) struct Page{page:Option<u32>,status:Option<String>}
const APPLICATION_FILTER:&str="(?1='all' OR a.status=?1)";
pub(crate) async fn applications(State(app):State<App>,h:HeaderMap,Query(q):Query<Page>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:applications:{actor}"),60).await?;
 let page=q.page.unwrap_or(0);let status=q.status.as_deref().unwrap_or("all");
 if page>100000||!matches!(status,"all"|"under_review"|"active"|"rejected"|"cancelled"){return Err(bad("invalid_action"));}
 let mut tx=app.db.begin().await?;
 let total:i64=sqlx::query_scalar(&format!("SELECT count(*) FROM bank_applications a WHERE {APPLICATION_FILTER}")).bind(status).fetch_one(&mut *tx).await?;
 let page=admin::clamp_page(page,total,20);
 let rows:Vec<String>=sqlx::query_scalar(&format!("SELECT json_object('id',a.id,'name',a.name,'founder',u.username,'status',a.status,'fee_minor',CAST(a.fee AS TEXT),'capital_minor',CAST(a.capital AS TEXT),'collateral_minor',CAST(a.collateral AS TEXT),'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',a.created_at,'unixepoch')) FROM bank_applications a JOIN users u ON u.id=a.founder WHERE {APPLICATION_FILTER} ORDER BY (a.status='under_review') DESC,a.created_at DESC,a.id LIMIT 20 OFFSET ?2")).bind(status).bind(i64::from(page)*20).fetch_all(&mut *tx).await?;
 tx.commit().await?;
 let items=rows.iter().map(|r|json_text(r).map(|v|v.0)).collect::<Api<Vec<_>>>()?;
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
 distinct_founder(&mut tx,actor,&founder).await?;
 sqlx::query("INSERT INTO admin_bank_reviews VALUES(?,?,?,?,?)").bind(&id).bind(&reviewer).bind(actor).bind(&b.decision).bind(reason).execute(&mut *tx).await?;
 sqlx::query("INSERT INTO bank_decisions(application_id,reviewer,decision,reason) VALUES(?,?,?,?)").bind(&id).bind(&reviewer).bind(&b.decision).bind(reason).execute(&mut *tx).await?;
 let result=json!({"ok":true,"status":if b.decision=="approve"{"active"}else{"rejected"}});
 record(&mut tx,&key,actor,"bank",&id,&name,"review_bank",request,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}

pub(crate) async fn catalog(State(app):State<App>,h:HeaderMap)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:catalog:{actor}"),60).await?;
 let raw:String=sqlx::query_scalar("SELECT json_object(
 'retail',json(COALESCE((SELECT json_group_array(json_object('id',id,'kind',kind,'label',label,'version',version,'days',days,'rate_bps',rate_bps,'min_minor',CAST(min_minor AS TEXT),'max_minor',CAST(max_minor AS TEXT),'active',active)) FROM retail_terms),'[]')),
 'shop',json(COALESCE((SELECT json_group_array(json_object('id',id,'label',label,'price_minor',CAST(price AS TEXT),'version',version,'stock',stock)) FROM shop_products),'[]')),
 'protection',json((SELECT json_object('version',version,'premium_bps',premium_bps,'coverage_bps',coverage_bps,'cap_minor',CAST(cap AS TEXT),'days',days) FROM protection_terms WHERE id=1)),
 'markets',json(COALESCE((SELECT json_group_array(json_object('id',id,'base',base,'quote',quote,'active',active)) FROM fx_markets),'[]')),
 'bank_tariff',json_object('version',(SELECT value FROM settings WHERE key='bank_tariff_version'),'fee_minor',CAST((SELECT value FROM settings WHERE key='bank_fee_minor') AS TEXT),'capital_minor',CAST((SELECT value FROM settings WHERE key='bank_capital_minor') AS TEXT),'collateral_minor',CAST((SELECT value FROM settings WHERE key='bank_collateral_minor') AS TEXT)))").fetch_one(&app.db).await?;
 json_text(&raw)
}
fn label(s:&str)->Api<&str>{let s=s.trim();if !(3..=100).contains(&s.chars().count())||s.chars().any(char::is_control){return Err(bad("invalid_action"));}Ok(s)}
fn bounded_minor(s:&str)->Api<i64>{let n=amount(s)?;if n>1_000_000_000{return Err(bad("invalid_amount"));}Ok(n)}
#[derive(Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum CatalogChange{
 Retail{id:String,version:i64,product_kind:String,label:String,days:i64,rate_bps:i64,min_minor:String,max_minor:String,active:bool},
 Shop{id:String,version:i64,label:String,price_minor:String,stock:i64,expected_stock:Option<i64>},
 Protection{version:i64,premium_bps:i64,coverage_bps:i64,cap_minor:String,days:i64},
 Market{id:String,expected_active:bool,active:bool},
 BankTariff{version:i64,fee_minor:String,capital_minor:String,collateral_minor:String}
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CatalogEdit{operation_id:String,reason:String,change:Value,confirm:bool}
pub(crate) async fn edit_catalog(State(app):State<App>,h:HeaderMap,Json(b):Json<CatalogEdit>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:edit:{actor}"),15).await?;
 if !b.confirm{return Err(bad("confirmation_required"));}
 let key=operation_id(&b.operation_id)?;let why=reason(&b.reason)?;
 let change:CatalogChange=serde_json::from_value(b.change.clone()).map_err(|_|bad("invalid_action"))?;
 let req=json!({"change":b.change,"reason":why});
 let mut tx=writer(&app).await?;
 if let Some(v)=prior(&mut tx,&key,actor,"catalog",&req).await?{return Ok(Json(v));}
 let (target,caption)=match change{
  CatalogChange::Retail{id,version,product_kind,label:caption,days,rate_bps,min_minor,max_minor,active}=>{
   let caption=label(&caption)?;let min=bounded_minor(&min_minor)?;let max=bounded_minor(&max_minor)?;
   if !(0..1_000_000_000).contains(&version)||!matches!(product_kind.as_str(),"saving"|"loan")||!(1..=365).contains(&days)||!(0..=10000).contains(&rate_bps)||min>max{return Err(bad("invalid_action"));}
   if version==0{
    let id=operation_id(&id)?;
    if sqlx::query_scalar::<_,i64>("SELECT count(*) FROM retail_terms").fetch_one(&mut *tx).await?>=1000{return Err(conflict("limit"));}
    let n=sqlx::query("INSERT INTO retail_terms(id,version,kind,label,days,rate_bps,min_minor,max_minor,active) VALUES(?,1,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING").bind(&id).bind(&product_kind).bind(caption).bind(days).bind(rate_bps).bind(min).bind(max).bind(active).execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(conflict("state_changed"));}(id,caption.to_owned())
   }else{
    let n=sqlx::query("UPDATE retail_terms SET label=?,days=?,rate_bps=?,min_minor=?,max_minor=?,active=?,version=version+1 WHERE id=? AND version=? AND kind=?").bind(caption).bind(days).bind(rate_bps).bind(min).bind(max).bind(active).bind(&id).bind(version).bind(&product_kind).execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(conflict("state_changed"));}(id,caption.to_owned())
   }
  },
  CatalogChange::Shop{id,version,label:caption,price_minor,stock,expected_stock}=>{
   let caption=label(&caption)?;let price=bounded_minor(&price_minor)?;
   if !(0..1_000_000_000).contains(&version)||!(0..=1_000_000_000).contains(&stock){return Err(bad("invalid_action"));}
   if version==0{
    let id=operation_id(&id)?;
    if sqlx::query_scalar::<_,i64>("SELECT count(*) FROM shop_products").fetch_one(&mut *tx).await?>=1000{return Err(conflict("limit"));}
    let n=sqlx::query("INSERT INTO shop_products(id,label,price,version,stock) VALUES(?,?,?,1,?) ON CONFLICT(id) DO NOTHING").bind(&id).bind(caption).bind(price).bind(stock).execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(conflict("state_changed"));}(id,caption.to_owned())
   }else{
    // Do not change the version of a product that is pending recall or recalled.
    let n=sqlx::query("UPDATE shop_products SET label=?,price=?,stock=?,version=version+1 WHERE id=? AND version=? AND stock=? AND NOT EXISTS(SELECT 1 FROM recall_state r WHERE r.product=shop_products.id AND r.product_version=shop_products.version AND r.status IN ('pending','approved'))").bind(caption).bind(price).bind(stock).bind(&id).bind(version).bind(expected_stock.ok_or_else(||bad("invalid_action"))?).execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(conflict("state_changed"));}(id,caption.to_owned())
   }
  },
  CatalogChange::Protection{version,premium_bps,coverage_bps,cap_minor,days}=>{
   let cap=bounded_minor(&cap_minor)?;
   if !(1..1_000_000_000).contains(&version)||!(1..=10000).contains(&premium_bps)||!(1..=10000).contains(&coverage_bps)||coverage_bps<=premium_bps||!(1..=365).contains(&days){return Err(bad("invalid_action"));}
   let n=sqlx::query("UPDATE protection_terms SET version=version+1,premium_bps=?,coverage_bps=?,cap=?,days=? WHERE id=1 AND version=?").bind(premium_bps).bind(coverage_bps).bind(cap).bind(days).bind(version).execute(&mut *tx).await?.rows_affected();
   if n!=1{return Err(conflict("state_changed"));}("protection".into(),"Защита покупок".into())
  },
  CatalogChange::Market{id,expected_active,active}=>{
   let n=sqlx::query("UPDATE fx_markets SET active=? WHERE id=? AND active=?").bind(active).bind(&id).bind(expected_active).execute(&mut *tx).await?.rows_affected();
   if n!=1{return Err(conflict("state_changed"));}(id.clone(),id)
  },
  CatalogChange::BankTariff{version,fee_minor,capital_minor,collateral_minor}=>{
   let fee=amount(&fee_minor)?;let cap=amount(&capital_minor)?;let col=amount(&collateral_minor)?;
   if !(1..1_000_000_000).contains(&version){return Err(bad("invalid_action"));}
   let n=sqlx::query("UPDATE settings SET value=value+1 WHERE key='bank_tariff_version' AND value=?").bind(version).execute(&mut *tx).await?.rows_affected();
   if n!=1{return Err(conflict("state_changed"));}
   for (k,v) in [("bank_fee_minor",fee),("bank_capital_minor",cap),("bank_collateral_minor",col)]{
    sqlx::query("UPDATE settings SET value=? WHERE key=?").bind(v).bind(k).execute(&mut *tx).await?;
   }("bank_tariff".into(),"Тариф регистрации банков".into())
  }
 };
 let result=json!({"ok":true});
 record(&mut tx,&key,actor,"system",&target,&caption,"catalog",req,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CardEdit{operation_id:String,card_id:String,version:i64,expected_lock:bool,status:String,reason:String,confirm:bool}
pub(crate) async fn card(State(app):State<App>,h:HeaderMap,Path(user):Path<String>,Json(b):Json<CardEdit>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:edit:{actor}"),15).await?;
 if !b.confirm||!matches!(b.status.as_str(),"active"|"frozen"|"closed")||!(1..i64::MAX).contains(&b.version){return Err(bad("invalid_action"));}
 let key=operation_id(&b.operation_id)?;let user=operation_id(&user)?;let card=operation_id(&b.card_id)?;let why=reason(&b.reason)?;
 let request=json!({"user_id":user,"card_id":card,"version":b.version,"expected_lock":b.expected_lock,"status":b.status,"reason":why});
 let mut tx=writer(&app).await?;
 if let Some(v)=prior(&mut tx,&key,actor,"card",&request).await?{return Ok(Json(v));}
 let reviewer=reviewer(&mut tx,actor).await?;
 let row:Option<(String,i64,i64,i64,String)>=sqlx::query_as("SELECT c.status,c.version,c.expires_at<=unixepoch(),EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=c.id),u.username FROM virtual_cards c JOIN users u ON u.id=c.owner_id WHERE c.id=? AND c.owner_id=? AND u.deleted_at IS NULL").bind(&card).bind(&user).fetch_optional(&mut *tx).await?;
 let (old,version,expired,locked,name)=row.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 if version!=b.version||(locked!=0)!=b.expected_lock{return Err(conflict("state_changed"));}
 if old=="closed"{return Err(conflict("card_unavailable"));}
 if b.status=="active"{
  let licensed:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active')").fetch_one(&mut *tx).await?;
  if expired!=0||licensed==0{return Err(conflict("card_unavailable"));}
  sqlx::query("DELETE FROM admin_card_locks WHERE card_id=?").bind(&card).execute(&mut *tx).await?;
 }else if b.status=="frozen"{
  sqlx::query("INSERT INTO admin_card_locks(card_id,telegram_admin_id,reason) VALUES(?,?,?) ON CONFLICT(card_id) DO NOTHING").bind(&card).bind(actor).bind(why).execute(&mut *tx).await?;
 }
 let next=if old==b.status{version}else{
  let next=version+1;
  sqlx::query("UPDATE virtual_cards SET status=?,version=? WHERE id=? AND version=?").bind(&b.status).bind(next).bind(&card).bind(version).execute(&mut *tx).await?;
  sqlx::query("INSERT INTO admin_card_events(card_id,version,reviewer,telegram_admin_id,action,reason) VALUES(?,?,?,?,?,?)").bind(&card).bind(next).bind(&reviewer).bind(actor).bind(&b.status).bind(why).execute(&mut *tx).await?;
  sqlx::query("INSERT INTO card_events(id,card_id,actor,action,version) VALUES(?,?,?,?,?)").bind(&key).bind(&card).bind(&reviewer).bind(&b.status).bind(next).execute(&mut *tx).await?;
  next
 };
 let result=json!({"ok":true,"version":next,"status":b.status});
 record(&mut tx,&key,actor,"user",&user,&name,"card",request,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoleEdit{operation_id:String,role:String,bank:Option<String>,expected:bool,enabled:bool,reason:String,confirm:bool}
pub(crate) async fn roles(State(app):State<App>,h:HeaderMap,Path(user):Path<String>,Json(b):Json<RoleEdit>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:edit:{actor}"),15).await?;
 if !b.confirm{return Err(bad("confirmation_required"));}
 let key=operation_id(&b.operation_id)?;let user=operation_id(&user)?;let why=reason(&b.reason)?;
 let req=json!({"user_id":user,"role":b.role,"bank":b.bank,"expected":b.expected,"enabled":b.enabled,"reason":why});
 let mut tx=writer(&app).await?;
 if let Some(v)=prior(&mut tx,&key,actor,"role",&req).await?{return Ok(Json(v));}
 let name:Option<String>=sqlx::query_scalar("SELECT username FROM users WHERE id=? AND deleted_at IS NULL AND deletion_due_at IS NULL").bind(&user).fetch_optional(&mut *tx).await?;
 let name=name.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 let current=match (b.role.as_str(),b.bank.as_deref()){
  ("regulator",None)=>sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?)").bind(&user).fetch_one(&mut *tx).await?,
  ("support",None)=>sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM support_agents WHERE user_id=?)").bind(&user).fetch_one(&mut *tx).await?,
  ("proposer"|"reviewer",Some(cb))=>{
   if sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM cb_policy WHERE cb=?)").bind(cb).fetch_one(&mut *tx).await?==0{return Err(bad("invalid_action"));}
   sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM cb_members WHERE user_id=? AND cb=? AND role=?)").bind(&user).bind(cb).bind(&b.role).fetch_one(&mut *tx).await?
  },
  _=>return Err(bad("invalid_action"))
 };
 if (current!=0)!=b.expected{return Err(conflict("state_changed"));}
 if b.enabled!=(current!=0){
  match (b.role.as_str(),b.bank.as_deref(),b.enabled){
   ("regulator",None,true)=>{sqlx::query("INSERT INTO regulator_members(user_id) VALUES(?)").bind(&user).execute(&mut *tx).await?;},
   ("regulator",None,false)=>{sqlx::query("DELETE FROM regulator_members WHERE user_id=?").bind(&user).execute(&mut *tx).await?;},
   ("support",None,true)=>{sqlx::query("INSERT INTO support_agents(user_id) VALUES(?)").bind(&user).execute(&mut *tx).await?;},
   ("support",None,false)=>{
    sqlx::query("DELETE FROM support_agents WHERE user_id=?").bind(&user).execute(&mut *tx).await?;
    sqlx::query("UPDATE support_tickets SET agent_id=NULL,updated_at=unixepoch() WHERE agent_id=? AND status='open'").bind(&user).execute(&mut *tx).await?;
   },
   ("proposer"|"reviewer",Some(cb),true)=>{sqlx::query("INSERT INTO cb_members(cb,user_id,role) VALUES(?,?,?)").bind(cb).bind(&user).bind(&b.role).execute(&mut *tx).await?;},
   ("proposer"|"reviewer",Some(cb),false)=>{sqlx::query("DELETE FROM cb_members WHERE cb=? AND user_id=? AND role=?").bind(cb).bind(&user).bind(&b.role).execute(&mut *tx).await?;},
   _=>return Err(bad("invalid_action"))
  }
 }
 let result=json!({"ok":true,"enabled":b.enabled});
 record(&mut tx,&key,actor,"user",&user,&name,"role",req,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}
#[derive(Deserialize)]
pub(crate) struct TicketQuery{page:Option<u32>,q:Option<String>,status:Option<String>}
const TICKET_FILTER:&str="(instr(lower(t.subject),lower(?1))>0 OR instr(lower(u.username),lower(?1))>0 OR t.id=?1)
 AND (?2='all' OR t.status=?2 OR (?2='unassigned' AND t.status='open' AND t.agent_id IS NULL))";
pub(crate) async fn tickets(State(app):State<App>,h:HeaderMap,Query(q):Query<TicketQuery>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:support:{actor}"),60).await?;
 let page=q.page.unwrap_or(0);let status=q.status.as_deref().unwrap_or("all");let q=q.q.as_deref().unwrap_or("").trim();
 if page>100000||q.chars().count()>128||!matches!(status,"all"|"open"|"closed"|"unassigned"){return Err(bad("invalid_action"));}
 let mut tx=app.db.begin().await?;
 let total:i64=sqlx::query_scalar(&format!("SELECT count(*) FROM support_tickets t JOIN users u ON u.id=t.owner_id WHERE {TICKET_FILTER}")).bind(q).bind(status).fetch_one(&mut *tx).await?;
 let page=admin::clamp_page(page,total,20);
 let rows:Vec<String>=sqlx::query_scalar(&format!("SELECT json_object('id',t.id,'subject',t.subject,'owner',u.username,'status',t.status,'agent',(SELECT username FROM users WHERE id=t.agent_id),'updated_at',strftime('%Y-%m-%dT%H:%M:%SZ',t.updated_at,'unixepoch'),'messages',(SELECT count(*) FROM support_messages WHERE ticket=t.id)) FROM support_tickets t JOIN users u ON u.id=t.owner_id WHERE {TICKET_FILTER} ORDER BY (t.status='open') DESC,t.updated_at DESC,t.id LIMIT 20 OFFSET ?3")).bind(q).bind(status).bind(i64::from(page)*20).fetch_all(&mut *tx).await?;
 tx.commit().await?;
 let items=rows.iter().map(|r|json_text(r).map(|v|v.0)).collect::<Api<Vec<_>>>()?;
 Ok(Json(json!({"items":items,"total":total,"size":20,"page":page})))
}
pub(crate) async fn ticket(State(app):State<App>,h:HeaderMap,Path(id):Path<String>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:support:{actor}"),60).await?;
 let id=operation_id(&id)?;
 let raw:Option<String>=sqlx::query_scalar("SELECT json_object('id',t.id,'subject',t.subject,'owner_id',t.owner_id,'owner',u.username,'status',t.status,'agent_id',t.agent_id,'agent',(SELECT username FROM users WHERE id=t.agent_id),
 'messages',json(COALESCE((SELECT json_group_array(json_object('id',id,'sender_kind',sender_kind,'body',body,'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',created_at,'unixepoch'))) FROM (SELECT m.* FROM support_messages m JOIN support_message_sequence s ON s.message=m.id WHERE m.ticket=t.id ORDER BY m.created_at,s.seq LIMIT 200)),'[]'))) FROM support_tickets t JOIN users u ON u.id=t.owner_id WHERE t.id=?").bind(&id).fetch_optional(&app.db).await?;
 json_text(&raw.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TicketEdit{operation_id:String,action:String,body:Option<String>,expected_agent:Option<String>,reason:String,confirm:bool}
pub(crate) async fn edit_ticket(State(app):State<App>,h:HeaderMap,Path(id):Path<String>,Json(b):Json<TicketEdit>)->Api<Json<Value>>{
 let actor=admin::owner_id(&app,admin::owner_token(&h)?).await?;
 throttle(&app,&format!("admin:support-edit:{actor}"),15).await?;
 if !b.confirm||!matches!(b.action.as_str(),"reply"|"close"|"release"){return Err(bad("invalid_action"));}
 let key=operation_id(&b.operation_id)?;let id=operation_id(&id)?;let why=reason(&b.reason)?;
 let body=b.body.as_deref().map(str::trim);
 if b.action=="reply"{
  if !body.is_some_and(|s|(1..=2000).contains(&s.chars().count())){return Err(bad("invalid_action"));}
 }else if body.is_some(){return Err(bad("invalid_action"));}
 // Message content lives in support_messages, not a second copy in the audit.
 let digest=body.map(|s|format!("{:x}",Sha256::digest(s.as_bytes())));
 let req=json!({"ticket_id":id,"action":b.action,"body_sha256":digest,"expected_agent":b.expected_agent,"reason":why});
 let mut tx=writer(&app).await?;
 if let Some(v)=prior(&mut tx,&key,actor,"support",&req).await?{return Ok(Json(v));}
 let row:Option<(String,String,Option<String>,String)>=sqlx::query_as("SELECT t.owner_id,t.status,t.agent_id,u.username FROM support_tickets t JOIN users u ON u.id=t.owner_id WHERE t.id=?").bind(&id).fetch_optional(&mut *tx).await?;
 let (user,status,agent,name)=row.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 if status!="open"{return Err(conflict("state_changed"));}
 if b.action=="reply"{
  let principal=reviewer(&mut tx,actor).await?;
  if sqlx::query_scalar::<_,i64>("SELECT count(*) FROM support_messages WHERE ticket=?").bind(&id).fetch_one(&mut *tx).await?>=200{return Err(conflict("limit"));}
  sqlx::query("INSERT INTO admin_support_replies(message_id,ticket,principal,telegram_admin_id) VALUES(?,?,?,?)").bind(&key).bind(&id).bind(&principal).bind(actor).execute(&mut *tx).await?;
  sqlx::query("INSERT INTO support_messages(id,ticket,sender,sender_kind,body) VALUES(?,?,?,'agent',?)").bind(&key).bind(&id).bind(&principal).bind(body).execute(&mut *tx).await?;
  sqlx::query("UPDATE support_tickets SET updated_at=unixepoch() WHERE id=?").bind(&id).execute(&mut *tx).await?;
 }else if b.action=="close"{
  sqlx::query("UPDATE support_tickets SET status='closed',updated_at=unixepoch() WHERE id=?").bind(&id).execute(&mut *tx).await?;
 }else{
  if agent!=b.expected_agent||agent.is_none(){return Err(conflict("state_changed"));}
  sqlx::query("UPDATE support_tickets SET agent_id=NULL,updated_at=unixepoch() WHERE id=?").bind(&id).execute(&mut *tx).await?;
 }
 let result=json!({"ok":true,"status":if b.action=="close"{"closed"}else{"open"}});
 record(&mut tx,&key,actor,"user",&user,&name,"support",req,result.clone()).await?;
 tx.commit().await?;Ok(Json(result))
}
