//! Operator-configured, signed, durable payment webhooks. Never accepts arbitrary client URLs.
use super::*;
use ring::hmac;
use std::collections::HashSet;
use url::Url;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config { terminal_id:Uuid, webhook_url:Option<String>, signing_secret:Option<String>, return_url:Option<String> }
pub(crate) struct Target { terminal_id:String, version:String, endpoint:Url, secret:String }
#[derive(sqlx::FromRow)]
struct Event { id:String, payload:String, attempts:i64 }
fn hex(bytes:&[u8])->String { bytes.iter().map(|b|format!("{b:02x}")).collect::<Vec<_>>().join("") }
fn signature(secret:&str,timestamp:i64,body:&str)->String {
 let key=hmac::Key::new(hmac::HMAC_SHA256,secret.as_bytes());
 let data=format!("{timestamp}.{body}");
 hex(hmac::sign(&key,data.as_bytes()).as_ref())
}
fn https(value:&str)->Option<Url>{
 if value.len()>2048{return None;}
 let u=Url::parse(value).ok()?;
 if u.scheme()!="https"||u.host_str().is_none()||!u.username().is_empty()||u.password().is_some()||u.fragment().is_some(){return None;}
 Some(u)
}
pub(crate) async fn configure(db:&SqlitePool)->Result<Vec<Target>,Box<dyn std::error::Error>>{
 let raw=std::env::var("VELORA_PAY_TARGETS").unwrap_or_else(|_|"[]".into());
 let config:Vec<Config>=serde_json::from_str(&raw).map_err(|_|"Invalid VELORA_PAY_TARGETS JSON")?;
 if config.len()>100{return Err("Too many Velora Pay targets".into());}
 let mut seen=HashSet::new();let mut targets=Vec::new();let mut tx=db.begin().await?;
 sqlx::query("DELETE FROM pay_webhook_targets").execute(&mut *tx).await?;
 for item in config {
  let terminal_id=item.terminal_id.to_string();
  if !seen.insert(terminal_id.clone()){return Err("Duplicate Velora Pay terminal".into());}
  let return_url=match item.return_url {Some(u)=>Some(https(&u).ok_or("Invalid HTTPS return URL")?.to_string()),None=>None};
  let version=match (item.webhook_url,item.signing_secret){
   (Some(endpoint),Some(secret))=>{
    let endpoint=https(&endpoint).ok_or("Invalid HTTPS webhook endpoint")?;
    if secret.len()!=64||!secret.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Webhook signing secret must be 64 hex characters".into());}
    let version=hex(&Sha256::digest(format!("{}\n{}",endpoint,secret).as_bytes()));
    targets.push(Target{terminal_id:terminal_id.clone(),version:version.clone(),endpoint,secret});Some(version)
   },
   (None,None)=>None,
   _=>return Err("Webhook endpoint and secret must be configured together".into())
  };
  if version.is_none()&&return_url.is_none(){return Err("Empty Velora Pay target".into());}
  sqlx::query("INSERT INTO pay_webhook_targets(terminal_id,version,return_url) VALUES(?,?,?)").bind(&terminal_id).bind(version).bind(return_url).execute(&mut *tx).await?;
 }
 tx.commit().await?;Ok(targets)
}
async fn deliver(db:&SqlitePool,client:&reqwest::Client,target:&Target)->Result<(),sqlx::Error>{
 // A lease makes delivery at-least-once across crashes or multiple workers.
 let event:Option<Event>=sqlx::query_as("UPDATE pay_webhook_events SET attempts=attempts+1,lease_until=unixepoch()+60 WHERE id=(SELECT id FROM pay_webhook_events WHERE terminal_id=? AND version=? AND delivered_at IS NULL AND attempts<12 AND next_attempt_at<=unixepoch() AND lease_until<=unixepoch() ORDER BY next_attempt_at,created_at,enqueue_order LIMIT 1) RETURNING id,payload,attempts").bind(&target.terminal_id).bind(&target.version).fetch_optional(db).await?;
 let Some(event)=event else{return Ok(());};
 let timestamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
 let signed=signature(&target.secret,timestamp,&event.payload);
 let result=client.post(target.endpoint.clone()).header("Content-Type","application/json").header("Velora-Timestamp",timestamp.to_string()).header("Velora-Signature",format!("v1={signed}")).header("Velora-Event-Id",&event.id).body(event.payload).send().await;
 if result.as_ref().is_ok_and(|r|r.status().is_success()){
  sqlx::query("UPDATE pay_webhook_events SET delivered_at=unixepoch(),lease_until=0 WHERE id=? AND attempts=?").bind(&event.id).bind(event.attempts).execute(db).await?;
 }else{
  let delay=(5i64*(1i64<<event.attempts.min(10) as u32)).min(3600);
  sqlx::query("UPDATE pay_webhook_events SET next_attempt_at=unixepoch()+?,lease_until=0 WHERE id=? AND attempts=?").bind(delay).bind(&event.id).bind(event.attempts).execute(db).await?;
  tracing::warn!(event_id=%event.id,attempt=event.attempts,"Velora Pay webhook delivery failed");
 }
 Ok(())
}
pub(crate) fn spawn(db:SqlitePool,targets:Vec<Target>)->Result<(),reqwest::Error>{
 if targets.is_empty(){return Ok(());}
 let client=reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(10)).connect_timeout(Duration::from_secs(5)).no_proxy().build()?;
 tokio::spawn(async move{
  let mut tick=tokio::time::interval(Duration::from_secs(2));tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
  loop{tick.tick().await;for target in &targets{if deliver(&db,&client,target).await.is_err(){tracing::error!("Velora Pay webhook queue operation failed");}}}
 });Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn target_urls(){assert!(https("https://merchant.example/hook").is_some());assert!(https("http://merchant.example/hook").is_none());assert!(https("https://user:pass@merchant.example/hook").is_none());}
 #[test] fn signing_changes_with_payload(){let secret="a".repeat(64);let v=signature(&secret,123,"{}");assert_eq!(v.len(),64);assert_ne!(v,signature(&secret,124,"{}"));assert_ne!(v,signature(&secret,123,"{\"x\":1}"));}
}
