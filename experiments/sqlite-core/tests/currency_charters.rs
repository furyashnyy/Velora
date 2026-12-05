use uuid::Uuid;
use velora_sqlite_core::{self as core, institutions as cb, Error};

#[tokio::test]
async fn new_issuer_registers_and_distributes_under_dual_control() {
    let path=std::env::temp_dir().join(format!("velora-charters-{}.sqlite3",Uuid::new_v4()));
    let pool=core::open(&path).await.unwrap();
    let reg = core::register(&pool,"regulator","$argon2id$fixture",&[1;32]).await.unwrap();
    core::register(&pool,"proposer","$argon2id$fixture",&[2;32]).await.unwrap();
    core::register(&pool,"reviewer","$argon2id$fixture",&[3;32]).await.unwrap();
    let recipient = core::register(&pool,"player","$argon2id$fixture",&[4;32]).await.unwrap();
    sqlx::query("INSERT INTO regulator_members(user_id) VALUES(?)").bind(reg.user_id).execute(&pool).await.unwrap();
    let make = |name| cb::Charter{code:"aur",currency_name:name,bank_name:"ЦБ Аурии",proposer:"proposer",reviewer:"reviewer",daily_issue_cap:150};
    let key=Uuid::new_v4();
    assert!(matches!(cb::cb_charter(&pool,&[4;32],key,make("Аур")).await,Err(Error::ScopeDenied)));
    let charter=cb::cb_charter(&pool,&[1;32],key,make("Аур")).await.unwrap();
    assert_eq!(charter["currency"],"SIM:AUR");
    assert_eq!(charter["cb"],"cb-aur");
    assert_eq!(cb::cb_charter(&pool,&[1;32],key,make("Аур")).await.unwrap()["replayed"],true);
    assert!(matches!(cb::cb_charter(&pool,&[1;32],key,make("Другой")).await,Err(Error::IdempotencyConflict)));
    assert!(matches!(cb::cb_charter(&pool,&[1;32],Uuid::new_v4(),make("Другой")).await,Err(Error::Duplicate)));
    let public=core::reads::catalog(&pool).await.unwrap();
    let rows=public["currencies"].as_array().unwrap();
    assert!(rows.iter().any(|r|r["code"]=="SIM:AUR" && r["name"]=="Аур"));
    assert!(rows.iter().any(|r|r["code"]=="SIM:VLR"));
    let summary=cb::cb_detail(&pool,"cb-aur").await.unwrap();
    assert_eq!(summary["summary"]["monetary_base_minor"],"0");
    assert_eq!(summary["summary"]["can_issue_to_wallet"],true);
    assert_eq!(cb::cb_detail(&pool,"cb-vlr").await.unwrap()["summary"]["can_issue_to_wallet"],false);
    assert!(matches!(cb::cb_submit_to(&pool,&[2;32],Uuid::new_v4(),"cb-aur","issue",1,None,Some(100),"Initial issuance",Some("player")).await,Err(Error::RecipientUnavailable)));
    let wallet=core::fx::open_wallet(&pool,&[4;32],"SIM:AUR").await.unwrap();
    let account=wallet["id"].as_str().unwrap();
    let proposal=cb::cb_submit_to(&pool,&[2;32],Uuid::new_v4(),"cb-aur","issue",1,None,Some(100),"Initial issuance",Some("player")).await.unwrap();
    let proposal_id=Uuid::parse_str(proposal["id"].as_str().unwrap()).unwrap();
    assert!(matches!(cb::cb_decide(&pool,&[2;32],"cb-aur",proposal_id,true,"Approve issuance").await,Err(Error::ScopeDenied)));
    let authorized = cb::cb_snapshot(&pool,&[3;32]).await.unwrap();
    assert_eq!(authorized["proposals"][0]["recipient"],"player");
    assert!(cb::cb_snapshot(&pool,&[4;32]).await.unwrap()["proposals"].as_array().unwrap().is_empty());
    assert_eq!(cb::cb_decide(&pool,&[3;32],"cb-aur",proposal_id,true,"Approve issuance").await.unwrap()["status"],"approved");
    let credited:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=? AND owner_id=? AND currency='SIM:AUR'").bind(account).bind(recipient.user_id).fetch_one(&pool).await.unwrap();
    assert_eq!(credited,100);
    let summary=cb::cb_detail(&pool,"cb-aur").await.unwrap();
    assert_eq!(summary["summary"]["monetary_base_minor"],"100");
    assert_eq!(summary["summary"]["facility_minor"],"0");
    let denied=cb::cb_submit(&pool,&[2;32],Uuid::new_v4(),"cb-aur","issue",1,None,Some(60),"Above daily cap").await.unwrap();
    let denied_id=Uuid::parse_str(denied["id"].as_str().unwrap()).unwrap();
    assert!(cb::cb_decide(&pool,&[3;32],"cb-aur",denied_id,true,"Should not apply").await.is_err());
    let reserve:i64=sqlx::query_scalar("SELECT r.balance+a.balance FROM fx_reserves f JOIN account_balances r ON r.id=f.liability JOIN account_balances a ON a.id=f.asset WHERE f.currency='SIM:AUR'").fetch_one(&pool).await.unwrap();
    assert_eq!(reserve,0);
    let orderbook=core::fx::book(&pool,"AUR-VLR").await.unwrap();
    assert!(orderbook["asks"].as_array().unwrap().is_empty());
    assert!(orderbook["bids"].as_array().unwrap().is_empty());
    let buy_wallet=core::fx::open_wallet(&pool,&[3;32],"SIM:AUR").await.unwrap();
    core::fx::place(&pool,&[4;32],Uuid::new_v4(),"AUR-VLR","sell","GTC",50,1).await.unwrap();
    let fill=core::fx::place(&pool,&[3;32],Uuid::new_v4(),"AUR-VLR","buy","IOC",50,1).await.unwrap();
    assert_eq!(fill["status"],"filled");
    let traded:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?").bind(buy_wallet["id"].as_str().unwrap()).fetch_one(&pool).await.unwrap();
    assert_eq!(traded,100);
    pool.close().await;
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn upgrade_0034_preserves_a_pending_proposal_and_existing_account() {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    let folder = std::env::temp_dir().join(format!("velora-upgrade-{}", Uuid::new_v4()));
    let old_migrations = folder.join("migrations");
    std::fs::create_dir_all(&old_migrations).unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_str().and_then(|n| n.split('_').next()?.parse::<u32>().ok()).is_some_and(|v| v <= 34) {
            std::fs::copy(entry.path(), old_migrations.join(name)).unwrap();
        }
    }
    let db = folder.join("old.sqlite3");
    let opts = SqliteConnectOptions::new().filename(&db).create_if_missing(true)
        .foreign_keys(true).pragma("recursive_triggers", "ON");
    let original = SqlitePoolOptions::new().max_connections(1).connect_with(opts).await.unwrap();
    sqlx::migrate::Migrator::new(old_migrations.as_path()).await.unwrap().run(&original).await.unwrap();
    let proposer = core::register(&original, "oldproposer", "$argon2id$fixture", &[21;32]).await.unwrap();
    let reviewer = core::register(&original, "oldreviewer", "$argon2id$fixture", &[22;32]).await.unwrap();
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO cb_members VALUES ('cb-vlr',?,'proposer'),('cb-vlr',?,'reviewer')")
        .bind(&proposer.user_id).bind(&reviewer.user_id).execute(&original).await.unwrap();
    sqlx::query("INSERT INTO cb_proposals(id,cb,proposer,idem,kind,expected_version,amount,reason)
                 VALUES(?,'cb-vlr',?,?,'issue',1,25,'Pending before migration')")
        .bind(id.to_string()).bind(&proposer.user_id).bind(Uuid::new_v4().to_string()).execute(&original).await.unwrap();
    // Before upgrading this really is a 0034 database. The current account
    // projection references newer migration views, so capture the legacy state
    // through columns that already exist in both schemas.
    let account_sql="SELECT id,book,currency,balance FROM account_balances WHERE owner_id=? AND kind='deposit' ORDER BY id";
    let before:Vec<(String,String,String,i64)>=sqlx::query_as(account_sql)
        .bind(&proposer.user_id).fetch_all(&original).await.unwrap();
    assert_eq!(before.len(),1);
    original.close().await;

    let upgraded = core::open_existing(&db).await.unwrap();
    let after:Vec<(String,String,String,i64)>=sqlx::query_as(account_sql)
        .bind(&proposer.user_id).fetch_all(&upgraded).await.unwrap();
    assert_eq!(before,after);
    let account=core::reads::accounts(&upgraded, &[21;32]).await.unwrap();
    let deposits=account["accounts"].as_array().unwrap();
    assert_eq!(deposits.len(),1);
    assert_eq!(deposits[0]["id"],before[0].0);
    assert_eq!(deposits[0]["currency"],before[0].2);
    assert_eq!(deposits[0]["balance_minor"],before[0].3.to_string());
    let latest: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations").fetch_one(&upgraded).await.unwrap();
    assert!(latest >= 35);
    let status = cb::cb_decide(&upgraded, &[22;32], "cb-vlr", id, true, "Reviewed after migration").await.unwrap();
    assert_eq!(status["status"], "approved");
    assert_eq!(cb::cb_detail(&upgraded,"cb-vlr").await.unwrap()["summary"]["issued_minor"], "25");
    upgraded.close().await;
    std::fs::remove_dir_all(folder).unwrap();
}
