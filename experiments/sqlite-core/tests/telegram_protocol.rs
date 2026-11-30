use velora_sqlite_core::{self as core,auth,telegram,Error};
use hmac::{Hmac,Mac};
use sha2::{Sha256,Digest};
use serde_json::Value;
use std::time::{SystemTime,UNIX_EPOCH};
use uuid::Uuid;
struct Temp(std::path::PathBuf);
impl Temp{fn new()->Self{let p=std::env::temp_dir().join(format!("velora-tg-{}",Uuid::new_v4()));std::fs::create_dir(&p).unwrap();Self(p)}}
impl Drop for Temp{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn hash(v:&Value)->Vec<u8>{Sha256::digest(v["token"].as_str().unwrap().as_bytes()).to_vec()}
fn proof(bot:&str,tid:i64,query:&str,age:u64)->String{
 let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()-age;
 let date=now.to_string();let user=serde_json::json!({"id":tid,"first_name":"Test"}).to_string();
 let mut mac=Hmac::<Sha256>::new_from_slice(b"WebAppData").unwrap();mac.update(bot.as_bytes());
 let mut signer=Hmac::<Sha256>::new_from_slice(&mac.finalize().into_bytes()).unwrap();
 signer.update(format!("auth_date={date}\nquery_id={query}\nuser={user}").as_bytes());
 let sig=signer.finalize().into_bytes().iter().map(|b|format!("{b:02x}")).collect::<Vec<_>>().join("");
 let mut out=url::form_urlencoded::Serializer::new(String::new());out.append_pair("auth_date",&date).append_pair("query_id",query).append_pair("user",&user).append_pair("hash",&sig);out.finish()
}
#[tokio::test]
async fn signed_exchange_link_revoke_and_replay(){
 let dir=Temp::new();let db=core::open(&dir.0.join("db.sqlite3")).await.unwrap();
 let pass="fixture-password-long";let a=auth::register_user(&db,"alice",pass.into()).await.unwrap();let b=auth::register_user(&db,"bob",pass.into()).await.unwrap();let ha=hash(&a);let hb=hash(&b);
 let bot="local-test-fixture-not-a-real-bot-token";let tid=12345678;let p=proof(bot,tid,"one",0);
 assert!(telegram::exchange(&db,&p,bot).await.is_err());
 let cmd=telegram::begin(&db,&ha).await.unwrap();let code=cmd["command"].as_str().unwrap().strip_prefix("/link ").unwrap();
 assert!(telegram::confirm(&db,&ha,tid).await.is_err());assert!(telegram::claim(&db,tid,code).await.unwrap());assert!(!telegram::claim(&db,tid+1,code).await.unwrap());assert!(telegram::confirm(&db,&hb,tid).await.is_err());telegram::confirm(&db,&ha,tid).await.unwrap();
 let other=telegram::begin(&db,&hb).await.unwrap();let other=other["command"].as_str().unwrap().strip_prefix("/link ").unwrap();assert!(!telegram::claim(&db,tid,other).await.unwrap());
 assert!(telegram::exchange(&db,&p,bot).await.is_err());
 assert!(telegram::consent(&db,&ha,None,"enable",Some("wrong".into()),None).await.is_err());
 telegram::consent(&db,&ha,None,"enable",Some(pass.into()),None).await.unwrap();
 assert!(telegram::exchange(&db,&proof(bot,tid,"old",301),bot).await.is_err());assert!(telegram::exchange(&db,&p,"wrong-key").await.is_err());
 let issued=telegram::exchange(&db,&p,bot).await.unwrap();let token=issued["token"].as_str().unwrap();
 assert_eq!(telegram::read(&db,token,"home").await.unwrap()["username"],"alice");
 for view in ["cards","history","notifications"]{assert_eq!(telegram::read(&db,token,view).await.unwrap()["simulation"],true);}
 assert!(telegram::read(&db,token,"transfers").await.is_err());assert!(telegram::read(&db,a["token"].as_str().unwrap(),"home").await.is_err());assert!(core::reads::accounts(&db,&hash(&issued)).await.is_err());
 assert!(matches!(telegram::exchange(&db,&p,bot).await,Err(Error::MiniReplay)));
 // Reset only the rate bucket in this disposable database; test cap across five unique proofs.
 for i in 0..4{sqlx::query("DELETE FROM auth_attempts WHERE bucket=?").bind(format!("mini:exchange:{tid}")).execute(&db).await.unwrap();telegram::exchange(&db,&proof(bot,tid,&format!("unique{i}"),0),bot).await.unwrap();}
 assert_eq!(telegram::settings(&db,&ha).await.unwrap()["active_sessions"],3);
 telegram::consent(&db,&ha,None,"revoke",None,None).await.unwrap();assert!(telegram::read(&db,token,"home").await.is_err());
 sqlx::query("DELETE FROM auth_attempts WHERE bucket=?").bind(format!("mini:exchange:{tid}")).execute(&db).await.unwrap();assert!(matches!(telegram::exchange(&db,&p,bot).await,Err(Error::MiniReplay)));
 let fresh=telegram::exchange(&db,&proof(bot,tid,"fresh",0),bot).await.unwrap();assert!(telegram::logout(&db,fresh["token"].as_str().unwrap()).await.unwrap());assert!(telegram::read(&db,fresh["token"].as_str().unwrap(),"home").await.is_err());
 let fresh=telegram::exchange(&db,&proof(bot,tid,"password",0),bot).await.unwrap();auth::change_password(&db,&ha,None,pass.into(),"replacement-password-long".into(),None).await.unwrap();assert!(telegram::read(&db,fresh["token"].as_str().unwrap(),"home").await.is_err());
 telegram::unlink(&db,&hash(&auth::login(&db,None,"alice","replacement-password-long".into(),None).await.unwrap())).await.unwrap();assert!(telegram::summary(&db,tid).await.unwrap().is_none());db.close().await;
}
