//! Opt-in bounded outbound delivery of operator-confirmed service notices.
//! Resolve current verified contacts server-side; never persist or log contact values.
use super::*;

const LIMIT: i64 = 4;
pub(super) const MAX_CHANNEL_DAY: i64 = 200;
const TTL: i64 = 86_400;
const LEASE: i64 = 120;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    Email,
    Telegram,
}
pub(super) fn campaigns_enabled() -> bool {
    std::env::var("VELORA_CONTROL_NOTICE_CAMPAIGNS")
        .ok()
        .as_deref()
        == Some("1")
}
impl Channel {
    pub(super) fn campaigns_available(self) -> bool {
        campaigns_enabled() && self.enabled()
    }
    pub(crate) fn from_action(action: &str) -> Option<Self> {
        match action {
            "send-email" => Some(Self::Email),
            "send-telegram" => Some(Self::Telegram),
            _ => None,
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Telegram => "telegram",
        }
    }
    fn knob(self) -> &'static str {
        match self {
            Self::Email => "VELORA_CONTROL_NOTICE_EMAIL",
            Self::Telegram => "VELORA_CONTROL_NOTICE_TELEGRAM",
        }
    }
    pub(crate) fn enabled(self) -> bool {
        if std::env::var(self.knob()).ok().as_deref() != Some("1") {
            return false;
        }
        match self {
            Self::Email => mail::notice_configured(),
            Self::Telegram => telegram::configured(),
        }
    }
}
enum Address {
    Email(String),
    Telegram(i64),
}
struct Delivery {
    id: String,
    attempt: i64,
    address: Address,
    title: String,
    body: String,
}
#[derive(Debug)]
pub(crate) enum Outcome {
    Accepted,
    Retry(u64),
    Rejected,
    Unknown,
}
async fn address(
    tx: &mut Transaction<'_, Sqlite>,
    uid: &str,
    channel: Channel,
) -> Result<Option<Address>, sqlx::Error> {
    let candidate = match channel {
        Channel::Email => sqlx::query_scalar(
            "SELECT email FROM users WHERE id=? AND email_verified=1 AND email IS NOT NULL AND deleted_at IS NULL AND deletion_requested_at IS NULL")
            .bind(uid).fetch_optional(&mut **tx).await?.map(Address::Email),
        Channel::Telegram => sqlx::query_scalar(
            "SELECT t.telegram_id FROM telegram_links t JOIN users u ON u.id=t.user_id WHERE t.user_id=? AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL")
            .bind(uid).fetch_optional(&mut **tx).await?.map(Address::Telegram),
    };
    Ok(candidate)
}
pub(crate) async fn enqueue(
    tx: &mut Transaction<'_, Sqlite>,
    notice: &str,
    recipient: &str,
    channel: Channel,
) -> Api<String> {
    if !channel.enabled() {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "notification_channel_disabled",
        ));
    }
    enqueue_pinned(tx, notice, recipient, channel, None).await
}
// Callers check that the channel is configured before entering this transaction.
// Tests exercise the complete queue and never start an outbound worker.
pub(super) async fn enqueue_pinned(
    tx: &mut Transaction<'_, Sqlite>,
    notice: &str,
    recipient: &str,
    channel: Channel,
    grant: Option<&str>,
) -> Api<String> {
    if address(tx, recipient, channel).await?.is_none() {
        return Err(bad("notification_contact_unavailable"));
    }
    let global:i64=sqlx::query_scalar("SELECT count(*) FROM control_notice_deliveries WHERE channel=? AND created_at>=unixepoch()-86400")
        .bind(channel.name()).fetch_one(&mut **tx).await?;
    if global >= MAX_CHANNEL_DAY {
        return Err(conflict("notification_channel_limit"));
    }
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO control_notice_deliveries(id,notice_id,channel,campaign_grant) VALUES(?,?,?,?)")
        .bind(&id)
        .bind(notice)
        .bind(channel.name())
        .bind(grant)
        .execute(&mut **tx)
        .await?;
    Ok(id)
}

async fn claim(db: &SqlitePool, channel: Channel) -> Result<Option<Delivery>, sqlx::Error> {
    claim_with_policy(db, channel, campaigns_enabled()).await
}
async fn claim_with_policy(
    db: &SqlitePool,
    channel: Channel,
    allow_campaigns: bool,
) -> Result<Option<Delivery>, sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE writer_gate SET marker=0 WHERE id=1")
        .execute(&mut *tx)
        .await?;
    if !allow_campaigns {
        sqlx::query("UPDATE control_notice_deliveries SET state='cancelled',campaign_skip_reason='campaigns_disabled',updated_at=unixepoch() WHERE channel=? AND campaign_grant IS NOT NULL AND state IN ('queued','retry')")
            .bind(channel.name()).execute(&mut *tx).await?;
    }
    // A crashed sender may have successfully contacted the provider. Mark
    // ambiguity instead of auto-replaying a notice the customer may already have.
    sqlx::query("UPDATE control_notice_attempts AS a SET finished_at=unixepoch(),result_class='lease_expired' WHERE a.finished_at IS NULL AND EXISTS (SELECT 1 FROM control_notice_deliveries d WHERE d.id=a.delivery_id AND d.channel=? AND d.state='sending' AND d.lease_until<=unixepoch())")
        .bind(channel.name()).execute(&mut *tx).await?;
    sqlx::query("UPDATE control_notice_deliveries SET state='unconfirmed',lease_until=NULL,result_class='lease_expired',updated_at=unixepoch() WHERE channel=? AND state='sending' AND lease_until<=unixepoch()")
        .bind(channel.name()).execute(&mut *tx).await?;
    sqlx::query("UPDATE control_notice_deliveries SET state='cancelled',result_class='expired',updated_at=unixepoch() WHERE channel=? AND state IN ('queued','retry') AND created_at<=unixepoch()-?")
        .bind(channel.name()).bind(TTL).execute(&mut *tx).await?;
    // Check a campaign's exact opt-in generation and live binding inside the
    // serialized claim, immediately before dispatch. Retry never reuses a stale grant.
    sqlx::query("UPDATE control_notice_deliveries AS d SET state='cancelled',campaign_skip_reason='consent_or_binding_changed',updated_at=unixepoch() WHERE d.channel=? AND d.state IN ('queued','retry') AND d.campaign_grant IS NOT NULL AND NOT EXISTS(SELECT 1 FROM current_campaign_grants g JOIN control_inbox_notices n ON n.recipient=g.user_id WHERE n.id=d.notice_id AND g.channel=d.channel AND g.grant_id=d.campaign_grant)")
        .bind(channel.name()).execute(&mut *tx).await?;
    let candidate:Option<(String,String,String,String,i64)>=sqlx::query_as(
        "SELECT d.id,n.recipient,n.title,n.body,d.attempts FROM control_notice_deliveries d JOIN control_inbox_notices n ON n.id=d.notice_id WHERE d.channel=? AND d.state IN ('queued','retry') AND d.next_attempt_at<=unixepoch() AND d.attempts<? ORDER BY d.next_attempt_at,d.created_at,d.id LIMIT 1")
        .bind(channel.name()).bind(LIMIT).fetch_optional(&mut *tx).await?;
    let Some((id, recipient, title, body, attempts)) = candidate else {
        tx.commit().await?;
        return Ok(None);
    };
    let Some(address) = address(&mut tx, &recipient, channel).await? else {
        sqlx::query("UPDATE control_notice_deliveries SET state='cancelled',result_class='contact_changed',updated_at=unixepoch() WHERE id=?")
            .bind(&id).execute(&mut *tx).await?;
        tx.commit().await?;
        return Ok(None);
    };
    let attempt = attempts + 1;
    sqlx::query("UPDATE control_notice_deliveries SET state='sending',attempts=?,lease_until=unixepoch()+?,updated_at=unixepoch() WHERE id=?")
        .bind(attempt).bind(LEASE).bind(&id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO control_notice_attempts(delivery_id,attempt) VALUES(?,?)")
        .bind(&id)
        .bind(attempt)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(Delivery {
        id,
        attempt,
        address,
        title,
        body,
    }))
}

async fn finish(db: &SqlitePool, job: &Delivery, outcome: Outcome) -> Result<(), sqlx::Error> {
    let (state, class, wait) = match outcome {
        Outcome::Accepted => ("submitted", "accepted", 0),
        Outcome::Rejected => ("rejected", "provider_rejected", 0),
        Outcome::Unknown => ("unconfirmed", "transport_unknown", 0),
        Outcome::Retry(delay) if job.attempt < LIMIT => {
            let spacing = 30u64 << (job.attempt - 1);
            (
                "retry",
                "provider_retry",
                delay.max(spacing).min(3600) as i64,
            )
        }
        Outcome::Retry(_) => ("rejected", "provider_retry", 0),
    };
    let mut tx = db.begin().await?;
    let applied=sqlx::query("UPDATE control_notice_deliveries SET state=?,lease_until=NULL,result_class=?,next_attempt_at=unixepoch()+?,updated_at=unixepoch() WHERE id=? AND state='sending' AND attempts=? AND lease_until>unixepoch()")
        .bind(state).bind(class).bind(wait).bind(&job.id).bind(job.attempt).execute(&mut *tx).await?.rows_affected();
    if applied == 1 {
        sqlx::query("UPDATE control_notice_attempts SET finished_at=unixepoch(),result_class=? WHERE delivery_id=? AND attempt=? AND finished_at IS NULL")
            .bind(class).bind(&job.id).bind(job.attempt).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(crate) fn spawn(db: SqlitePool) {
    for channel in [Channel::Email, Channel::Telegram] {
        if !channel.enabled() {
            continue;
        }
        let db = db.clone();
        tokio::spawn(async move {
            let builder = reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(12))
                .redirect(reqwest::redirect::Policy::none());
            #[cfg(test)]
            let builder=match std::env::var_os("VELORA_TEST_NOTICE_CA") {
                Some(path)=>builder.tls_built_in_root_certs(false).add_root_certificate(reqwest::Certificate::from_pem(&std::fs::read(path).unwrap()).unwrap()),
                None=>builder,
            };
            let client=builder.build()
                .inspect_err(|_| {
                    tracing::error!(
                        event = "notice_delivery_client_unavailable",
                        channel = channel.name()
                    )
                })
                .ok();
            let mut tick = tokio::time::interval(Duration::from_secs(3));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                if !channel.enabled() {
                    continue;
                }
                let job = match claim(&db, channel).await {
                    Ok(Some(j)) => j,
                    Ok(None) => continue,
                    Err(_) => {
                        tracing::warn!(
                            event = "notice_delivery_claim_error",
                            channel = channel.name()
                        );
                        continue;
                    }
                };
                let result = match &job.address {
                    Address::Email(email) => {
                        mail::send_notice(email, &job.id, &job.title, &job.body).await
                    }
                    Address::Telegram(id) => match &client {
                        Some(c) => telegram::send_notice(c, *id, &job.title, &job.body).await,
                        None => Outcome::Unknown,
                    },
                };
                if finish(&db, &job, result).await.is_err() {
                    tracing::warn!(event="notice_delivery_finalize_error",id=%job.id,channel=channel.name());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queue_is_single_claim_bounded_and_unconfirmed_jobs_are_not_replayed() {
        let path = std::env::temp_dir().join(format!("notice-queue-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let reg = core::register(&db, "noticefixture", "$argon2id$fixture", &[91; 32])
            .await
            .unwrap();
        sqlx::query("UPDATE users SET email='notice@example.test',email_verified=1 WHERE id=?")
            .bind(&reg.user_id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,12345678)")
            .bind(&reg.user_id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO control_notice_templates(id,title,body,updated_by) VALUES('t','Test notice','Local test only',?)")
            .bind(&reg.user_id).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO control_inbox_notices(id,recipient,template_id,template_version,title,body,authored_by) VALUES('n',?,'t',1,'Test notice','Local test only',?)")
            .bind(&reg.user_id).bind(&reg.user_id).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO control_notice_deliveries(id,notice_id,channel) VALUES('d','n','email'),('tg','n','telegram')")
            .execute(&db).await.unwrap();
        assert!(sqlx::query("INSERT INTO control_notice_deliveries(id,notice_id,channel) VALUES('collision','n','email')").execute(&db).await.is_err());
        let (a, b) = tokio::join!(claim(&db, Channel::Email), claim(&db, Channel::Email));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_ne!(a.is_some(), b.is_some());
        let job = a.or(b).unwrap();
        assert!(matches!(&job.address,Address::Email(value) if value=="notice@example.test"));
        assert_eq!(job.title, "Test notice");
        finish(&db, &job, Outcome::Retry(1)).await.unwrap();
        assert!(
            claim(&db, Channel::Email).await.unwrap().is_none(),
            "backoff enforced"
        );
        for attempt in 2..=4 {
            sqlx::query(
                "UPDATE control_notice_deliveries SET next_attempt_at=unixepoch() WHERE id='d'",
            )
            .execute(&db)
            .await
            .unwrap();
            let job = claim(&db, Channel::Email).await.unwrap().unwrap();
            assert_eq!(job.attempt, attempt);
            finish(&db, &job, Outcome::Retry(1)).await.unwrap();
        }
        let status: String =
            sqlx::query_scalar("SELECT state FROM control_notice_deliveries WHERE id='d'")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(status, "rejected");
        assert!(claim(&db, Channel::Email).await.unwrap().is_none());
        let t = claim(&db, Channel::Telegram).await.unwrap().unwrap();
        assert!(matches!(t.address, Address::Telegram(12345678)));
        sqlx::query("UPDATE control_notice_deliveries SET lease_until=unixepoch()-1 WHERE id='tg'")
            .execute(&db)
            .await
            .unwrap();
        assert!(claim(&db, Channel::Telegram).await.unwrap().is_none());
        finish(&db, &t, Outcome::Accepted).await.unwrap();
        let status: (String, String) = sqlx::query_as(
            "SELECT state,result_class FROM control_notice_deliveries WHERE id='tg'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(status, ("unconfirmed".into(), "lease_expired".into()));
        let logged: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM control_notice_attempts WHERE finished_at IS NOT NULL",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(logged, 5);
        // New queued work is cancelled, not re-directed, on verified identity change.
        sqlx::query("INSERT INTO control_inbox_notices(id,recipient,template_id,template_version,title,body,authored_by) VALUES('changed',?,'t',1,'Test notice','Local test only',?)")
            .bind(&reg.user_id).bind(&reg.user_id).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO control_notice_deliveries(id,notice_id,channel) VALUES('change-email','changed','email'),('change-tg','changed','telegram')")
            .execute(&db).await.unwrap();
        sqlx::query("UPDATE users SET email='new@example.test',email_verified=0 WHERE id=?")
            .bind(&reg.user_id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM telegram_links WHERE user_id=?")
            .bind(&reg.user_id)
            .execute(&db)
            .await
            .unwrap();
        assert!(claim(&db, Channel::Email).await.unwrap().is_none());
        assert!(claim(&db, Channel::Telegram).await.unwrap().is_none());
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM control_notice_deliveries WHERE state='cancelled' AND result_class='contact_changed'").fetch_one(&db).await.unwrap();
        assert_eq!(count, 2);
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}

// Tests use the production SQLite claim + result transition, never provider transport.
#[cfg(test)]
pub(super) async fn exercise_claim(
    db: &SqlitePool,
    channel: Channel,
    result: Outcome,
) -> Option<String> {
    let job = claim_with_policy(db, channel, true).await.unwrap()?;
    finish(db, &job, result).await.unwrap();
    Some(job.id)
}

#[cfg(test)]
pub(super) async fn exercise_disabled_campaign_gate(db: &SqlitePool, channel: Channel) -> bool {
    claim_with_policy(db, channel, false)
        .await
        .unwrap()
        .is_some()
}
