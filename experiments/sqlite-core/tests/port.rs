use velora_sqlite_core::{self as core, personal, reads, security, Error};
use uuid::Uuid;
#[tokio::test]
async fn planning_and_sessions(){
    let path=std::env::temp_dir().join(format!("velora-port-{}",Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();let pool=core::open(&path.join("test.sqlite3")).await.unwrap();
    let a=core::register(&pool,"alice","$argon2id$fixture",&[1;32]).await.unwrap();
    let b=core::register(&pool,"bob","$argon2id$fixture",&[2;32]).await.unwrap();
    let (src,dst)=(Uuid::parse_str(&a.account_id).unwrap(),Uuid::parse_str(&b.account_id).unwrap());
    core::transfer(&pool,&[1;32],Uuid::new_v4(),src,dst,12345).await.unwrap();
    let budget=personal::budget_set(&pool,&[1;32],None,"Food","SIM:VLR","transfer",15000).await.unwrap();
    assert_eq!(personal::snapshot(&pool,&[1;32]).await.unwrap()["budgets"][0]["used_minor"],"12345");
    assert!(matches!(personal::budget_set(&pool,&[2;32],Some(Uuid::parse_str(&budget).unwrap()),"other","SIM:VLR","transfer",1).await,Err(Error::NotFound)));
    personal::contact_set(&pool,&[1;32],dst,"Bob").await.unwrap();
    assert_eq!(reads::recipient(&pool,&[1;32],dst).await.unwrap()["label"],"Bob");
    assert!(matches!(reads::recipient(&pool,&[1;32],src).await,Err(Error::RecipientUnavailable)));
    let h=reads::history(&pool,&[1;32]).await.unwrap();
    let j=Uuid::parse_str(h["items"].as_array().unwrap().iter().find(|r|r["type"]=="transfer").unwrap()["id"].as_str().unwrap()).unwrap();
    personal::note_set(&pool,&[1;32],j,src,"food","lunch").await.unwrap();
    assert!(matches!(personal::note_set(&pool,&[2;32],j,src,"food","bad").await,Err(Error::NotFound)));
    assert_eq!(reads::receipt(&pool,&[1;32],j,src).await.unwrap()["amount_minor"],"-12345");
    assert!(matches!(reads::receipt(&pool,&[2;32],j,src).await,Err(Error::NotFound)));
    let t=personal::template_set(&pool,&[1;32],None,"rent",dst,3000).await.unwrap();
    assert_eq!(personal::templates(&pool,&[1;32]).await.unwrap()["templates"][0]["amount_minor"],"3000");
    assert!(matches!(personal::template_delete(&pool,&[2;32],Uuid::parse_str(&t).unwrap()).await,Err(Error::NotFound)));
    assert!(security::throttle(&pool,"test",1).await.unwrap());assert!(!security::throttle(&pool,"test",1).await.unwrap());
    assert_eq!(security::sessions(&pool,&[1;32]).await.unwrap()["items"][0]["current"],true);
    core::logout(&pool,&[1;32]).await.unwrap();assert!(matches!(personal::snapshot(&pool,&[1;32]).await,Err(Error::Unauthorized)));
    pool.close().await;std::fs::remove_dir_all(path).unwrap();
}
