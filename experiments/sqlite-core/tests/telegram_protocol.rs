use velora_sqlite_core::{self as core,auth,telegram,Error};
use hmac::{Hmac,Mac};
use sha2::{Sha256,Digest};
use serde_json::Value;
use std::time::{SystemTime,UNIX_EPOCH};
use uuid::Uuid;
// These fixtures share one process-wide password hashing permit in the default configuration.
static PASSWORD_FIXTURE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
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
 let _fixture=PASSWORD_FIXTURE.lock().await;
 let dir=Temp::new();let db=core::open(&dir.0.join("db.sqlite3")).await.unwrap();
 let pass="fixture-password-long";let a=auth::register_user(&db,"alice",pass.into()).await.unwrap();let b=auth::register_user(&db,"bob",pass.into()).await.unwrap();let ha=hash(&a);let hb=hash(&b);
 let bot="local-test-fixture-not-a-real-bot-token";let tid=12345678;let p=proof(bot,tid,"one",0);
 assert!(telegram::exchange(&db,&p,bot).await.is_err());
 let cmd=telegram::begin(&db,&ha).await.unwrap();let code=cmd["command"].as_str().unwrap().strip_prefix("/link ").unwrap();
 assert!(telegram::confirm(&db,&ha,tid).await.is_err());assert!(telegram::claim(&db,tid,code).await.unwrap());assert!(!telegram::claim(&db,tid+1,code).await.unwrap());assert!(telegram::confirm(&db,&hb,tid).await.is_err());telegram::confirm(&db,&ha,tid).await.unwrap();
 let other=telegram::begin(&db,&hb).await.unwrap();let other=other["command"].as_str().unwrap().strip_prefix("/link ").unwrap();assert!(!telegram::claim(&db,tid,other).await.unwrap());
 assert_eq!(telegram::settings(&db,&ha).await.unwrap()["enabled"],true);
 assert!(telegram::consent(&db,&ha,None,"enable",Some("wrong".into()),None).await.is_err());
 telegram::consent(&db,&ha,None,"enable",Some(pass.into()),None).await.unwrap();
 assert!(telegram::exchange(&db,&proof(bot,tid,"old",301),bot).await.is_err());assert!(telegram::exchange(&db,&p,"wrong-key").await.is_err());
 let issued=telegram::exchange(&db,&p,bot).await.unwrap();let token=issued["token"].as_str().unwrap();
 assert_eq!(telegram::read(&db,token,"home").await.unwrap()["username"],"alice");
 for view in ["cards","history","notifications"]{assert_eq!(telegram::read(&db,token,view).await.unwrap()["simulation"],true);}
 assert!(telegram::read(&db,token,"transfers").await.is_err());assert!(telegram::read(&db,a["token"].as_str().unwrap(),"home").await.is_err());assert!(core::reads::accounts(&db,&hash(&issued)).await.is_err());
 assert!(matches!(telegram::exchange(&db,&p,bot).await,Err(Error::MiniReplay)));
 // Reset only the rate bucket in this disposable database; check that all five unique sessions remain active.
 for i in 0..4{sqlx::query("DELETE FROM auth_attempts WHERE bucket=?").bind(format!("mini:exchange:{tid}")).execute(&db).await.unwrap();telegram::exchange(&db,&proof(bot,tid,&format!("unique{i}"),0),bot).await.unwrap();}
 assert_eq!(telegram::settings(&db,&ha).await.unwrap()["active_sessions"],5);
 telegram::consent(&db,&ha,None,"revoke",None,None).await.unwrap();assert!(telegram::read(&db,token,"home").await.is_err());
 sqlx::query("DELETE FROM auth_attempts WHERE bucket=?").bind(format!("mini:exchange:{tid}")).execute(&db).await.unwrap();assert!(matches!(telegram::exchange(&db,&p,bot).await,Err(Error::MiniReplay)));
 let fresh=telegram::exchange(&db,&proof(bot,tid,"fresh",0),bot).await.unwrap();assert!(telegram::logout(&db,fresh["token"].as_str().unwrap()).await.unwrap());assert!(telegram::read(&db,fresh["token"].as_str().unwrap(),"home").await.is_err());
 let fresh=telegram::exchange(&db,&proof(bot,tid,"password",0),bot).await.unwrap();auth::change_password(&db,&ha,None,pass.into(),"replacement-password-long".into(),None).await.unwrap();assert!(telegram::read(&db,fresh["token"].as_str().unwrap(),"home").await.is_err());
 telegram::unlink(&db,&hash(&auth::login(&db,None,"alice","replacement-password-long".into(),None).await.unwrap())).await.unwrap();assert!(telegram::summary(&db,tid).await.unwrap().is_none());db.close().await;
}

#[tokio::test]
async fn passwordless_verified_email_bank_and_step_up(){
 let _fixture=PASSWORD_FIXTURE.lock().await;
 let dir=Temp::new();let db=core::open(&dir.0.join("db.sqlite3")).await.unwrap();
 let bot="local-test-fixture-not-a-real-bot-token";let tid=9876543;
 let init=proof(bot,tid,"new-account",0);
 let a=telegram::register_telegram(&db,&init,bot,"passwordless_user").await.unwrap();
 let m=a["token"].as_str().unwrap();
 assert!(telegram::bank_session(&db,m,&init,bot,None,None,None).await.is_err());
 assert!(telegram::resume(&db,m,&proof(bot,tid+1,"wrong",0),bot).await.is_err());
 let (state,code)=telegram::attach_email(&db,m,"person@example.test").await.unwrap();
 assert_eq!(state["email_verified"],false);
 let uid:String=sqlx::query_scalar("SELECT user_id FROM telegram_links WHERE telegram_id=?").bind(tid).fetch_one(&db).await.unwrap();
 let email:Option<String>=sqlx::query_scalar("SELECT email FROM users WHERE id=?").bind(&uid).fetch_one(&db).await.unwrap();assert!(email.is_none());
 assert!(telegram::confirm_email(&db,m,"person@example.test",&code).await.is_err());
 assert!(telegram::email_state(&db,m).await.unwrap()["challenge_expires_in"].is_null());
 assert!(telegram::finish_email_delivery(&db,m,"person@example.test",&code,false).await.unwrap());
 let (_,code)=telegram::attach_email(&db,m,"person@example.test").await.unwrap();
 assert!(telegram::finish_email_delivery(&db,m,"person@example.test",&code,true).await.unwrap());
 assert!(telegram::email_state(&db,m).await.unwrap()["challenge_expires_in"].as_i64().unwrap()>0);
 assert!(telegram::confirm_email(&db,m,"wrong@example.test",&code).await.is_err());
 telegram::confirm_email(&db,m,"person@example.test",&code).await.unwrap();
 assert!(telegram::confirm_email(&db,m,"person@example.test",&code).await.is_err());
 let bank=telegram::bank_session(&db,m,&init,bot,None,None,None).await.unwrap();
 let t=hash(&bank);
 assert_eq!(core::reads::accounts(&db,&t).await.unwrap()["telegram_only"],true);
 assert!(auth::login(&db,None,"passwordless_user","fixture-password-long".into(),None).await.is_err());
 assert!(telegram::unlink(&db,&t).await.is_err());
 let same=telegram::bank_session(&db,m,&init,bot,None,None,bank["token"].as_str()).await.unwrap();assert_eq!(same["token"],bank["token"]);
 let (_,step)=core::reauth::issue(&db,&t,"delete").await.unwrap();
 let phrase="я согласен с удалением моего аккаунта";
 assert!(core::account::request(&db,&t,None,"bad".into(),phrase,None).await.is_err());
 core::account::request(&db,&t,None,step,phrase,None).await.unwrap();
 assert_eq!(core::account::status(&db,&t).await.unwrap()["pending"],true);
 core::account::cancel(&db,&t).await.unwrap();
 assert_eq!(core::account::status(&db,&t).await.unwrap()["pending"],false);
 let grant="ab".repeat(32);
 sqlx::query("INSERT INTO telegram_oidc_grants VALUES(?,?,unixepoch()+300)").bind(Sha256::digest(grant.as_bytes()).to_vec()).bind(tid).execute(&db).await.unwrap();
 let web=telegram::oidc_login(&db,&grant,None,None).await.unwrap();
 assert!(telegram::oidc_login(&db,&grant,None,None).await.is_err());
 assert!(telegram::logout(&db,m).await.unwrap());
 assert!(core::reads::accounts(&db,&t).await.is_err());
 assert!(core::reads::accounts(&db,&hash(&web)).await.is_ok());
 db.close().await;
}

#[tokio::test]
async fn separate_admin_exchange_rejects_replay_and_wrong_identity(){
 let dir=Temp::new();let db=core::open(&dir.0.join("db.sqlite3")).await.unwrap();
 let bot="local-test-fixture-not-a-real-bot-token";let tid=9876543210;
 let p=proof(bot,tid,"admin",0);
 assert!(telegram::owner_exchange(&db,&p,bot,tid+1).await.is_err());
 assert!(telegram::owner_exchange(&db,&p,"incorrect",tid).await.is_err());
 assert!(telegram::owner_exchange(&db,&proof(bot,tid,"old-admin",301),bot,tid).await.is_err());
 let d=telegram::owner_exchange(&db,&p,bot,tid).await.unwrap();
 assert_eq!(d["scope"],"owner:admin");assert_eq!(d["expires_in"],900);
 let token=d["token"].as_str().unwrap();
 assert_eq!(telegram::owner_identity(&db,token).await.unwrap(),tid);
 assert!(telegram::read(&db,token,"home").await.is_err());
 assert!(matches!(telegram::owner_exchange(&db,&p,bot,tid).await,Err(Error::MiniReplay)));
 assert!(telegram::owner_logout(&db,token).await.unwrap());
 assert!(telegram::owner_identity(&db,token).await.is_err());
 db.close().await;
}
#[tokio::test]
async fn suspension_prevents_new_bank_and_mini_sessions_without_deleting_account(){
 let _fixture=PASSWORD_FIXTURE.lock().await;
 let dir=Temp::new();let db=core::open(&dir.0.join("db.sqlite3")).await.unwrap();
 let pass="fixture-password-long";let a=auth::register_user(&db,"suspend_test",pass.into()).await.unwrap();let h=hash(&a);
 let uid:String=sqlx::query_scalar("SELECT user_id FROM sessions WHERE token_hash=?").bind(&h).fetch_one(&db).await.unwrap();
 let tid=12345678;let cmd=telegram::begin(&db,&h).await.unwrap();let code=cmd["command"].as_str().unwrap().strip_prefix("/link ").unwrap();
 assert!(telegram::claim(&db,tid,code).await.unwrap());telegram::confirm(&db,&h,tid).await.unwrap();
 sqlx::query("INSERT INTO admin_suspensions(user_id,telegram_admin_id) VALUES(?,?)").bind(&uid).bind(999i64).execute(&db).await.unwrap();
 sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(&uid).execute(&db).await.unwrap();
 assert!(auth::login(&db,None,"suspend_test",pass.into(),None).await.is_err());
 let bot="local-test-fixture-not-a-real-bot-token";let p=proof(bot,tid,"suspended",0);
 assert!(telegram::exchange(&db,&p,bot).await.is_err());
 assert!(telegram::summary(&db,tid).await.unwrap().is_none());
 sqlx::query("DELETE FROM admin_suspensions WHERE user_id=?").bind(&uid).execute(&db).await.unwrap();
 assert!(auth::login(&db,None,"suspend_test",pass.into(),None).await.is_ok());
 assert!(telegram::exchange(&db,&proof(bot,tid,"restored",0),bot).await.is_ok());
 db.close().await;
}

#[tokio::test]
async fn verified_telegram_account_can_set_first_password_and_keeps_telegram_consent() {
    let _fixture=PASSWORD_FIXTURE.lock().await;
    let dir=Temp::new();
    let db=core::open(&dir.0.join("db.sqlite3")).await.unwrap();
    let bot="local-test-fixture-not-a-real-bot-token";
    let tid=41738426;
    let init=proof(bot,tid,"initial-password",0);
    let mini=telegram::register_telegram(&db,&init,bot,"dual_login_user").await.unwrap();
    let token=mini["token"].as_str().unwrap();
    let uid:String=sqlx::query_scalar("SELECT user_id FROM telegram_links WHERE telegram_id=?")
        .bind(tid).fetch_one(&db).await.unwrap();
    let unverified=[7;32];
    sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+900)")
        .bind(unverified.to_vec()).bind(&uid).execute(&db).await.unwrap();
    assert_eq!(core::reads::accounts(&db,&unverified).await.unwrap()["email_verified"],false);
    assert!(matches!(core::reauth::issue(&db,&unverified,"password_set").await,Err(Error::ScopeDenied)));
    assert!(matches!(auth::verify_initial_password(&db,&unverified,"000000".into()).await,Err(Error::ScopeDenied)));
    let email="dual-login@example.test";
    let (_,attach)=telegram::attach_email(&db,token,email).await.unwrap();
    assert!(telegram::finish_email_delivery(&db,token,email,&attach,true).await.unwrap());
    telegram::confirm_email(&db,token,email,&attach).await.unwrap();
    let bank=telegram::bank_session(&db,token,&init,bot,None,None,None).await.unwrap();
    let session=hash(&bank);
    let info=core::reads::accounts(&db,&session).await.unwrap();
    assert_eq!(info["email_verified"],true);
    assert_eq!(info["telegram_only"],true);
    assert!(matches!(core::email_auth::login(&db,None,email,"test-initial-password".into(),None).await,Err(Error::Unauthorized)));
    let (_,incorrect_purpose)=core::reauth::issue(&db,&session,"mfa_begin").await.unwrap();
    assert!(matches!(auth::verify_initial_password(&db,&session,incorrect_purpose).await,Err(Error::PasswordIncorrect)));
    let (recipient,code)=core::reauth::issue(&db,&session,"password_set").await.unwrap();
    assert_eq!(recipient,email);
    assert!(matches!(auth::verify_initial_password(&db,&unverified,code.clone()).await,Err(Error::PasswordIncorrect)));
    assert!(matches!(auth::set_initial_password(&db,&session,None,&code,"test-initial-password".into(),None).await,Err(Error::PasswordIncorrect)));
    let wrong=if code=="000000"{"000001"}else{"000000"};
    assert!(matches!(auth::verify_initial_password(&db,&session,wrong.into()).await,Err(Error::PasswordIncorrect)));
    let first=auth::verify_initial_password(&db,&session,code.clone()).await.unwrap();
    assert_eq!(first["expires_in"],300);
    let first=first["proof"].as_str().unwrap();
    assert!(matches!(auth::verify_initial_password(&db,&session,code).await,Err(Error::PasswordIncorrect)));
    assert!(matches!(auth::set_initial_password(&db,&unverified,None,first,"test-initial-password".into(),None).await,Err(Error::PasswordIncorrect)));
    assert_eq!(core::reads::accounts(&db,&session).await.unwrap()["telegram_only"],true);
    let (_,replaced)=core::reauth::issue(&db,&session,"password_set").await.unwrap();
    assert!(matches!(auth::set_initial_password(&db,&session,None,first,"test-initial-password".into(),None).await,Err(Error::PasswordIncorrect)));
    let grant=auth::verify_initial_password(&db,&session,replaced).await.unwrap();
    let grant=grant["proof"].as_str().unwrap();
    let key=auth::developer_issue(&db,&session,None,"fixture key","accounts:read",None).await.unwrap();
    auth::set_initial_password(&db,&session,None,grant,"test-initial-password".into(),None).await.unwrap();
    assert!(matches!(auth::set_initial_password(&db,&session,None,grant,"test-second-password".into(),None).await,Err(Error::Unauthorized)));
    assert!(core::reads::accounts(&db,&unverified).await.is_err());
    assert!(telegram::resume(&db,token,&init,bot).await.is_err());
    assert!(auth::developer_read(&db,key["key"].as_str().unwrap(),"accounts:read").await.is_err());
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM session_events WHERE user_id=? AND kind='password_changed'").bind(&uid).fetch_one(&db).await.unwrap();
    assert_eq!(count,1);
    let login=core::email_auth::login(&db,None,email,"test-initial-password".into(),None).await.unwrap();
    let now=hash(&login);
    assert_eq!(core::reads::accounts(&db,&now).await.unwrap()["telegram_only"],false);
    assert!(matches!(auth::set_initial_password(&db,&now,None,grant,"test-second-password".into(),None).await,Err(Error::ScopeDenied)));
    let fresh_init=proof(bot,tid,"after-password",0);
    let fresh=telegram::exchange(&db,&fresh_init,bot).await.unwrap();
    let fresh_bank=telegram::bank_session(&db,fresh["token"].as_str().unwrap(),&fresh_init,bot,None,None,None).await.unwrap();
    assert_eq!(core::reads::accounts(&db,&hash(&fresh_bank)).await.unwrap()["username"],"dual_login_user");
    auth::change_password(&db,&now,None,"test-initial-password".into(),"test-next-password-after-first".into(),None).await.unwrap();
    assert!(matches!(telegram::exchange(&db,&proof(bot,tid,"after-normal-password-change",0),bot).await,Err(Error::MiniNotEnabled)));
    db.close().await;
}

fn totp_at_current_step(secret:&str)->String {
    let (mut carry,mut bits)=(0u32,0u32);
    let mut bytes=Vec::new();
    for ch in secret.bytes(){
        let part=b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".iter().position(|&b|b==ch).unwrap() as u32;
        carry=(carry<<5)|part;bits+=5;
        if bits>=8{bits-=8;bytes.push(((carry>>bits)&255)as u8);}
    }
    let step=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()/30;
    let mut mac=Hmac::<sha1::Sha1>::new_from_slice(&bytes).unwrap();
    mac.update(&step.to_be_bytes());
    let bytes=mac.finalize().into_bytes();
    let offset=usize::from(bytes[19]&15);
    format!("{:06}",(u32::from_be_bytes(bytes[offset..offset+4].try_into().unwrap())&0x7fff_ffff)%1_000_000)
}

#[tokio::test]
async fn first_password_setup_requires_and_preserves_existing_mfa() {
    let _fixture=PASSWORD_FIXTURE.lock().await;
    let dir=Temp::new();
    let db=core::open(&dir.0.join("db.sqlite3")).await.unwrap();
    let bot="local-test-fixture-not-a-real-bot-token";
    let tid=45762831;
    let key=[11;32];
    let first=proof(bot,tid,"start-first-password-with-mfa",0);
    let mini=telegram::register_telegram(&db,&first,bot,"dual_login_mfa").await.unwrap();
    let token=mini["token"].as_str().unwrap();
    let email="dual-mfa@example.test";
    let (_,attach)=telegram::attach_email(&db,token,email).await.unwrap();
    assert!(telegram::finish_email_delivery(&db,token,email,&attach,true).await.unwrap());
    telegram::confirm_email(&db,token,email,&attach).await.unwrap();
    let start=telegram::bank_session(&db,token,&first,bot,Some(&key),None,None).await.unwrap();
    let start=hash(&start);
    let (_,email_mfa)=core::reauth::issue(&db,&start,"mfa_begin").await.unwrap();
    let enrollment=auth::begin(&db,&start,Some(&key),email_mfa).await.unwrap();
    let codes=auth::activate(&db,&start,Some(&key),&totp_at_current_step(enrollment["secret"].as_str().unwrap())).await.unwrap();
    let init=proof(bot,tid,"after-enable-mfa",0);
    let mini=telegram::exchange(&db,&init,bot).await.unwrap();
    let token=mini["token"].as_str().unwrap();
    let logged=telegram::bank_session(&db,token,&init,bot,Some(&key),Some(&codes[0]),None).await.unwrap();
    let session=hash(&logged);
    let (_,expires)=core::reauth::issue(&db,&session,"password_set").await.unwrap();
    sqlx::query("UPDATE security_email_challenges SET expires_at=unixepoch()-1,created_at=unixepoch()-61 WHERE token_hash=? AND purpose='password_set'")
        .bind(&session).execute(&db).await.unwrap();
    let pass="test-dual-mfa-password";
    assert!(matches!(auth::verify_initial_password(&db,&session,expires).await,Err(Error::PasswordIncorrect)));
    let (_,otp)=core::reauth::issue(&db,&session,"password_set").await.unwrap();
    let expired_grant=auth::verify_initial_password(&db,&session,otp).await.unwrap();
    sqlx::query("UPDATE initial_password_proofs SET expires_at=unixepoch()-1 WHERE token_hash=?")
        .bind(&session).execute(&db).await.unwrap();
    assert!(matches!(auth::set_initial_password(&db,&session,Some(&key),expired_grant["proof"].as_str().unwrap(),pass.into(),Some(&codes[1])).await,Err(Error::PasswordIncorrect)));
    let (_,otp)=core::reauth::issue(&db,&session,"password_set").await.unwrap();
    let grant=auth::verify_initial_password(&db,&session,otp).await.unwrap();
    let grant=grant["proof"].as_str().unwrap();
    assert!(matches!(auth::set_initial_password(&db,&session,Some(&key),grant,pass.into(),None).await,Err(Error::MfaRequired)));
    assert!(matches!(auth::set_initial_password(&db,&session,Some(&key),grant,pass.into(),Some(&codes[0])).await,Err(Error::MfaInvalid)));
    assert_eq!(core::reads::accounts(&db,&session).await.unwrap()["telegram_only"],true);
    auth::set_initial_password(&db,&session,Some(&key),grant,pass.into(),Some(&codes[1])).await.unwrap();
    assert!(matches!(core::email_auth::login(&db,Some(&key),email,pass.into(),None).await,Err(Error::MfaRequired)));
    let web=core::email_auth::login(&db,Some(&key),email,pass.into(),Some(&codes[2])).await.unwrap();
    assert_eq!(auth::status(&db,&hash(&web)).await.unwrap()["enabled"],true);
    let fresh=proof(bot,tid,"after-password-with-mfa",0);
    let mini=telegram::exchange(&db,&fresh,bot).await.unwrap();
    let token=mini["token"].as_str().unwrap();
    assert!(matches!(telegram::bank_session(&db,token,&fresh,bot,Some(&key),None,None).await,Err(Error::MfaRequired)));
    assert!(telegram::bank_session(&db,token,&fresh,bot,Some(&key),Some(&codes[3]),None).await.is_ok());
    db.close().await;
}
