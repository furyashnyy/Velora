//! DB-local durable scheduling. Savepoint rolls back failed domain work before recording a retry.
use super::*;
use serde_json::{Value,json};
async fn work(tx:&mut Transaction<'_,Sqlite>,name:&str)->Result<usize>{match name{
 "payments"=>{let expired=network::expire_tx(tx).await?;let released=control_finance::release_due_in_tx(tx).await?;Ok(expired+released+control_finance::payouts_due_in_tx(tx).await?)},
 "savings"=>economy::mature_savings_tx(tx).await,
 "jobs"=>economy::expire_jobs_tx(tx).await,
 "protection"=>economy::expire_protection_tx(tx).await,
 "cleanup"=>{let (a,b,c)=security::cleanup_tx(tx).await?;auth::cleanup_tx(tx).await?;telegram::cleanup_tx(tx).await?;let n=sqlx::query("DELETE FROM maintenance_runs WHERE finished_at<unixepoch()-(SELECT value FROM settings WHERE key='maintenance_retention_seconds')").execute(&mut **tx).await?.rows_affected();Ok((a+b+c+n) as usize)},
 _=>Err(Error::Invalid)}}
async fn setting(tx:&mut Transaction<'_,Sqlite>,key:&str)->Result<i64>{let n:i64=sqlx::query_scalar("SELECT value FROM settings WHERE key=?").bind(key).fetch_one(&mut **tx).await?;if !(1..=31_536_000).contains(&n){return Err(Error::Invalid);}Ok(n)}
fn error_class(e:&Error)->&'static str{match e{Error::Db(_)=>"database_error",Error::Migration(_)=>"migration_error",_=>"domain_error"}}
pub async fn run_due(pool:&SqlitePool)->Result<Option<Value>>{
 let mut tx=writer(pool).await?;
 let job:Option<(String,i64,i64)>=sqlx::query_as("SELECT name,period_seconds,failures FROM maintenance_schedules WHERE next_run_at<=unixepoch() ORDER BY next_run_at,name LIMIT 1").fetch_optional(&mut *tx).await?;
 let Some((name,period,failures))=job else{tx.commit().await?;return Ok(None);};
 let started:i64=sqlx::query_scalar("SELECT unixepoch()").fetch_one(&mut *tx).await?;
 sqlx::query("SAVEPOINT maintenance_work").execute(&mut *tx).await?;
 let result=work(&mut tx,&name).await;
 let (affected,error,attempts,delay,outcome)=match result{
  Ok(n)=>{sqlx::query("RELEASE maintenance_work").execute(&mut *tx).await?;let batch=if name=="payments"{100}else{sqlx::query_scalar::<_,i64>("SELECT value FROM settings WHERE key='economy_worker_batch'").fetch_one(&mut *tx).await?};(Some(n as i64),None,0,if name!="cleanup"&&n as i64>=batch{1}else{period},"ok")},
  Err(e)=>{sqlx::query("ROLLBACK TO maintenance_work").execute(&mut *tx).await?;sqlx::query("RELEASE maintenance_work").execute(&mut *tx).await?;let attempts=(failures+1).min(5);let delay=if attempts==5{setting(&mut tx,"maintenance_dead_letter_seconds").await?}else{(period*(1_i64<<attempts)).min(setting(&mut tx,"maintenance_retry_cap_seconds").await?)};(None,Some(error_class(&e)),attempts,delay,if attempts==5{"dead_letter"}else{"retry"})}};
 let finished:i64=sqlx::query_scalar("SELECT max(unixepoch(),?)").bind(started).fetch_one(&mut *tx).await?;
 sqlx::query("UPDATE maintenance_schedules SET failures=?,last_attempt_at=?,last_success_at=CASE WHEN ?='ok' THEN ? ELSE last_success_at END,last_count=CASE WHEN ?='ok' THEN ? ELSE last_count END,last_error=?,next_run_at=? WHERE name=?").bind(attempts).bind(started).bind(outcome).bind(finished).bind(outcome).bind(affected).bind(error).bind(finished+delay).bind(&name).execute(&mut *tx).await?;
 sqlx::query("INSERT INTO maintenance_runs(id,name,started_at,finished_at,outcome,affected,error_class) VALUES(?,?,?,?,?,?,?)").bind(id()).bind(&name).bind(started).bind(finished).bind(outcome).bind(affected).bind(error).execute(&mut *tx).await?;
 tx.commit().await?;Ok(Some(json!({"name":name,"outcome":outcome,"affected":affected,"error_class":error,"failures":attempts,"retry_in_seconds":delay})))
}
pub async fn status(pool:&SqlitePool)->Result<Value>{let raw:String=sqlx::query_scalar("SELECT json_object('items',json((SELECT json_group_array(json_object('name',name,'period_seconds',period_seconds,'next_run_at',strftime('%Y-%m-%dT%H:%M:%SZ',next_run_at,'unixepoch'),'failures',failures,'last_attempt_at',strftime('%Y-%m-%dT%H:%M:%SZ',last_attempt_at,'unixepoch'),'last_success_at',strftime('%Y-%m-%dT%H:%M:%SZ',last_success_at,'unixepoch'),'last_count',last_count,'last_error',last_error)) FROM (SELECT * FROM maintenance_schedules ORDER BY name))),'dead_letters_24h',(SELECT count(*) FROM maintenance_runs WHERE outcome='dead_letter' AND finished_at>unixepoch()-86400),'stored_outbox_events',(SELECT count(*) FROM outbox))").fetch_one(pool).await?;serde_json::from_str(&raw).map_err(|_|Error::Invalid)}
