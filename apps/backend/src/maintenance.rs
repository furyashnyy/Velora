//! DB-local durable scheduling: each SQL call owns a bounded transaction.
use super::*;

pub(crate) fn spawn(db:PgPool) {
    tokio::spawn(async move {
        let mut ticks=tokio::time::interval(Duration::from_secs(3));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            // Five bounded jobs per tick; independent calls release the connection and locks.
            for _ in 0..5 {
                let result=sqlx::query_scalar::<_,Option<Value>>("SELECT maintenance_run_due()").fetch_one(&db).await;
                match result {
                    Ok(None)=>break,
                    Ok(Some(v))=>{
                        if v["outcome"]!="ok" {tracing::warn!(job=v["name"].as_str().unwrap_or("unknown"),outcome=v["outcome"].as_str().unwrap_or("unknown"),sqlstate=v["sqlstate"].as_str().unwrap_or("unknown"),"maintenance retry scheduled");}
                    }
                    Err(_)=>{tracing::error!("maintenance transaction failed; due job remains scheduled");break;}
                }
            }
        }
    });
}
