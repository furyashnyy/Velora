use velora_sqlite_core::{open,maintenance};
#[tokio::test]
async fn scheduler_audit_and_restart(){
 let dir=std::env::temp_dir().join(format!("velora-maintenance-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&dir).unwrap();let path=dir.join("db.sqlite3");
 let db=open(&path).await.unwrap();sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()+3600").execute(&db).await.unwrap();sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()-1 WHERE name='payments'").execute(&db).await.unwrap();
 let (a,b)=tokio::join!(maintenance::run_due(&db),maintenance::run_due(&db));let results=[a.unwrap(),b.unwrap()];assert_eq!(results.iter().filter(|x|x.is_some()).count(),1);assert_eq!(results.iter().flatten().next().unwrap()["outcome"],"ok");
 let n:i64=sqlx::query_scalar("SELECT count(*) FROM maintenance_runs WHERE name='payments' AND outcome='ok'").fetch_one(&db).await.unwrap();assert_eq!(n,1);db.close().await;
 let db=velora_sqlite_core::open_existing(&path).await.unwrap();assert!(maintenance::run_due(&db).await.unwrap().is_none());db.close().await;std::fs::remove_dir_all(dir).unwrap();
}
#[tokio::test]
async fn retry_rollback_dead_letter_and_recovery(){
 let dir=std::env::temp_dir().join(format!("velora-maintenance-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&dir).unwrap();let path=dir.join("db.sqlite3");let db=open(&path).await.unwrap();
 sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()+3600").execute(&db).await.unwrap();
 sqlx::query("INSERT INTO auth_attempts VALUES('test-old',unixepoch()-172800,1)").execute(&db).await.unwrap();
 sqlx::query("CREATE TRIGGER fixture_fail_cleanup BEFORE DELETE ON auth_attempts WHEN OLD.bucket='test-old' BEGIN SELECT RAISE(ABORT,'injected fixture failure'); END").execute(&db).await.unwrap();
 for attempt in 1..=5{
  sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()-1 WHERE name='cleanup'").execute(&db).await.unwrap();
  let result=maintenance::run_due(&db).await.unwrap().unwrap();assert_eq!(result["name"],"cleanup");assert_eq!(result["failures"],attempt);assert_eq!(result["outcome"],if attempt==5{"dead_letter"}else{"retry"});assert_eq!(result["error_class"],"database_error");
  if attempt==5{assert_eq!(result["retry_in_seconds"],900);}
  assert!(maintenance::run_due(&db).await.unwrap().is_none());
  assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM auth_attempts WHERE bucket='test-old'").fetch_one(&db).await.unwrap(),1);
 }
 assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM maintenance_runs WHERE name='cleanup' AND outcome IN ('retry','dead_letter')").fetch_one(&db).await.unwrap(),5);
 sqlx::query("DROP TRIGGER fixture_fail_cleanup").execute(&db).await.unwrap();sqlx::query("UPDATE maintenance_schedules SET next_run_at=unixepoch()-1 WHERE name='cleanup'").execute(&db).await.unwrap();
 assert_eq!(maintenance::run_due(&db).await.unwrap().unwrap()["outcome"],"ok");assert_eq!(sqlx::query_scalar::<_,i64>("SELECT failures FROM maintenance_schedules WHERE name='cleanup'").fetch_one(&db).await.unwrap(),0);
 assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM auth_attempts WHERE bucket='test-old'").fetch_one(&db).await.unwrap(),0);db.close().await;std::fs::remove_dir_all(dir).unwrap();
}
