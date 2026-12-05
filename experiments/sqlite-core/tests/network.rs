use velora_sqlite_core::{self as core,network,business,devices,atm,reads,Error};
use uuid::Uuid;
use serde_json::Value;
fn id(v:&Value)->Uuid{Uuid::parse_str(v["id"].as_str().unwrap()).unwrap()}
async fn posting_receipt(pool:&sqlx::SqlitePool,token:&[u8],account:Uuid,correlation:Uuid,event:&str)->(Uuid,Value) {
 let key:String=sqlx::query_scalar("SELECT journal_id FROM owned_postings WHERE account_id=? AND correlation=? AND event_type=?")
   .bind(account.to_string()).bind(correlation.to_string()).bind(event).fetch_one(pool).await.unwrap();
 let id=Uuid::parse_str(&key).unwrap();
 let receipt=reads::receipt(pool,token,id,account).await.unwrap();
 (id,receipt)
}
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
 let (receipt_id,receipt)=posting_receipt(&p,&[2;32],b,payment,"payment_hold").await;
 let number:String=sqlx::query_scalar("SELECT number FROM virtual_card_numbers WHERE card_id=?").bind(card.to_string()).fetch_one(&p).await.unwrap();
 assert_eq!(receipt["details"],serde_json::json!({"kind":"velora_pay","merchant_name":"Company","comment":"Purchase","card_last_four":&number[number.len()-4..]}));
 assert_eq!(receipt["event_type"],"payment_hold");
 assert_eq!(receipt["amount_minor"],"-12300");
 assert!(matches!(reads::receipt(&p,&[1;32],receipt_id,b).await,Err(Error::NotFound)));
 assert!(matches!(reads::receipt(&p,&[3;32],receipt_id,b).await,Err(Error::NotFound)));
 assert!(matches!(reads::receipt(&p,&[2;32],receipt_id,a).await,Err(Error::NotFound)));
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
 let operator:String=sqlx::query_scalar("SELECT owner_id FROM accounts WHERE id=?")
    .bind(a.to_string()).fetch_one(&p).await.unwrap();
 let mut tx=p.begin().await.unwrap();
 assert_eq!(core::fast_pay_control::configure_in_tx(&mut tx,&operator,"velora",false,0,"Disable synthetic route").await.unwrap()["eligible"],false);
 tx.commit().await.unwrap();
 assert!(matches!(network::authorize_fast_pay(&p,&[2;32],fast,card,100).await,Err(Error::CardUnavailable)));
 assert_eq!(network::detail(&p,&[2;32],fast).await.unwrap()["status"],"pending");
 assert_eq!(reads::accounts(&p,&[2;32]).await.unwrap()["accounts"][0]["reserved_minor"],"0");
 let card_lane=id(&network::create(&p,&[1;32],Uuid::new_v4(),t2,100,"Card unaffected",Default::default()).await.unwrap());
 assert_eq!(network::step(&p,&[2;32],card_lane,"authorize",Some(card),Some(100)).await.unwrap()["status"],"authorized");
 network::step(&p,&[2;32],card_lane,"cancel",None,None).await.unwrap();
 let mut tx=p.begin().await.unwrap();
 assert!(matches!(core::fast_pay_control::configure_in_tx(&mut tx,&operator,"velora",true,0,"Outdated version").await,Err(Error::IdempotencyConflict)));
 assert_eq!(core::fast_pay_control::configure_in_tx(&mut tx,&operator,"velora",true,1,"Enable synthetic route").await.unwrap()["eligible"],true);
 tx.commit().await.unwrap();
 network::authorize_fast_pay(&p,&[2;32],fast,card,100).await.unwrap();
 assert_eq!(network::authorize_fast_pay(&p,&[2;32],fast,card,100).await.unwrap()["replayed"],true);
 assert_eq!(network::detail(&p,&[2;32],fast).await.unwrap()["payment_method"],"fast_pay");
 let (fast_posting,fast_receipt)=posting_receipt(&p,&[2;32],b,fast,"payment_hold").await;
 assert_eq!(fast_receipt["details"],serde_json::json!({"kind":"fast_pay","merchant_name":"Company","comment":"QR"}));
 assert!(reads::history(&p,&[2;32]).await.unwrap()["items"].as_array().unwrap().iter().any(|entry|
    entry["id"]==fast_posting.to_string() && entry["receipt_kind"]=="fast_pay" && entry.get("details").is_none()));
 let d=network::detail(&p,&[2;32],fast).await.unwrap();
 let deadlines:(i64,i64)=sqlx::query_as("SELECT changed_at+3600,expires_at FROM payment_intents WHERE id=?").bind(fast.to_string()).fetch_one(&p).await.unwrap();
 assert_eq!(d["hold_expires_at"],deadlines.0);
 assert!(deadlines.0>deadlines.1);
 assert_eq!(network::expire(&p).await.unwrap(),0);
 network::step(&p,&[1;32],fast,"cancel",None,None).await.unwrap();
 let (_,released)=posting_receipt(&p,&[2;32],b,fast,"payment_release").await;
 assert_eq!(released["details"]["kind"],"fast_pay");
 assert_eq!(released["event_type"],"payment_release");
 assert_eq!(released["amount_minor"],"100");
 let sensitive=id(&network::create(&p,&[1;32],Uuid::new_v4(),t2,1,"buyer@example.test",Default::default()).await.unwrap());
 network::step(&p,&[2;32],sensitive,"authorize",Some(card),Some(1)).await.unwrap();
 assert!(posting_receipt(&p,&[2;32],b,sensitive,"payment_hold").await.1["details"].get("comment").is_none());
 network::step(&p,&[1;32],sensitive,"cancel",None,None).await.unwrap();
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

#[tokio::test]
async fn cross_issuer_authorization_crosses_reserves_and_honors_snapshot() {
 use serde_json::json;
 let path=std::env::temp_dir().join(format!("velora-network-issuer-{}",Uuid::new_v4()));
 std::fs::create_dir(&path).unwrap();
 let p=core::open(&path.join("test.sqlite3")).await.unwrap();
 let owner=[1_u8;32];let buyer=[2_u8;32];let donor=[3_u8;32];
 let a=core::register(&p,"merchant","$argon2id$fixture",&owner).await.unwrap();
 let b=core::register(&p,"buyer","$argon2id$fixture",&buyer).await.unwrap();
 let c=core::register(&p,"donor","$argon2id$fixture",&donor).await.unwrap();
 let owner_account=Uuid::parse_str(&a.account_id).unwrap();
 core::transfer(&p,&buyer,Uuid::new_v4(),Uuid::parse_str(&b.account_id).unwrap(),owner_account,80000).await.unwrap();
 core::transfer(&p,&donor,Uuid::new_v4(),Uuid::parse_str(&c.account_id).unwrap(),owner_account,100000).await.unwrap();
 let company=id(&business::establish(&p,&owner,Uuid::new_v4(),"Issuer checkout",1).await.unwrap());
 let merchant=id(&network::register_merchant(&p,&owner,Uuid::new_v4(),company,1).await.unwrap());
 let terminal=id(&network::register_terminal(&p,&owner,Uuid::new_v4(),merchant,1,"Issuer checkout").await.unwrap());

 for statement in [
  "INSERT INTO institutions VALUES('test-bank','Test Issuer','commercial_bank','SIM:VLR')",
  "INSERT INTO institution_licenses VALUES('test-bank','deposit','active')",
  "INSERT INTO accounts VALUES('issuer-asset','test-bank','SIM:VLR',NULL,'reserve_asset')",
  "INSERT INTO accounts VALUES('issuer-liability','cb-vlr','SIM:VLR',NULL,'reserve_liability')",
  "INSERT INTO bank_reserve_accounts VALUES('test-bank','issuer-asset','issuer-liability',NULL)",
 ] {sqlx::query(statement).execute(&p).await.unwrap();}
 let bank_acct=id(&core::settlement::open_account(&p,&buyer,"test-bank").await.unwrap());
 core::settlement::settle(&p,&buyer,Uuid::new_v4(),Uuid::parse_str(&b.account_id).unwrap(),bank_acct,15000).await.unwrap();
 let card=id(&business::issue_card_in_bank(&p,&buyer,Uuid::new_v4(),"azure","velora","SIM:VLR","test-bank",false).await.unwrap());
 let credentials=business::card_detail(&p,&buyer,card).await.unwrap();
 let number=credentials["card"]["number"].as_str().unwrap();
 let ch=core::card_cvv::challenge(&p,&buyer,card).await.unwrap();
 let cvv=core::card_cvv::reveal(&p,&buyer,card,ch.id).await.unwrap();
 let custom=network::HoldOptions{card_authorization:true,..Default::default()};
 let pid=id(&network::create(&p,&owner,Uuid::new_v4(),terminal,4000,"Authorization",custom).await.unwrap());
 sqlx::query("INSERT INTO issuer_authorization_settings(bank_id,enabled,hold_seconds,version) VALUES('test-bank',0,120,1)").execute(&p).await.unwrap();
 assert!(matches!(network::authorize_number(&p,&buyer,pid,number,&cvv,4000).await,Err(Error::PreauthorizationDisabled)));
 assert!(matches!(network::authorize_number(&p,&buyer,pid,number,"0000",4000).await,Err(Error::CardUnavailable)));
 async fn reserve(p:&sqlx::SqlitePool,id:&str)->(i64,i64){
  sqlx::query_as("SELECT reserve_minor,cb_liability_minor FROM bank_reserve_report WHERE id=?").bind(id).fetch_one(p).await.unwrap()
 }
 let v=reserve(&p,"velora").await.0;
 assert_eq!(reserve(&p,"test-bank").await,(15000,15000));
 sqlx::query("UPDATE issuer_authorization_settings SET enabled=1,version=2 WHERE bank_id='test-bank'").execute(&p).await.unwrap();
 network::authorize_number(&p,&buyer,pid,number,&cvv,4000).await.unwrap();
 let (deadline,snapshot):(i64,i64)=sqlx::query_as("SELECT p.hold_expires_at-e.created_at,e.issuer_hold_seconds FROM payment_intents p JOIN payment_actions e ON e.id=p.hold_account WHERE p.id=?").bind(pid.to_string()).fetch_one(&p).await.unwrap();
 assert_eq!((deadline,snapshot),(120,120));
 assert_eq!(reserve(&p,"test-bank").await,(11000,11000));
 assert_eq!(reserve(&p,"velora").await,(v+4000,v+4000));
 let totals=reads::accounts(&p,&buyer).await.unwrap();
 let bank=totals["accounts"].as_array().unwrap().iter().find(|x|x["bank"]=="test-bank").unwrap();
 assert_eq!(bank["balance_minor"],"11000");
 assert_eq!(bank["reserved_minor"],"4000");
 sqlx::query("UPDATE issuer_authorization_settings SET enabled=0,hold_seconds=60,version=3 WHERE bank_id='test-bank'").execute(&p).await.unwrap();
 assert_eq!(network::authorize_number(&p,&buyer,pid,number,&cvv,4000).await.unwrap()["replayed"],true);

 // A disposable synthetic transfer would leave linked reserves reconciled, but
 // would spend backing for this outstanding hold. The extra floor rejects it.
 sqlx::query("INSERT INTO accounts VALUES('test-acquirer-equity','velora','SIM:VLR',NULL,'equity')").execute(&p).await.unwrap();
 let drain=v+1;
 let pairs=json!([
    {"id":Uuid::new_v4().to_string(),"book":"velora","currency":"SIM:VLR","debit":"test-acquirer-equity","credit":"00000000-0000-4000-8000-000000000003","amount":drain},
    {"id":Uuid::new_v4().to_string(),"book":"cb-vlr","currency":"SIM:VLR","debit":"00000000-0000-4000-8000-000000000002","credit":"issuer-liability","amount":drain},
    {"id":Uuid::new_v4().to_string(),"book":"test-bank","currency":"SIM:VLR","debit":"issuer-asset","credit":bank_acct.to_string(),"amount":drain}
 ]);
 let blocked=sqlx::query("INSERT INTO settlement_batches(id,event_type,actor,pairs) SELECT ?,'rtgs',user_id,? FROM sessions WHERE token_hash=?")
  .bind(Uuid::new_v4().to_string()).bind(pairs.to_string()).bind(&buyer[..]).execute(&p).await.unwrap_err();
 assert!(blocked.to_string().contains("reserve reconciliation failed"));

 network::step(&p,&owner,pid,"capture",None,Some(1700)).await.unwrap();
 assert_eq!(reserve(&p,"test-bank").await,(13300,13300));
 assert_eq!(reserve(&p,"velora").await,(v+1700,v+1700));
 assert_eq!(network::detail(&p,&buyer,pid).await.unwrap()["captured_amount_minor"],"1700");
 network::step(&p,&owner,pid,"refund",None,None).await.unwrap();
 assert_eq!(reserve(&p,"test-bank").await,(15000,15000));
 assert_eq!(reserve(&p,"velora").await,(v,v));
 let fixed=id(&network::create(&p,&owner,Uuid::new_v4(),terminal,2000,"Ordinary",Default::default()).await.unwrap());
 network::step(&p,&buyer,fixed,"authorize",Some(card),Some(2000)).await.unwrap();
 assert_eq!(reserve(&p,"test-bank").await,(13000,13000));
 network::step(&p,&buyer,fixed,"cancel",None,None).await.unwrap();
 assert_eq!(reserve(&p,"test-bank").await,(15000,15000));
 assert_eq!(reserve(&p,"velora").await,(v,v));
 let mut tx=p.begin().await.unwrap();
 core::control_finance::reserve_policy_in_tx(&mut tx,&a.user_id,merchant,4000,60,"Cross issuer reserve").await.unwrap();
 assert_eq!(core::control_finance::configure_allocation_in_tx(&mut tx,&a.user_id,merchant,5000,1250,0,"Cross-bank allocation").await.unwrap()["version"],1);
 tx.commit().await.unwrap();
 let routed=id(&network::create(&p,&owner,Uuid::new_v4(),terminal,4000,"Cross-bank refund",Default::default()).await.unwrap());
 network::step(&p,&buyer,routed,"authorize",Some(card),Some(4000)).await.unwrap();
 let mut tx=p.begin().await.unwrap();
 assert!(matches!(core::control_finance::configure_allocation_in_tx(&mut tx,&a.user_id,merchant,1,1,0,"Stale policy").await,Err(Error::IdempotencyConflict)));
 core::control_finance::configure_allocation_in_tx(&mut tx,&a.user_id,merchant,0,0,1,"Disable for future authorizations").await.unwrap();
 tx.commit().await.unwrap();
 network::step(&p,&owner,routed,"capture",None,None).await.unwrap();
 assert_eq!(reserve(&p,"test-bank").await,(11000,11000));
 assert_eq!(reserve(&p,"velora").await,(v+4000,v+4000));
 let alloc=|id:Uuid| sqlx::query_as::<_,(String,String,String,String,i64,String)>(
    "SELECT issuer_reserved_minor,operations_reserved_minor,platform_net_minor,returned_fee_minor,policy_version,issuer_bank
       FROM control_commission_allocation_overview WHERE id=?").bind(id.to_string());
 assert_eq!(alloc(routed).fetch_one(&p).await.unwrap(),("40".into(),"10".into(),"30".into(),"0".into(),1,"test-bank".into()));
 let mut tx=p.begin().await.unwrap();
 core::control_finance::refund_in_tx(&mut tx,&a.user_id,routed,1250,Uuid::new_v4(),"Cross issuer refund").await.unwrap();
 let dispute=id(&core::control_finance::open_dispute_in_tx(&mut tx,&a.user_id,routed,750,"Payer dispute").await.unwrap());
 core::control_finance::decide_dispute_in_tx(&mut tx,&c.user_id,dispute,"upheld","Fulfillment not delivered").await.unwrap();
 tx.commit().await.unwrap();
 assert_eq!(reserve(&p,"test-bank").await,(13000,13000));
 assert_eq!(reserve(&p,"velora").await,(v+2000,v+2000));
 assert_eq!(alloc(routed).fetch_one(&p).await.unwrap(),("20".into(),"5".into(),"15".into(),"40".into(),1,"test-bank".into()));
 assert_eq!(network::detail(&p,&buyer,routed).await.unwrap()["returned_amount_minor"],"2000");
 assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM control_reconciliation").fetch_one(&p).await.unwrap(),0);
 assert_eq!(network::step(&p,&owner,routed,"refund",None,None).await.unwrap()["status"],"refunded");
 assert_eq!(reserve(&p,"test-bank").await,(15000,15000));
 assert_eq!(reserve(&p,"velora").await,(v,v));
 assert_eq!(alloc(routed).fetch_one(&p).await.unwrap(),("0".into(),"0".into(),"0".into(),"80".into(),1,"test-bank".into()));
 assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM control_commission_reconciliation").fetch_one(&p).await.unwrap(),0);
 p.close().await;
 std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn control_acquiring_auto_capture_refund_restart_and_scheduled_payout() {
    let path=std::env::temp_dir().join(format!("velora-control-acquiring-{}",Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let database=path.join("test.sqlite3");
    let p=core::open(&database).await.unwrap();
    let owner=[1_u8;32];let buyer=[2_u8;32];let donor=[3_u8;32];
    let a=core::register(&p,"merchant","$argon2id$fixture",&owner).await.unwrap();
    let b=core::register(&p,"buyer","$argon2id$fixture",&buyer).await.unwrap();
    let c=core::register(&p,"operator","$argon2id$fixture",&donor).await.unwrap();
    let owner_account=Uuid::parse_str(&a.account_id).unwrap();
    let buyer_account=Uuid::parse_str(&b.account_id).unwrap();
    core::transfer(&p,&buyer,Uuid::new_v4(),buyer_account,owner_account,80000).await.unwrap();
    core::transfer(&p,&donor,Uuid::new_v4(),Uuid::parse_str(&c.account_id).unwrap(),owner_account,100000).await.unwrap();
    let company=id(&business::establish(&p,&owner,Uuid::new_v4(),"Control test",1).await.unwrap());
    let merchant=id(&network::register_merchant(&p,&owner,Uuid::new_v4(),company,1).await.unwrap());
    let terminal=id(&network::register_terminal(&p,&owner,Uuid::new_v4(),merchant,1,"Control desk").await.unwrap());
    let card=id(&business::issue_card(&p,&buyer,Uuid::new_v4(),"azure","velora","SIM:VLR").await.unwrap());
    sqlx::query("INSERT INTO pay_webhook_targets(terminal_id,version) VALUES(?,'test-snapshot')")
       .bind(terminal.to_string()).execute(&p).await.unwrap(); // never starts a delivery worker
    let mut tx=p.begin().await.unwrap();
    core::control_finance::reserve_policy_in_tx(&mut tx,&c.user_id,merchant,5000,60,"Synthetic reserve").await.unwrap();
    core::control_finance::auto_capture_policy_in_tx(&mut tx,&c.user_id,merchant,true,"Merchant approved").await.unwrap();
    core::control_finance::payout_schedule_in_tx(&mut tx,&c.user_id,merchant,core::control_finance::PayoutSchedule {
        enabled:true,interval_seconds:3600,minimum_minor:50,maximum_minor:765,retained_minor:5000,version:0,
    },"Synthetic payout").await.unwrap();
    tx.commit().await.unwrap();
    let key=Uuid::new_v4();
    let payment=id(&network::create(&p,&owner,key,terminal,5000,"Retry purchases",Default::default()).await.unwrap());
    assert_eq!(id(&network::create(&p,&owner,key,terminal,5000,"Retry purchases",Default::default()).await.unwrap()),payment);
    assert!(matches!(network::step(&p,&buyer,payment,"authorize",Some(card),Some(4999)).await,Err(Error::Invalid)));
    assert_eq!(network::detail(&p,&buyer,payment).await.unwrap()["status"],"pending");
    assert_eq!(reads::accounts(&p,&buyer).await.unwrap()["accounts"][0]["balance_minor"],"20000");
    assert_eq!(network::step(&p,&buyer,payment,"authorize",Some(card),Some(5000)).await.unwrap()["status"],"captured");
    assert_eq!(network::step(&p,&buyer,payment,"authorize",Some(card),Some(5000)).await.unwrap()["replayed"],true);
    let balances=reads::accounts(&p,&buyer).await.unwrap();
    assert_eq!(balances["accounts"][0]["balance_minor"],"15000");
    assert_eq!(balances["accounts"][0]["reserved_minor"],"0");
    let payment_id=payment.to_string();
    let events:Vec<String>=sqlx::query_scalar("SELECT json_extract(payload,'$.type') FROM pay_webhook_events
            WHERE json_extract(payload,'$.data.id')=? ORDER BY enqueue_order")
            .bind(&payment_id).fetch_all(&p).await.unwrap();
    assert_eq!(events,["payment.created","payment.authorized","payment.captured"]);
    let key=Uuid::new_v4();
    let mut tx=p.begin().await.unwrap();
    let partial_value=core::control_finance::refund_in_tx(&mut tx,&c.user_id,payment,800,key,"Issuer adjustment").await.unwrap();
    assert_eq!(partial_value["amount_minor"],"800");assert_eq!(partial_value["replayed"],false);
    assert_eq!(core::control_finance::refund_in_tx(&mut tx,&c.user_id,payment,800,key,"Issuer adjustment").await.unwrap()["replayed"],true);
    assert!(matches!(core::control_finance::refund_in_tx(&mut tx,&c.user_id,payment,801,key,"Issuer adjustment").await,Err(Error::IdempotencyConflict)));
    tx.commit().await.unwrap();
    p.close().await;
    let p=core::open_existing(&database).await.unwrap();
    let h=reads::history(&p,&buyer).await.unwrap();
    let entries:Vec<_>=h["items"].as_array().unwrap().iter().filter(|x|x["type"]=="payment_partial_return").collect();
    assert_eq!(entries.len(),1);
    assert_eq!(entries[0]["amount_minor"],"800");
    let receipt=reads::receipt(&p,&buyer,id(entries[0]),buyer_account).await.unwrap();
    assert_eq!(receipt["details"]["merchant_name"],"Control test");
    assert_eq!(network::step(&p,&owner,payment,"refund",None,None).await.unwrap()["status"],"refunded");
    assert_eq!(network::step(&p,&owner,payment,"refund",None,None).await.unwrap()["replayed"],true);
    assert_eq!(reads::accounts(&p,&buyer).await.unwrap()["accounts"][0]["balance_minor"],"20000");
    let events:Vec<(String,String)>=sqlx::query_as(
        "SELECT json_extract(payload,'$.type'),json_extract(payload,'$.data.returned_amount_minor')
         FROM pay_webhook_events WHERE json_extract(payload,'$.data.returned_amount_minor') IS NOT NULL ORDER BY enqueue_order"
    ).fetch_all(&p).await.unwrap();
    assert_eq!(events,[(String::from("payment.partially_refunded"),String::from("800")),(String::from("payment.refunded"),String::from("5000"))]);
    sqlx::query("UPDATE control_payout_schedules SET next_run_at=unixepoch()-1 WHERE merchant_id=?").bind(merchant.to_string()).execute(&p).await.unwrap();
    sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()+3600").execute(&p).await.unwrap();
    sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()-1 WHERE name='payments'").execute(&p).await.unwrap();
    let start=reads::accounts(&p,&owner).await.unwrap()["accounts"][0]["balance_minor"].as_str().unwrap().parse::<i64>().unwrap();
    assert_eq!(core::maintenance::run_due(&p).await.unwrap().unwrap()["affected"],1);
    assert_eq!(reads::accounts(&p,&owner).await.unwrap()["accounts"][0]["balance_minor"],(start+765).to_string());
    assert!(core::maintenance::run_due(&p).await.unwrap().is_none());
    let mut tx=p.begin().await.unwrap();
    let rows=[core::control_finance::PayoutRow{merchant,amount_minor:40},
        core::control_finance::PayoutRow{merchant:Uuid::new_v4(),amount_minor:30}];
    assert!(matches!(core::control_finance::bulk_payout_in_tx(&mut tx,&c.user_id,&rows,Uuid::new_v4(),"Atomic batch").await,Err(Error::NotFound)));
    tx.commit().await.unwrap(); // rejected row must not leave the first payout behind
    assert_eq!(reads::accounts(&p,&owner).await.unwrap()["accounts"][0]["balance_minor"],(start+765).to_string());
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM control_reconciliation").fetch_one(&p).await.unwrap(),0);
    p.close().await;
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn payout_failure_does_not_rollback_pending_intent_expiry() {
    let path=std::env::temp_dir().join(format!("velora-payout-failure-{}",Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let p=core::open(&path.join("test.sqlite3")).await.unwrap();
    let owner=[1_u8;32];let donor=[2_u8;32];let extra=[3_u8;32];
    let a=core::register(&p,"merchant","$argon2id$fixture",&owner).await.unwrap();
    let b=core::register(&p,"donor","$argon2id$fixture",&donor).await.unwrap();
    let c=core::register(&p,"extra","$argon2id$fixture",&extra).await.unwrap();
    let owner_account=Uuid::parse_str(&a.account_id).unwrap();
    core::transfer(&p,&donor,Uuid::new_v4(),Uuid::parse_str(&b.account_id).unwrap(),owner_account,100000).await.unwrap();
    core::transfer(&p,&extra,Uuid::new_v4(),Uuid::parse_str(&c.account_id).unwrap(),owner_account,100000).await.unwrap();
    let company=id(&business::establish(&p,&owner,Uuid::new_v4(),"Isolation",1).await.unwrap());
    let merchant=id(&network::register_merchant(&p,&owner,Uuid::new_v4(),company,1).await.unwrap());
    let terminal=id(&network::register_terminal(&p,&owner,Uuid::new_v4(),merchant,1,"Desk").await.unwrap());
    let expired=Uuid::new_v4();
    sqlx::query("INSERT INTO payment_intents(id,terminal_id,idem,amount,description,created_at,expires_at,changed_at)
                 VALUES(?,?,?,300,'Expired test sale',unixepoch()-901,unixepoch()-1,unixepoch()-901)")
        .bind(expired.to_string()).bind(terminal.to_string()).bind(Uuid::new_v4().to_string()).execute(&p).await.unwrap();
    let mut tx=p.begin().await.unwrap();
    core::control_finance::payout_schedule_in_tx(&mut tx,&a.user_id,merchant,core::control_finance::PayoutSchedule {
        enabled:true,interval_seconds:3600,minimum_minor:50,maximum_minor:765,retained_minor:5000,version:0,
    },"Synthetic payout").await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE control_payout_schedules SET next_run_at=unixepoch()-1").execute(&p).await.unwrap();
    sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()+3600").execute(&p).await.unwrap();
    sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()-1 WHERE name='payments'").execute(&p).await.unwrap();
    sqlx::query("CREATE TRIGGER test_payout_failure BEFORE INSERT ON control_payouts
                 BEGIN SELECT RAISE(ABORT,'synthetic payout failure'); END").execute(&p).await.unwrap();
    let result=core::maintenance::run_due(&p).await.unwrap().unwrap();
    assert_eq!(result["outcome"],"ok");
    assert_eq!(result["affected"],1);
    assert_eq!(network::detail(&p,&owner,expired).await.unwrap()["status"],"expired");
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM control_payouts").fetch_one(&p).await.unwrap(),0);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM maintenance_runs WHERE error_class='merchant_payout_database_error'").fetch_one(&p).await.unwrap(),1);
    assert!(sqlx::query_scalar::<_,bool>("SELECT next_run_at>=unixepoch()+299 FROM control_payout_schedules").fetch_one(&p).await.unwrap());
    p.close().await;
    std::fs::remove_dir_all(path).unwrap();
}
