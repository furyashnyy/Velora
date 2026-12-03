use velora_sqlite_core::{self as core,network,business,devices,atm,reads,Error};
use uuid::Uuid;
use serde_json::Value;
fn id(v:&Value)->Uuid{Uuid::parse_str(v["id"].as_str().unwrap()).unwrap()}
#[tokio::test]
async fn payment_pos_and_cash_lifecycle(){
 let path=std::env::temp_dir().join(format!("velora-network-{}",Uuid::new_v4()));std::fs::create_dir(&path).unwrap();let p=core::open(&path.join("test.sqlite3")).await.unwrap();
 let a=core::register(&p,"alice","$argon2id$fixture",&[1;32]).await.unwrap();let b=core::register(&p,"bob","$argon2id$fixture",&[2;32]).await.unwrap();let c=core::register(&p,"charlie","$argon2id$fixture",&[3;32]).await.unwrap();
 let a=Uuid::parse_str(&a.account_id).unwrap();let b=Uuid::parse_str(&b.account_id).unwrap();let c=Uuid::parse_str(&c.account_id).unwrap();
 core::transfer(&p,&[2;32],Uuid::new_v4(),b,a,100000).await.unwrap();core::transfer(&p,&[3;32],Uuid::new_v4(),c,a,100000).await.unwrap();
 let company=id(&business::establish(&p,&[1;32],Uuid::new_v4(),"Company",1).await.unwrap());business::company_move(&p,&[1;32],Uuid::new_v4(),company,"payment",b,50000).await.unwrap();
 let key=Uuid::new_v4();let m=id(&network::register_merchant(&p,&[1;32],key,company,1).await.unwrap());assert_eq!(network::register_merchant(&p,&[1;32],key,company,1).await.unwrap()["replayed"],true);
 let t=id(&network::register_terminal(&p,&[1;32],Uuid::new_v4(),m,1,"Till").await.unwrap());let t2=id(&network::register_terminal(&p,&[1;32],Uuid::new_v4(),m,1,"Other").await.unwrap());
 let credential=devices::manage(&p,&[1;32],t,None,true).await.unwrap();let secret=credential["device_key"].as_str().unwrap();let cid=id(&credential);let idem=Uuid::new_v4();
 let payment=id(&devices::command(&p,secret,"create",Some(idem),None,Some(12300),Some("Purchase"),Default::default()).await.unwrap());assert_eq!(devices::command(&p,secret,"create",Some(idem),None,Some(12300),Some("Purchase"),Default::default()).await.unwrap()["replayed"],true);
 assert!(matches!(devices::command(&p,secret,"create",Some(idem),None,Some(12301),Some("Purchase"),Default::default()).await,Err(Error::IdempotencyConflict)));
 let other=id(&network::create(&p,&[1;32],Uuid::new_v4(),t2,100,"Other",Default::default()).await.unwrap());assert!(matches!(devices::command(&p,secret,"detail",None,Some(other),None,None,Default::default()).await,Err(Error::NotFound)));
 let card=id(&business::issue_card(&p,&[2;32],Uuid::new_v4(),"azure","velora","SIM:VLR").await.unwrap());assert!(matches!(network::step(&p,&[2;32],payment,"authorize",Some(card),Some(1)).await,Err(Error::Invalid)));
 network::step(&p,&[2;32],payment,"authorize",Some(card),Some(12300)).await.unwrap();assert_eq!(reads::accounts(&p,&[2;32]).await.unwrap()["accounts"][0]["reserved_minor"],"12300");
 let legacy=network::detail(&p,&[2;32],payment).await.unwrap();
 assert!(legacy["authorization_hold_seconds"].is_null());
 assert_eq!(legacy["verification_only"],false);
 let legacy_times:(i64,i64)=sqlx::query_as("SELECT created_at+900,expires_at FROM payment_intents WHERE id=?").bind(payment.to_string()).fetch_one(&p).await.unwrap();
 assert_eq!(legacy["hold_expires_at"],legacy_times.0);
 assert_eq!(legacy_times.0,legacy_times.1);
 assert!(matches!(network::detail(&p,&[3;32],payment).await,Err(Error::NotFound)));devices::command(&p,secret,"capture",None,Some(payment),None,None,Default::default()).await.unwrap();assert_eq!(devices::command(&p,secret,"capture",None,Some(payment),None,None,Default::default()).await.unwrap()["replayed"],true);
 network::step(&p,&[1;32],payment,"refund",None,None).await.unwrap();assert_eq!(reads::accounts(&p,&[2;32]).await.unwrap()["accounts"][0]["balance_minor"],"50000");devices::manage(&p,&[1;32],t,Some(cid),false).await.unwrap();assert!(matches!(devices::command(&p,secret,"info",None,None,None,None,Default::default()).await,Err(Error::Unauthorized)));
 // The Fast Pay tariff cannot be selected with an ordinary browser session.
 let fast=id(&network::create(&p,&[1;32],Uuid::new_v4(),t2,100,"QR",network::HoldOptions{seconds:Some(3600),verification_only:false,..Default::default()}).await.unwrap());
 assert!(matches!(network::authorize_fast_pay(&p,&[2;32],fast,card,100).await,Err(Error::ScopeDenied)));
 let uid:String=sqlx::query_scalar("SELECT user_id FROM sessions WHERE token_hash=?").bind(&[2_u8;32][..]).fetch_one(&p).await.unwrap();
 sqlx::query("UPDATE users SET email='fixture@example.test', email_verified=1 WHERE id=?").bind(&uid).execute(&p).await.unwrap();
 sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,123456)").bind(&uid).execute(&p).await.unwrap();
 sqlx::query("INSERT INTO mini_consents(user_id) VALUES(?)").bind(&uid).execute(&p).await.unwrap();
 sqlx::query("INSERT INTO mini_sessions(token_hash,user_id,expires_at) SELECT ?,user_id,expires_at FROM sessions WHERE token_hash=?")
    .bind(&[4_u8;32][..]).bind(&[2_u8;32][..]).execute(&p).await.unwrap();
 sqlx::query("INSERT INTO mini_bank_sessions(token_hash,mini_token_hash) VALUES(?,?)").bind(&[2_u8;32][..]).bind(&[4_u8;32][..]).execute(&p).await.unwrap();
 network::authorize_fast_pay(&p,&[2;32],fast,card,100).await.unwrap();
 assert_eq!(network::authorize_fast_pay(&p,&[2;32],fast,card,100).await.unwrap()["replayed"],true);
 assert_eq!(network::detail(&p,&[2;32],fast).await.unwrap()["payment_method"],"fast_pay");
 let d=network::detail(&p,&[2;32],fast).await.unwrap();
 let deadlines:(i64,i64)=sqlx::query_as("SELECT changed_at+3600,expires_at FROM payment_intents WHERE id=?").bind(fast.to_string()).fetch_one(&p).await.unwrap();
 assert_eq!(d["hold_expires_at"],deadlines.0);
 assert!(deadlines.0>deadlines.1);
 assert_eq!(network::expire(&p).await.unwrap(),0);
 network::step(&p,&[1;32],fast,"cancel",None,None).await.unwrap();
 let verify=network::HoldOptions{seconds:Some(60),verification_only:true,..Default::default()};
 let create_key=Uuid::new_v4();
 let verification=id(&network::create(&p,&[1;32],create_key,t2,125,"Verification",verify).await.unwrap());
 assert!(matches!(network::create(&p,&[1;32],create_key,t2,125,"Verification",network::HoldOptions{seconds:Some(61),..verify}).await,Err(Error::IdempotencyConflict)));
 assert!(matches!(network::create(&p,&[1;32],create_key,t2,125,"Verification",network::HoldOptions{verification_only:false,..verify}).await,Err(Error::IdempotencyConflict)));
 network::step(&p,&[2;32],verification,"authorize",Some(card),Some(125)).await.unwrap();
 assert!(matches!(network::step(&p,&[1;32],verification,"capture",None,None).await,Err(Error::Final)));
 let verification_id=verification.to_string();
 let captured=sqlx::query("INSERT INTO payment_actions(id,payment_id,action,actor) SELECT ?,id,'captured',merchant_owner FROM payment_context WHERE id=?")
   .bind(Uuid::new_v4().to_string()).bind(&verification_id).execute(&p).await;
 assert!(captured.unwrap_err().to_string().contains("capture unavailable"));
 assert_eq!(reads::accounts(&p,&[2;32]).await.unwrap()["accounts"][0]["reserved_minor"],"125");
 async fn elapse(pool:&sqlx::SqlitePool,id:Uuid) {
   // Local fixture advances only the recorded deadline, never production logic.
   let mut tx=pool.begin().await.unwrap();
   let names=["payment_update_guard","payment_state_monotonic"];
   let mut ddl=Vec::new();
   for name in names {
     ddl.push(sqlx::query_scalar::<_,String>("SELECT sql FROM sqlite_schema WHERE name=?").bind(name).fetch_one(&mut *tx).await.unwrap());
     sqlx::query(&format!("DROP TRIGGER {name}")).execute(&mut *tx).await.unwrap();
   }
   sqlx::query("UPDATE payment_intents SET hold_expires_at=unixepoch()-1 WHERE id=?").bind(id.to_string()).execute(&mut *tx).await.unwrap();
   for sql in ddl {sqlx::query(&sql).execute(&mut *tx).await.unwrap();}
   tx.commit().await.unwrap();
 }
 let late=id(&network::create(&p,&[1;32],Uuid::new_v4(),t2,200,"Late capture",network::HoldOptions{seconds:Some(60),verification_only:false,..Default::default()}).await.unwrap());
 network::step(&p,&[2;32],late,"authorize",Some(card),Some(200)).await.unwrap();
 elapse(&p,verification).await;
 elapse(&p,late).await;
 assert!(matches!(network::step(&p,&[1;32],late,"capture",None,None).await,Err(Error::Final)));
 let captured=sqlx::query("INSERT INTO payment_actions(id,payment_id,action,actor) SELECT ?,id,'captured',merchant_owner FROM payment_context WHERE id=?")
   .bind(Uuid::new_v4().to_string()).bind(late.to_string()).execute(&p).await;
 assert!(captured.unwrap_err().to_string().contains("capture unavailable"));
 assert_eq!(network::expire(&p).await.unwrap(),2);
 assert_eq!(network::expire(&p).await.unwrap(),0);
 assert_eq!(network::detail(&p,&[2;32],verification).await.unwrap()["status"],"expired");
 assert_eq!(reads::accounts(&p,&[2;32]).await.unwrap()["accounts"][0]["reserved_minor"],"0");
 assert_eq!(reads::accounts(&p,&[2;32]).await.unwrap()["accounts"][0]["balance_minor"],"50000");
 let configurable=network::HoldOptions{card_authorization:true,..Default::default()};
 let partial=id(&network::create(&p,&[1;32],Uuid::new_v4(),t2,1000,"Card preauthorization",configurable).await.unwrap());
 network::authorize_fast_pay(&p,&[2;32],partial,card,1000).await.unwrap();
 let status=network::detail(&p,&[2;32],partial).await.unwrap();
 assert_eq!(status["card_authorization"],true);
 assert!(status["captured_amount_minor"].is_null());
 assert!(matches!(network::step(&p,&[1;32],partial,"capture",None,Some(1001)).await,Err(Error::Invalid)));
 let captured=network::step(&p,&[1;32],partial,"capture",None,Some(425)).await.unwrap();
 assert_eq!(captured["captured_amount_minor"],"425");
 assert_eq!(network::step(&p,&[1;32],partial,"capture",None,Some(425)).await.unwrap()["replayed"],true);
 assert!(matches!(network::step(&p,&[1;32],partial,"capture",None,Some(426)).await,Err(Error::IdempotencyConflict)));
 let totals=reads::accounts(&p,&[2;32]).await.unwrap();
 assert_eq!(totals["accounts"][0]["reserved_minor"],"0");
 assert_eq!(totals["accounts"][0]["balance_minor"],"49575");
 assert_eq!(network::step(&p,&[1;32],partial,"refund",None,None).await.unwrap()["captured_amount_minor"],"425");
 assert_eq!(reads::accounts(&p,&[2;32]).await.unwrap()["accounts"][0]["balance_minor"],"50000");
 let k=Uuid::new_v4();atm::movement(&p,&[2;32],k,"velora-demo","withdraw",10000).await.unwrap();assert_eq!(atm::movement(&p,&[2;32],k,"velora-demo","withdraw",10000).await.unwrap()["replayed"],true);atm::movement(&p,&[2;32],Uuid::new_v4(),"velora-demo","deposit",1000).await.unwrap();assert_eq!(atm::snapshot(&p,&[2;32]).await.unwrap()["wallet_minor"],"9000");
 p.close().await;std::fs::remove_dir_all(path).unwrap();
}
