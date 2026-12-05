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

#[tokio::test]
async fn history_older_pages_keep_non_uuid_legacy_anchors_scoped(){
    let path=std::env::temp_dir().join(format!("velora-history-pages-{}",Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let pool=core::open(&path.join("test.sqlite3")).await.unwrap();
    let a=core::register(&pool,"legacy_alice","$argon2id$fixture",&[81;32]).await.unwrap();
    let b=core::register(&pool,"legacy_bob","$argon2id$fixture",&[82;32]).await.unwrap();
    let mut tx=pool.begin().await.unwrap();
    for i in 0..=100 {
        let journal=format!("legacy-импорт-{i:03}");
        sqlx::query("INSERT INTO ledger_pairs (id,book,currency,event_type,correlation,actor,debit,credit,amount,created_at)
                     VALUES (?,'velora','SIM:VLR','transfer',?,?,?,?,1,1800020118)")
            .bind(&journal).bind(&journal).bind(&a.user_id).bind(&a.account_id).bind(&b.account_id)
            .execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    let first=reads::history_page(&pool,&[81;32],None).await.unwrap();
    let items=first["items"].as_array().unwrap();
    assert_eq!(items.len(),100);
    assert_eq!(items.last().unwrap()["id"],"legacy-импорт-001");
    assert!(items.last().unwrap().get("_cursor_epoch").is_none());
    let cursor=first["next_cursor"].as_str().unwrap();
    assert!(cursor.starts_with("v2."));
    let second=reads::history_page(&pool,&[81;32],Some(cursor)).await.unwrap();
    assert_eq!(second["items"].as_array().unwrap().len(),2);
    assert_eq!(second["items"][0]["id"],"legacy-импорт-000");
    assert!(second["next_cursor"].is_null());
    assert_eq!(reads::history_page(&pool,&[81;32],Some(cursor)).await.unwrap(),second);
    assert!(matches!(reads::history_page(&pool,&[82;32],Some(cursor)).await,Err(Error::Invalid)));
    assert!(matches!(reads::history_page(&pool,&[81;32],Some("v2.0.00.00")).await,Err(Error::Invalid)));
    pool.close().await;
    std::fs::remove_dir_all(path).unwrap();
}
