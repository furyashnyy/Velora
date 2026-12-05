use super::{Error, Result, Sqlite, Transaction, Uuid, Value, id, json, reason_text};

pub struct PayoutSchedule {
    pub enabled: bool,
    pub interval_seconds: i64,
    pub minimum_minor: i64,
    pub maximum_minor: i64,
    pub retained_minor: i64,
    pub version: i64,
}

pub async fn payout_schedule_in_tx(
    tx: &mut Transaction<'_, Sqlite>, actor: &str, merchant: Uuid, schedule: PayoutSchedule, reason: &str,
) -> Result<Value> {
    let reason=reason_text(reason)?;
    let merchant=merchant.to_string();
    let PayoutSchedule {enabled, interval_seconds, minimum_minor, maximum_minor, retained_minor, version}=schedule;
    if !(3600..=2_678_400).contains(&interval_seconds)
       || !(1..=1_000_000_000_000).contains(&minimum_minor)
       || !(minimum_minor..=1_000_000_000_000).contains(&maximum_minor)
       || !(0..=1_000_000_000_000).contains(&retained_minor) || version<0
    { return Err(Error::Invalid); }
    let exists: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM merchants WHERE id=?)")
        .bind(&merchant).fetch_one(&mut **tx).await?;
    if !exists {return Err(Error::NotFound);}
    let previous: Option<i64>=sqlx::query_scalar("SELECT version FROM control_payout_schedules WHERE merchant_id=?")
        .bind(&merchant).fetch_optional(&mut **tx).await?;
    if previous.unwrap_or(0)!=version {return Err(Error::IdempotencyConflict);}
    let next=version.checked_add(1).ok_or(Error::Limit)?;
    sqlx::query(
         "INSERT INTO control_payout_schedules(merchant_id,enabled,interval_seconds,minimum,maximum,retained,
          next_run_at,changed_by,reason,version)
          VALUES(?,?,?,?,?,?,unixepoch()+?,?,?,?)
          ON CONFLICT(merchant_id) DO UPDATE SET enabled=excluded.enabled,interval_seconds=excluded.interval_seconds,
          minimum=excluded.minimum,maximum=excluded.maximum,retained=excluded.retained,next_run_at=excluded.next_run_at,
          changed_by=excluded.changed_by,reason=excluded.reason,changed_at=excluded.changed_at,version=excluded.version",
    ).bind(&merchant).bind(enabled).bind(interval_seconds).bind(minimum_minor).bind(maximum_minor)
      .bind(retained_minor).bind(interval_seconds).bind(actor).bind(reason).bind(next)
      .execute(&mut **tx).await?;
    Ok(json!({"id":merchant,"version":next,"enabled":enabled}))
}

pub(crate) async fn payouts_due_in_tx(tx: &mut Transaction<'_, Sqlite>) -> Result<usize> {
    use sqlx::Acquire;
    let due: Vec<String>=sqlx::query_scalar(
       "SELECT merchant_id FROM control_payout_schedules WHERE enabled=1 AND next_run_at<=unixepoch()
        ORDER BY next_run_at,merchant_id LIMIT 100",
    ).fetch_all(&mut **tx).await?;
    let mut processed=0;
    for merchant in &due {
        // A failing payout must not rollback another merchant's payment or
        // earlier authorization expiry and reserve release in this worker tick.
        let mut one=tx.begin().await?;
        let result=sqlx::query(
            "INSERT INTO control_payout_runs(id,merchant_id,due_at,status,amount)
             SELECT ?,merchant_id,next_run_at,
               CASE WHEN destination IS NULL THEN 'restricted' WHEN amount<minimum THEN 'below_minimum'
                    ELSE 'completed' END,
               CASE WHEN destination IS NOT NULL AND amount>=minimum THEN amount ELSE 0 END
             FROM control_payout_due_amount WHERE merchant_id=?",
        ).bind(id()).bind(merchant).execute(&mut *one).await;
        match result {
            Ok(_)=>{one.commit().await?;processed+=1;}
            Err(_)=>{
                one.rollback().await?;
                sqlx::query("UPDATE control_payout_schedules SET next_run_at=unixepoch()+300 WHERE merchant_id=?")
                    .bind(merchant).execute(&mut **tx).await?;
                sqlx::query(
                    "INSERT INTO maintenance_runs(id,name,started_at,finished_at,outcome,error_class)
                     VALUES(?,'payments',unixepoch(),unixepoch(),'retry','merchant_payout_database_error')",
                ).bind(id()).execute(&mut **tx).await?;
            }
        }
    }
    Ok(processed)
}

pub async fn auto_capture_policy_in_tx(
    tx: &mut Transaction<'_,Sqlite>, actor:&str, merchant:Uuid, enabled:bool, reason:&str,
) -> Result<Value> {
    let reason=reason_text(reason)?;
    let merchant=merchant.to_string();
    let exists: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM merchants WHERE id=?)")
        .bind(&merchant).fetch_one(&mut **tx).await?;
    if !exists {return Err(Error::NotFound);}
    sqlx::query(
        "INSERT INTO control_auto_capture_policies(merchant_id,enabled,changed_by,reason) VALUES(?,?,?,?)
         ON CONFLICT(merchant_id) DO UPDATE SET enabled=excluded.enabled,changed_by=excluded.changed_by,
              reason=excluded.reason,changed_at=excluded.changed_at",
    ).bind(&merchant).bind(enabled).bind(actor).bind(reason).execute(&mut **tx).await?;
    Ok(json!({"id":merchant,"enabled":enabled}))
}

pub(crate) async fn capture_on_authorize_in_tx(
    tx: &mut Transaction<'_,Sqlite>, payment:&str,
) -> Result<bool> {
    let n=sqlx::query(
       "INSERT INTO payment_actions(id,payment_id,action,actor,capture_amount)
        SELECT ?,p.id,'captured',p.merchant_owner,p.amount FROM control_auto_capture_intents a
        JOIN payment_context p ON p.id=a.payment_id WHERE a.payment_id=? AND p.status='authorized'",
    ).bind(id()).bind(payment).execute(&mut **tx).await?.rows_affected();
    Ok(n==1)
}
