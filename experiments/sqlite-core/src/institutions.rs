//! Funded bank applications, scoped bank management and central-bank governance.
use super::*;
use crate::{personal::actor,business::{deposit,emit}};
use serde_json::{Value,json};
fn parse(raw:&str)->Result<Value>{serde_json::from_str(raw).map_err(|_|Error::Invalid)}
fn valid_text(s:&str,min:usize,max:usize)->bool{(min..=max).contains(&s.chars().count())&&!s.chars().any(char::is_control)&&s==s.trim()}
pub async fn bank_quote(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;actor(&mut tx,t).await?;let (fee,capital,collateral,version)=terms(&mut tx).await?;tx.commit().await?;Ok(json!({"currency":"SIM:VLR","fee_minor":fee.to_string(),"capital_minor":capital.to_string(),"collateral_minor":collateral.to_string(),"version":version,"total_minor":(fee+capital+collateral).to_string()}))}
async fn terms(tx:&mut Transaction<'_,Sqlite>)->Result<(i64,i64,i64,i64)>{Ok(sqlx::query_as("SELECT (SELECT value FROM settings WHERE key='bank_fee_minor'),(SELECT value FROM settings WHERE key='bank_capital_minor'),(SELECT value FROM settings WHERE key='bank_collateral_minor'),(SELECT value FROM settings WHERE key='bank_tariff_version')").fetch_one(&mut **tx).await?)}
pub async fn submit_bank(pool:&SqlitePool,t:&[u8],key:Uuid,name:&str,version:i64)->Result<Value>{if !valid_text(name,3,64){return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();let prior:Option<(String,String,i64,String)>=sqlx::query_as("SELECT id,name,tariff_version,status FROM bank_applications WHERE founder=? AND idem=?").bind(&u).bind(&k).fetch_optional(&mut *tx).await?;if let Some((i,n,v,s))=prior{if n!=name||v!=version{return Err(Error::IdempotencyConflict);}tx.commit().await?;return Ok(json!({"id":i,"status":s,"replayed":true}));}let(fee,cap,col,v)=terms(&mut tx).await?;if v!=version{return Err(Error::TariffChanged);}let (source,balance)=deposit(&mut tx,&u).await?;if balance<fee+cap+col{return Err(Error::InsufficientFunds);}let i=id();let a=id();let b=id();for h in [&a,&b]{sqlx::query("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')").bind(h).execute(&mut *tx).await?;}sqlx::query("INSERT INTO bank_applications(id,founder,name,name_key,idem,tariff_version,fee,capital,collateral,source,capital_account,collateral_account) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)").bind(&i).bind(&u).bind(name).bind(name.to_lowercase()).bind(k).bind(v).bind(fee).bind(cap).bind(col).bind(source).bind(a).bind(b).execute(&mut *tx).await?;emit(&mut tx,&i,"bank_application_submitted",json!({"application_id":i})).await?;tx.commit().await?;Ok(json!({"id":i,"status":"under_review","replayed":false}))}
pub async fn bank_decide(pool:&SqlitePool,t:&[u8],application:Uuid,decision:&str,reason:&str)->Result<Value>{
    let mut tx=writer(pool).await?;
    let user=actor(&mut tx,t).await?;
    let result=bank_decide_in_tx(&mut tx,&user,application,decision,reason).await?;
    tx.commit().await?;
    Ok(result)
}
/// Run a bank decision in a caller's authenticated writer transaction, retaining
/// the canonical regulator/founder check and atomic settlement triggers.
pub async fn bank_decide_in_tx(tx:&mut Transaction<'_,Sqlite>,u:&str,application:Uuid,decision:&str,reason:&str)->Result<Value>{
    if !matches!(decision,"approve"|"reject"|"cancel")||!valid_text(reason.trim(),5,500) { return Err(Error::Invalid); }
    let a=application.to_string();let founder:String=sqlx::query_scalar("SELECT founder FROM bank_applications WHERE id=?").bind(&a).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;if decision=="cancel"{if u!=founder{return Err(Error::ScopeDenied);}}else{let allowed:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?)").bind(&u).fetch_one(&mut **tx).await?;if allowed==0||u==founder{return Err(Error::ScopeDenied);}}let prior:Option<(String,String,String)>=sqlx::query_as("SELECT reviewer,decision,reason FROM bank_decisions WHERE application_id=?").bind(&a).fetch_optional(&mut **tx).await?;let replayed=prior.is_some();if let Some((r,d,w))=prior{if r!=u||d!=decision||w!=reason.trim(){return Err(Error::Final);}}else{sqlx::query("INSERT INTO bank_decisions(application_id,reviewer,decision,reason) VALUES(?,?,?,?)").bind(&a).bind(u).bind(decision).bind(reason.trim()).execute(&mut **tx).await?;}let (status,bank):(String,Option<String>)=sqlx::query_as("SELECT status,institution_id FROM bank_applications WHERE id=?").bind(&a).fetch_one(&mut **tx).await?;Ok(json!({"id":a,"status":status,"institution_id":bank,"replayed":replayed}))}
pub async fn bank_cancel(pool:&SqlitePool,t:&[u8],application:Uuid)->Result<Value>{bank_decide(pool,t,application,"cancel","Founder cancellation").await}
pub async fn bank_applications(pool:&SqlitePool,t:&[u8],regulator:bool)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;if regulator{let yes:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?)").bind(&u).fetch_one(&mut *tx).await?;if yes==0{return Err(Error::ScopeDenied);}}let raw:String=sqlx::query_scalar("SELECT json_object('items',json(COALESCE(json_group_array(json_object('id',id,'name',name,'status',status,'institution_id',institution_id,'fee_minor',CAST(fee AS TEXT),'capital_minor',CAST(capital AS TEXT),'collateral_minor',CAST(collateral AS TEXT),'created_at',created_at)), '[]'))) FROM (SELECT * FROM bank_applications WHERE founder=? OR ?=1 ORDER BY created_at DESC LIMIT 100)").bind(u).bind(i64::from(regulator)).fetch_one(&mut *tx).await?;tx.commit().await?;parse(&raw)}
async fn role(tx:&mut Transaction<'_,Sqlite>,bank:&str,u:&str)->Result<Option<String>>{Ok(sqlx::query_scalar("SELECT role FROM bank_management_roles WHERE bank=? AND user_id=? ORDER BY role='owner' DESC LIMIT 1").bind(bank).bind(u).fetch_optional(&mut **tx).await?)}
pub async fn staff_action(pool:&SqlitePool,t:&[u8],key:Uuid,bank:&str,op:&str,username:Option<&str>,new_role:Option<&str>,version:i64)->Result<Value>{if !matches!(op,"invite"|"revoke"|"accept"|"decline")||!(0..1_000_000_000).contains(&version){return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();let payload=json!([bank,op,username,new_role,version]);if let Some(v)=management_replay(&mut tx,&u,&k,&payload).await?{tx.commit().await?;return Ok(v);}let target=if matches!(op,"invite"|"revoke"){if role(&mut tx,bank,&u).await?.as_deref()!=Some("owner"){return Err(Error::ScopeDenied);}let name=username.ok_or(Error::Invalid)?;let target:String=sqlx::query_scalar("SELECT id FROM users WHERE username=?").bind(name).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;if target==u{return Err(Error::Invalid);}target}else{u.clone()};let old:Option<(String,String,i64)>=sqlx::query_as("SELECT role,status,version FROM bank_staff WHERE bank=? AND user_id=?").bind(bank).bind(&target).fetch_optional(&mut *tx).await?;if old.as_ref().map_or(0,|x|x.2)!=version{return Err(Error::Final);}let (r,s)=if op=="invite"{let r=new_role.filter(|s|matches!(*s,"analyst"|"product_manager")).ok_or(Error::Invalid)?;if old.as_ref().is_some_and(|x|matches!(x.1.as_str(),"active"|"invited")){return Err(Error::Final);}if old.is_none(){let full:i64=sqlx::query_scalar("SELECT (SELECT count(*) FROM bank_staff WHERE bank=?) >= (SELECT value FROM settings WHERE key='bank_staff_limit')").bind(bank).fetch_one(&mut *tx).await?;if full!=0{return Err(Error::Limit);}}(r.to_owned(),"invited")}else{let (r,s,_)=old.ok_or(Error::NotFound)?;if op=="revoke"{if !matches!(s.as_str(),"invited"|"active"){return Err(Error::Final);}(r,"revoked")}else{if s!="invited"{return Err(Error::ScopeDenied);}(r,if op=="accept"{"active"}else{"declined"})}};sqlx::query("INSERT INTO bank_staff(bank,user_id,role,status,version) VALUES(?,?,?,?,?) ON CONFLICT(bank,user_id) DO UPDATE SET role=excluded.role,status=excluded.status,version=excluded.version,updated_at=unixepoch()").bind(bank).bind(target).bind(r).bind(s).bind(version+1).execute(&mut *tx).await?;let v=json!({"status":s,"version":version+1,"replayed":false});management_save(&mut tx,bank,&u,&k,op,&payload,&v).await?;tx.commit().await?;Ok(v)}
async fn management_replay(tx:&mut Transaction<'_,Sqlite>,u:&str,k:&str,payload:&Value)->Result<Option<Value>>{let p:Option<(String,String)>=sqlx::query_as("SELECT payload,response FROM bank_management_events WHERE actor=? AND idem=?").bind(u).bind(k).fetch_optional(&mut **tx).await?;if let Some((p,r))=p{if &parse(&p)?!=payload{return Err(Error::IdempotencyConflict);}let mut v=parse(&r)?;v["replayed"]=json!(true);Ok(Some(v))}else{Ok(None)}}
async fn management_save(tx:&mut Transaction<'_,Sqlite>,b:&str,u:&str,k:&str,op:&str,p:&Value,v:&Value)->Result<()> {sqlx::query("INSERT INTO bank_management_events(id,bank,actor,idem,kind,payload,response) VALUES(?,?,?,?,?,?,?)").bind(id()).bind(b).bind(u).bind(k).bind(op).bind(p.to_string()).bind(v.to_string()).execute(&mut **tx).await?;Ok(())}
pub struct Draft<'a>{pub kind:&'a str,pub name:&'a str,pub rate_bps:i64,pub days:i64,pub min:i64,pub max:i64}
pub async fn draft_action(pool:&SqlitePool,t:&[u8],key:Uuid,bank:&str,draft:Uuid,version:i64,fields:Option<Draft<'_>>)->Result<Value>{if !(0..1_000_000_000).contains(&version){return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();let d=draft.to_string();let payload=json!([bank,d,version,fields.as_ref().map(|f|json!([f.kind,f.name,f.rate_bps,f.days,f.min,f.max]))]);if let Some(v)=management_replay(&mut tx,&u,&k,&payload).await?{tx.commit().await?;return Ok(v);}if !matches!(role(&mut tx,bank,&u).await?.as_deref(),Some("owner"|"product_manager")){return Err(Error::ScopeDenied);}let old:Option<(i64,i64)>=sqlx::query_as("SELECT version,archived FROM bank_product_drafts WHERE bank=? AND id=?").bind(bank).bind(&d).fetch_optional(&mut *tx).await?;if old.map_or(0,|v|v.0)!=version||old.is_some_and(|v|v.1!=0){return Err(Error::Final);}let archived=fields.is_none();if let Some(f)=fields{if !valid_text(f.name,3,80)||!matches!(f.kind,"saving"|"loan")||!(0..=10000).contains(&f.rate_bps)||!(1..=365).contains(&f.days)||f.min<1||f.max<f.min||f.max>1_000_000_000{return Err(Error::Invalid);}if old.is_none(){let full:i64=sqlx::query_scalar("SELECT (SELECT count(*) FROM bank_product_drafts WHERE bank=?) >= (SELECT value FROM settings WHERE key='bank_draft_limit')").bind(bank).fetch_one(&mut *tx).await?;if full!=0{return Err(Error::Limit);}}sqlx::query("INSERT INTO bank_product_drafts(bank,id,version,kind,name,rate_bps,days,min_minor,max_minor) VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(bank,id) DO UPDATE SET version=excluded.version,kind=excluded.kind,name=excluded.name,rate_bps=excluded.rate_bps,days=excluded.days,min_minor=excluded.min_minor,max_minor=excluded.max_minor").bind(bank).bind(&d).bind(version+1).bind(f.kind).bind(f.name).bind(f.rate_bps).bind(f.days).bind(f.min).bind(f.max).execute(&mut *tx).await?;}else{if old.is_none(){return Err(Error::NotFound);}sqlx::query("UPDATE bank_product_drafts SET archived=1,version=? WHERE bank=? AND id=?").bind(version+1).bind(bank).bind(&d).execute(&mut *tx).await?;}let v=json!({"id":d,"version":version+1,"archived":archived,"replayed":false});management_save(&mut tx,bank,&u,&k,if archived{"archive"}else{"draft"},&payload,&v).await?;tx.commit().await?;Ok(v)}
pub async fn managed_banks(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let raw:String=sqlx::query_scalar(include_str!("../queries/managed_banks.sql")).bind(u).fetch_one(&mut *tx).await?;tx.commit().await?;parse(&raw)}
pub async fn managed_bank(pool:&SqlitePool,t:&[u8],bank:&str)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let r=role(&mut tx,bank,&u).await?.ok_or(Error::ScopeDenied)?;let raw:String=sqlx::query_scalar(include_str!("../queries/managed_bank.sql")).bind(bank).bind(r).fetch_one(&mut *tx).await?;tx.commit().await?;parse(&raw)}
pub async fn cb_submit(pool:&SqlitePool,t:&[u8],key:Uuid,cb:&str,kind:&str,version:i64,rates:Option<[i64;4]>,amount:Option<i64>,reason:&str)->Result<Value>{cb_submit_to(pool,t,key,cb,kind,version,rates,amount,reason,None).await}
pub async fn cb_submit_to(pool:&SqlitePool,t:&[u8],key:Uuid,cb:&str,kind:&str,version:i64,rates:Option<[i64;4]>,amount:Option<i64>,reason:&str,recipient:Option<&str>)->Result<Value>{if !valid_text(reason.trim(),5,500)||!matches!(kind,"policy"|"issue"|"withdraw"){return Err(Error::Invalid);}let recipient=recipient.map(str::trim).filter(|s|!s.is_empty());if recipient.is_some_and(|s|kind!="issue"||!valid_text(s,3,32)){return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();let payload=json!([cb,kind,version,rates,amount,reason.trim(),recipient]);let prior:Option<(String,String,String,i64,Option<i64>,Option<i64>,Option<i64>,Option<i64>,Option<i64>,String,Option<String>)>=sqlx::query_as("SELECT id,cb,kind,expected_version,key_bps,deposit_bps,lending_bps,reserve_bps,amount,reason,recipient_username FROM cb_proposals WHERE proposer=? AND idem=?").bind(&u).bind(&k).fetch_optional(&mut *tx).await?;if let Some((i,b,s,v,rk,rd,rl,rr,n,w,receiver))=prior{let r=match(rk,rd,rl,rr){(Some(a),Some(b),Some(c),Some(d))=>Some([a,b,c,d]),_=>None};if payload!=json!([b,s,v,r,n,w,receiver]){return Err(Error::IdempotencyConflict);}let status:String=sqlx::query_scalar("SELECT COALESCE((SELECT CASE decision WHEN 'approve' THEN 'approved' ELSE 'rejected' END FROM cb_decisions WHERE proposal=?),'pending')").bind(&i).fetch_one(&mut *tx).await?;tx.commit().await?;return Ok(json!({"id":i,"status":status,"replayed":true}));}let target:Option<String>=if let Some(receiver)=recipient{Some(sqlx::query_scalar("SELECT a.id FROM currency_charters c JOIN accounts a ON a.currency=c.currency AND a.book='velora' AND a.kind='deposit' JOIN users u ON u.id=a.owner_id WHERE c.cb=? AND u.username=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)").bind(cb).bind(receiver).fetch_optional(&mut *tx).await?.ok_or(Error::RecipientUnavailable)?)}else{None};let i=id();sqlx::query("INSERT INTO cb_proposals(id,cb,proposer,idem,kind,expected_version,key_bps,deposit_bps,lending_bps,reserve_bps,amount,reason,recipient_account,recipient_username) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(&i).bind(cb).bind(u).bind(k).bind(kind).bind(version).bind(rates.map(|r|r[0])).bind(rates.map(|r|r[1])).bind(rates.map(|r|r[2])).bind(rates.map(|r|r[3])).bind(amount).bind(reason.trim()).bind(target).bind(recipient).execute(&mut *tx).await?;tx.commit().await?;Ok(json!({"id":i,"status":"pending","replayed":false}))}
pub async fn cb_decide(pool:&SqlitePool,t:&[u8],cb:&str,proposal:Uuid,approve:bool,reason:&str)->Result<Value>{if !valid_text(reason.trim(),5,500){return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let i=proposal.to_string();let allowed:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM cb_members m JOIN cb_proposals p ON p.cb=m.cb WHERE m.cb=? AND m.user_id=? AND m.role='reviewer' AND p.id=? AND p.proposer<>m.user_id)").bind(cb).bind(&u).bind(&i).fetch_one(&mut *tx).await?;if allowed==0{return Err(Error::ScopeDenied);}let d=if approve{"approve"}else{"reject"};let prior:Option<(String,String,String)>=sqlx::query_as("SELECT reviewer,decision,reason FROM cb_decisions WHERE proposal=?").bind(&i).fetch_optional(&mut *tx).await?;let replayed=prior.is_some();if let Some((r,s,w))=prior{if r!=u||s!=d||w!=reason.trim(){return Err(Error::Final);}}else{sqlx::query("INSERT INTO cb_decisions(proposal,reviewer,decision,reason) VALUES(?,?,?,?)").bind(&i).bind(u).bind(d).bind(reason.trim()).execute(&mut *tx).await.map_err(|e|if e.as_database_error().is_some_and(|db|db.message()=="cb recipient unavailable"){Error::RecipientUnavailable}else{Error::Db(e)})?;emit(&mut tx,&id(),"cb_decision",json!({"proposal_id":i,"cb":cb,"status":if approve{"approved"}else{"rejected"}})).await?;}tx.commit().await?;Ok(json!({"id":i,"status":if approve{"approved"}else{"rejected"},"replayed":replayed}))}
pub async fn cb_snapshot(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let raw:String=sqlx::query_scalar(include_str!("../queries/cb_snapshot.sql")).bind(u).fetch_one(&mut *tx).await?;tx.commit().await?;parse(&raw)}
pub async fn cb_public(pool:&SqlitePool)->Result<Value>{let raw:String=sqlx::query_scalar(include_str!("../queries/cb_public.sql")).fetch_one(pool).await?;parse(&raw)}
pub async fn cb_detail(pool:&SqlitePool,cb:&str)->Result<Value>{let raw:String=sqlx::query_scalar(include_str!("../queries/cb_detail.sql")).bind(cb).fetch_optional(pool).await?.ok_or(Error::NotFound)?;parse(&raw)}
pub async fn regulator_permissions(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let n:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?)").bind(u).fetch_one(&mut *tx).await?;tx.commit().await?;Ok(json!({"regulator":n==1}))}
pub async fn regulator_queue(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let n:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?)").bind(&u).fetch_one(&mut *tx).await?;if n==0{return Err(Error::ScopeDenied);}let raw:String=sqlx::query_scalar(include_str!("../queries/regulator_queue.sql")).bind(u).fetch_one(&mut *tx).await?;tx.commit().await?;parse(&raw)}
pub async fn banks(pool:&SqlitePool)->Result<Value>{let raw:String=sqlx::query_scalar("SELECT json_object('items',json(COALESCE(json_group_array(json_object('id',id,'name',name,'currency',currency,'reserve_minor',CAST(reserve_minor AS TEXT),'equity_minor',CAST(equity_minor AS TEXT),'deposit_license',status)),'[]'))) FROM (SELECT r.*,l.status FROM bank_reserve_report r JOIN institution_licenses l ON l.institution_id=r.id AND l.kind='deposit' ORDER BY r.name)").fetch_one(pool).await?;parse(&raw)}

/// Register a new three-letter simulated currency with zero money at inception.
/// A regulator charters it; separate named users govern subsequent emissions.
pub struct Charter<'a> {
    pub code: &'a str,
    pub currency_name: &'a str,
    pub bank_name: &'a str,
    pub proposer: &'a str,
    pub reviewer: &'a str,
    pub daily_issue_cap: i64,
}

pub async fn cb_charter(pool: &SqlitePool, token: &[u8], key: Uuid, input: Charter<'_>) -> Result<Value> {
    let mut tx=writer(pool).await?;
    let regulator=actor(&mut tx,token).await?;
    let result=cb_charter_in_tx(&mut tx,&regulator,key,input).await?;
    tx.commit().await?;
    Ok(result)
}

/// Register a zero-supply synthetic currency within a verified regulator's writer
/// transaction, so the control-plane decision, charter, and audit commit together.
pub async fn cb_charter_in_tx(tx: &mut Transaction<'_,Sqlite>, regulator:&str, key: Uuid, input: Charter<'_>) -> Result<Value> {
    let code = input.code.trim().to_ascii_uppercase();
    let name = input.currency_name.trim();
    let bank_name = input.bank_name.trim();
    let proposer = input.proposer.trim();
    let reviewer = input.reviewer.trim();
    if code.len()!=3 || !code.bytes().all(|b| b.is_ascii_uppercase())
        || !valid_text(name, 2, 64) || !valid_text(bank_name, 3, 80)
        || !valid_text(proposer,3,32) || !valid_text(reviewer,3,32) || proposer==reviewer
        || !(1..=1_000_000_000).contains(&input.daily_issue_cap) {
        return Err(Error::Invalid);
    }
    let currency = format!("SIM:{code}");
    let cb = format!("cb-{}", code.to_ascii_lowercase());
    let allowed: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?)")
        .bind(&regulator).fetch_one(&mut **tx).await?;
    if allowed!=1 { return Err(Error::ScopeDenied); }
    let request = json!([currency,name,bank_name,proposer,reviewer,input.daily_issue_cap]).to_string();
    let key=key.to_string();
    let prior: Option<String> = sqlx::query_scalar("SELECT request FROM currency_charters WHERE regulator=? AND idem=?")
        .bind(&regulator).bind(&key).fetch_optional(&mut **tx).await?;
    if let Some(prior)=prior {
        if prior!=request { return Err(Error::IdempotencyConflict); }
        return Ok(json!({"cb":cb,"currency":currency,"replayed":true}));
    }
    let duplicate: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM currencies WHERE code=?) OR EXISTS(SELECT 1 FROM institutions WHERE id=?)")
        .bind(&currency).bind(&cb).fetch_one(&mut **tx).await?;
    if duplicate==1 { return Err(Error::Duplicate); }
    let mut roles=Vec::new();
    for (role,user) in [("proposer",proposer),("reviewer",reviewer)] {
        let user_id: String = sqlx::query_scalar("SELECT u.id FROM users u WHERE u.username=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id) AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=u.id)")
            .bind(user).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
        roles.push((role,user_id));
    }
    sqlx::query("INSERT INTO currencies(code,name) VALUES(?,?)").bind(&currency).bind(name).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO institutions(id,name,kind,currency) VALUES(?,?,'central_bank',?)")
        .bind(&cb).bind(bank_name).bind(&currency).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO cb_policy(cb,key_bps,deposit_bps,lending_bps,reserve_bps,daily_issue_cap) VALUES(?,500,300,700,1000,?)")
        .bind(&cb).bind(input.daily_issue_cap).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO cb_policy_history SELECT cb,version,key_bps,deposit_bps,lending_bps,reserve_bps,updated_at,NULL FROM cb_policy WHERE cb=?")
        .bind(&cb).execute(&mut **tx).await?;
    for (role,user_id) in roles {
        sqlx::query("INSERT INTO cb_members(cb,user_id,role) VALUES(?,?,?)").bind(&cb).bind(user_id).bind(role).execute(&mut **tx).await?;
    }
    let (equity,asset,liability,fund)=(id(),id(),id(),id());
    for (id,book,kind) in [(&equity,cb.as_str(),"equity"),(&asset,"velora","reserve_asset"),
                            (&liability,cb.as_str(),"reserve_liability"),(&fund,"velora","fund")] {
        sqlx::query("INSERT INTO accounts(id,book,currency,kind) VALUES(?,?,?,?)")
            .bind(id).bind(book).bind(&currency).bind(kind).execute(&mut **tx).await?;
    }
    sqlx::query("INSERT INTO fx_reserves(currency,asset,liability) VALUES(?,?,?)")
        .bind(&currency).bind(&asset).bind(&liability).execute(&mut **tx).await?;
    // Register the existing simulation's quote currency without providing fake
    // liquidity: no seed accounts, orders, clock-driven prices, or genesis funds.
    let market=format!("{code}-VLR");
    sqlx::query("INSERT INTO fx_markets(id,base,quote,active,lot_minor,seed_bid,seed_ask) VALUES(?,?,'SIM:VLR',1,100,1,2)")
        .bind(&market).bind(&currency).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO cb_facilities(cb,equity,asset,liability,fund) VALUES(?,?,?,?,?)")
        .bind(&cb).bind(&equity).bind(&asset).bind(&liability).bind(&fund).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO currency_charters(cb,currency,regulator,idem,request) VALUES(?,?,?,?,?)")
        .bind(&cb).bind(&currency).bind(&regulator).bind(&key).bind(request).execute(&mut **tx).await?;
    emit(tx,&id(),"currency_chartered",json!({"cb":cb,"currency":currency})).await?;
    Ok(json!({"cb":cb,"currency":currency,"replayed":false}))
}
