//! Explicit, bounded consent to renew an already paid acquiring tariff. No real payment rails.
use super::{NOT_FOUND, OWNER, session};
use crate::{Api, ApiError, App, StatusCode, bad, conflict, idem, limit};
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Acquire, SqlitePool};
use std::time::Duration;
use uuid::Uuid;

pub(super) fn available() -> bool {
    match std::env::var("VELORA_SUBSCRIPTION_RENEWALS") {
        Err(std::env::VarError::NotPresent) => true,
        Ok(v) => v == "1",
        _ => false,
    }
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum OwnerRequest {
    Enable {
        subscription_id: Uuid,
        plan_id: Uuid,
        version: i64,
        amount_minor: String,
        period_days: i64,
        first_due: i64,
        max_count: i64,
        expires_at: i64,
        confirmed: bool,
    },
    Revoke {
        subscription_id: Uuid,
        mandate_id: Uuid,
    },
}
pub(crate) async fn merchant_update(
    State(app): State<App>,
    Path(merchant): Path<Uuid>,
    h: HeaderMap,
    Json(request): Json<OwnerRequest>,
) -> Api<Json<Value>> {
    let hash = session(&h, true)?;
    let key = idem(&h)?;
    if key.is_nil() {
        return Err(bad("invalid_subscription_data"));
    }
    limit(&app, &h, "tariff-renewal-decision", 15).await?;
    let mut tx = app.db.begin_with("BEGIN IMMEDIATE").await?;
    let merchant = merchant.to_string();
    let owner: String = sqlx::query_scalar(OWNER)
        .bind(&hash)
        .bind(&merchant)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(NOT_FOUND)?;
    let sub = match &request {
        OwnerRequest::Enable {
            subscription_id, ..
        }
        | OwnerRequest::Revoke {
            subscription_id, ..
        } => subscription_id.to_string(),
    };
    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM tariff_subscriptions WHERE id=? AND merchant_id=?)",
    )
    .bind(&sub)
    .bind(&merchant)
    .fetch_one(&mut *tx)
    .await?;
    if !owned {
        return Err(NOT_FOUND);
    }
    let key = key.to_string();
    let result = match request {
        OwnerRequest::Enable {
            plan_id,
            version,
            amount_minor,
            period_days,
            first_due,
            max_count,
            expires_at,
            confirmed,
            ..
        } => {
            let amount = amount_minor
                .parse::<i64>()
                .ok()
                .filter(|n| (1..=1_000_000_000_000).contains(n) && n.to_string() == amount_minor);
            if !confirmed
                || amount.is_none()
                || plan_id.is_nil()
                || !(1..=1_000_000_000).contains(&version)
                || !(7..=366).contains(&period_days)
                || !(1..=12).contains(&max_count)
                || first_due < 1
                || first_due.checked_add((max_count - 1) * period_days * 86400 + 86400)
                    != Some(expires_at)
            {
                return Err(bad("invalid_renewal_terms"));
            }
            let amount = amount.unwrap();
            let matches:Option<bool>=sqlx::query_scalar("SELECT owner_id=? AND subscription_id=? AND plan_id=? AND version=? AND amount_minor=? AND period_days=? AND first_due=? AND max_count=? AND expires_at=? FROM subscription_renewal_mandates WHERE id=?")
                .bind(&owner).bind(&sub).bind(plan_id.to_string()).bind(version).bind(amount).bind(period_days)
                .bind(first_due).bind(max_count).bind(expires_at).bind(&key).fetch_optional(&mut *tx).await?;
            match matches {
                Some(false) => return Err(conflict("idempotency_conflict")),
                Some(true) => {}
                None => {
                    if !available() {
                        return Err(ApiError(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "renewals_disabled",
                        ));
                    }
                    let reused: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM subscription_renewal_ends WHERE request_id=?)",
                    )
                    .bind(&key)
                    .fetch_one(&mut *tx)
                    .await?;
                    if reused {
                        return Err(conflict("idempotency_conflict"));
                    }
                    sqlx::query("INSERT INTO subscription_renewal_mandates(id,subscription_id,owner_id,plan_id,version,amount_minor,period_days,first_due,max_count,expires_at)
                        VALUES(?,?,?,?,?,?,?,?,?,?)")
                        .bind(&key).bind(&sub).bind(&owner).bind(plan_id.to_string()).bind(version).bind(amount)
                        .bind(period_days).bind(first_due).bind(max_count).bind(expires_at)
                        .execute(&mut *tx).await.map_err(command_error)?;
                }
            }
            // Replaying an old enable never restores a revoked or completed authorisation.
            let status:String=sqlx::query_scalar("SELECT coalesce(e.status,CASE WHEN unixepoch()>=min(a.due_at+86400,g.expires_at) THEN 'expired' ELSE 'active' END) FROM subscription_renewal_mandates g LEFT JOIN subscription_renewal_ends e ON e.mandate_id=g.id LEFT JOIN subscription_renewal_active a ON a.mandate_id=g.id WHERE g.id=?")
                .bind(&key).fetch_one(&mut *tx).await?;
            json!({"id":key,"status":status})
        }
        OwnerRequest::Revoke { mandate_id, .. } => {
            let mid = mandate_id.to_string();
            let mine:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscription_renewal_mandates WHERE id=? AND subscription_id=? AND owner_id=?)")
                .bind(&mid).bind(&sub).bind(&owner).fetch_one(&mut *tx).await?;
            if !mine {
                return Err(NOT_FOUND);
            }
            let prior: Option<String> = sqlx::query_scalar(
                "SELECT mandate_id FROM subscription_renewal_ends WHERE request_id=?",
            )
            .bind(&key)
            .fetch_optional(&mut *tx)
            .await?;
            match prior {
                Some(previous) if previous != mid => return Err(conflict("idempotency_conflict")),
                Some(_) => {}
                None => {
                    if sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS(SELECT 1 FROM subscription_renewal_mandates WHERE id=?)",
                    )
                    .bind(&key)
                    .fetch_one(&mut *tx)
                    .await?
                    {
                        return Err(conflict("idempotency_conflict"));
                    }
                    sqlx::query("INSERT INTO subscription_renewal_ends(mandate_id,status,actor_id,request_id) VALUES(?,'revoked',?,?)")
                        .bind(&mid).bind(&owner).bind(&key).execute(&mut *tx).await.map_err(command_error)?;
                }
            }
            json!({"id":mid,"status":"revoked"})
        }
    };
    tx.commit().await?;
    Ok(Json(result))
}
fn command_error(e: sqlx::Error) -> ApiError {
    if e.as_database_error().is_some_and(|db| {
        db.is_unique_violation()
            || db.is_check_violation()
            || matches!(
                db.message(),
                "inactive renewal mandate" | "invalid renewal mandate"
            )
    }) {
        conflict("renewal_state_changed")
    } else {
        e.into()
    }
}

pub(crate) fn spawn(db: SqlitePool) {
    if !available() {
        return;
    }
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_secs(5));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            if let Err(e) = run_due(&db).await {
                tracing::error!(error=%e,"subscription renewal queue unavailable");
            }
        }
    });
}
async fn run_due(db: &SqlitePool) -> Result<(), sqlx::Error> {
    // Read before taking the writer lock. Each merchant gets an independent transaction.
    let ids=sqlx::query_scalar::<_,String>("SELECT mandate_id FROM subscription_renewal_active WHERE due_at<=unixepoch() ORDER BY due_at,mandate_id LIMIT 32")
        .fetch_all(db).await?;
    for id in ids {
        if let Err(e) = run_one(db, &id).await {
            tracing::error!(mandate_id=%id,error=%e,"subscription renewal transaction failed");
        }
    }
    Ok(())
}
async fn run_one(db: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let job:Option<(String,String,i64,i64,i64,bool)>=sqlx::query_as(
        "SELECT g.subscription_id,g.owner_id,a.due_at,g.amount_minor,g.period_days,
         unixepoch()>=min(g.expires_at,a.due_at+86400)
         FROM subscription_renewal_active a JOIN subscription_renewal_mandates g ON g.id=a.mandate_id
         WHERE a.mandate_id=? AND a.due_at<=unixepoch()")
        .bind(id).fetch_optional(&mut *tx).await?;
    let Some((sub, owner, due, amount, days, expired)) = job else {
        return tx.commit().await;
    };
    let mut stop = None;
    if expired {
        stop = Some("expired");
    } else {
        let mut entry = tx.begin().await?;
        let charge=sqlx::query("INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
            VALUES(?,?,?,?,?,?,unixepoch(),unixepoch()+?*86400,'Автопродление по отдельному согласию владельца')")
            .bind(Uuid::new_v4().to_string()).bind(&sub).bind(&owner).bind(format!("renewal:{id}:{due}"))
            .bind(due).bind(amount).bind(days).execute(&mut *entry).await;
        match charge {
            Ok(_) => entry.commit().await?,
            Err(e) => {
                entry.rollback().await?;
                stop = Some(match e.as_database_error().map(|d| d.message()) {
                    Some("insufficient funds or ledger limit") => {
                        let low:bool=sqlx::query_scalar("SELECT b.balance<? FROM tariff_subscriptions s JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id JOIN account_balances b ON b.id=c.account_id WHERE s.id=?")
                          .bind(amount).bind(&sub).fetch_one(&mut *tx).await?;
                        if low {
                            "insufficient_funds"
                        } else {
                            "unavailable"
                        }
                    }
                    Some("subscription installment unavailable" | "inactive renewal mandate") => {
                        "unavailable"
                    }
                    _ if e.as_database_error().is_some_and(|d| {
                        d.code()
                            .and_then(|c| c.parse::<i32>().ok())
                            .is_some_and(|c| c & 255 == 19)
                    }) =>
                    {
                        tracing::error!(mandate_id=%id,error=%e,"subscription renewal constraint failed");
                        "failed"
                    }
                    _ => return Err(e), // I/O/locks: no financial action committed.
                });
            }
        }
    }
    if let Some(reason) = stop {
        sqlx::query("INSERT INTO subscription_renewal_ends(mandate_id,status) VALUES(?,?)")
            .bind(id)
            .bind(reason)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}
