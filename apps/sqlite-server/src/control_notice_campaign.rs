//! Owner-confirmed, bounded campaigns for explicit existing users.
use super::*;
use crate::control_notice_delivery::Channel;
use crate::{control_access::ControlActor, control_center::Mutation};
use std::collections::BTreeSet;

const MAX_RECIPIENTS: usize = 20;
const MAX_TARGETS_DAY: i64 = 200;
const IMPACT: &str = "Сообщение появится только во внутренних уведомлениях выбранных пользователей. Email и Telegram-бот не используются.";

fn external(channel: &str) -> Option<Channel> {
    match channel {
        "email" => Some(Channel::Email),
        "telegram" => Some(Channel::Telegram),
        _ => None,
    }
}
fn impact(channel: Option<Channel>) -> &'static str {
    match channel {
        None => IMPACT,
        Some(Channel::Email) => {
            "Копия останется в банке. После подтверждения поставим письмо в очередь только для выбранных пользователей, если почта и согласие по-прежнему действительны. Доставка не гарантируется."
        }
        Some(Channel::Telegram) => {
            "Копия останется в банке. После подтверждения поставим сообщение Telegram в очередь только для выбранных пользователей с действующей привязкой и согласием. Доставка не гарантируется."
        }
    }
}
pub(crate) fn plan_actions() -> Vec<Value> {
    let mut list = Vec::new();
    for (id, label, channel) in [
        ("plan", "Внутри банка", None),
        (
            "plan-email",
            "Банк и email по подписке",
            Some(Channel::Email),
        ),
        (
            "plan-telegram",
            "Банк и Telegram по подписке",
            Some(Channel::Telegram),
        ),
    ] {
        if channel.is_some_and(|c| !c.campaigns_available()) {
            continue;
        }
        list.push(json!({"id":id,"label":label,"fields":[
            {"key":"template","label":"ID активного шаблона","type":"text","required":true},
            {"key":"recipients","label":"Логины через запятую или пробел, не больше 20","type":"text","required":true}
        ]}));
    }
    list
}
pub(crate) fn actions(record: &Value) -> Vec<Value> {
    if record["state"] != "planned" {
        return Vec::new();
    }
    let channel = record["channel"].as_str().and_then(external);
    let cancel = json!({"id":"cancel","label":"Отменить предварительный просмотр","fields":[]});
    if channel.is_some_and(|c| !c.campaigns_available()) {
        return vec![cancel];
    }
    let (label, prompt) = if channel.is_some() {
        (
            "Поставить в очередь",
            "Для постановки в очередь введите ОТПРАВИТЬ",
        )
    } else {
        (
            "Разослать внутри банка",
            "Для отправки введите ОПУБЛИКОВАТЬ",
        )
    };
    vec![
        json!({"id":"publish","label":label,"fields":[{
            "key":"confirmation","label":prompt,"type":"text","required":true
        }]}),
        cancel,
    ]
}
pub(crate) async fn describe(
    tx: &mut Transaction<'_, Sqlite>,
    record: &mut Value,
    id: &str,
) -> Result<(), sqlx::Error> {
    let rows: Vec<(String,String,Option<String>,Option<String>)>=sqlx::query_as(
        "SELECT r.login_preview,r.status,r.notice_id,d.state FROM control_notice_campaign_recipients r LEFT JOIN control_notice_deliveries d ON d.notice_id=r.notice_id AND d.campaign_grant=r.consent_snapshot WHERE r.campaign_id=? ORDER BY r.ordinal")
        .bind(id).fetch_all(&mut **tx).await?;
    record["recipients"] = json!(
        rows.into_iter()
            .map(|(login, status, notice, queue)| json!({
                "login":login,"status":status,"notice_id":notice,"delivery_state":queue
            }))
            .collect::<Vec<_>>()
    );
    record["impact"] = json!(impact(record["channel"].as_str().and_then(external)));
    Ok(())
}
fn parsed_logins(input: &str) -> Api<Vec<String>> {
    if input.len() > 2048 {
        return Err(bad("invalid_campaign_recipients"));
    }
    let mut matched = BTreeSet::new();
    let mut names = Vec::new();
    for piece in input
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
    {
        let login = piece.to_ascii_lowercase();
        if !(3..=32).contains(&login.len())
            || !login
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(bad("invalid_campaign_recipients"));
        }
        if matched.insert(login.clone()) {
            names.push(login);
        }
        if names.len() > MAX_RECIPIENTS {
            return Err(bad("campaign_recipient_limit"));
        }
    }
    if names.is_empty() {
        return Err(bad("invalid_campaign_recipients"));
    }
    Ok(names)
}
const ELIGIBLE: &str = "u.deleted_at IS NULL AND u.deletion_requested_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=u.id) AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)";

#[derive(sqlx::FromRow)]
struct DraftTemplate {
    title: String,
    body: String,
    version: i64,
}
async fn plan(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    template: &str,
    raw: &str,
    channel: Option<Channel>,
) -> Api<Mutation> {
    if Uuid::parse_str(template)
        .ok()
        .is_none_or(|u| u.to_string() != template)
    {
        return Err(bad("invalid_campaign_template"));
    }
    let wanted = parsed_logins(raw)?;
    let previews:i64=sqlx::query_scalar("SELECT count(*) FROM control_notice_campaigns WHERE requested_by=? AND created_at>=unixepoch()-3600")
        .bind(actor).fetch_one(&mut **tx).await?;
    if previews >= 10 {
        return Err(conflict("campaign_preview_limit"));
    }
    let source: DraftTemplate = sqlx::query_as(
        "SELECT title,body,version FROM control_notice_templates WHERE id=? AND active=1",
    )
    .bind(template)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| bad("invalid_campaign_template"))?;
    let data:Vec<(String,String)>=sqlx::query_as(&format!(
        "SELECT u.id,u.username FROM json_each(?1) j JOIN users u ON u.username=j.value WHERE {ELIGIBLE} ORDER BY CAST(j.key AS INTEGER)"
    )).bind(json!(wanted).to_string()).fetch_all(&mut **tx).await?;
    // Do not silently drop mistyped or currently ineligible requested users.
    if data.len() != wanted.len() {
        return Err(bad("campaign_recipients_unavailable"));
    }
    if let Some(ch) = channel {
        let (queued_today,published_today):(i64,i64)=sqlx::query_as(
            "SELECT (SELECT count(*) FROM control_notice_deliveries WHERE channel=? AND created_at>=unixepoch()-86400), (SELECT count(*) FROM control_notice_campaign_recipients r JOIN control_notice_campaigns c ON c.id=r.campaign_id WHERE c.state='published' AND c.resolved_at>=unixepoch()-86400 AND r.status='in_inbox')")
            .bind(ch.name()).fetch_one(&mut **tx).await?;
        if queued_today + data.len() as i64 > crate::control_notice_delivery::MAX_CHANNEL_DAY {
            return Err(conflict("notification_channel_limit"));
        }
        if published_today + data.len() as i64 > MAX_TARGETS_DAY {
            return Err(conflict("campaign_daily_limit"));
        }
    }
    let mut grants = Vec::with_capacity(data.len());
    for (user, _) in &data {
        let grant = if let Some(ch) = channel {
            let recent:i64=sqlx::query_scalar("SELECT count(*) FROM control_inbox_notices WHERE recipient=? AND created_at>=unixepoch()-86400").bind(user).fetch_one(&mut **tx).await?;
            if recent >= 20 {
                return Err(conflict("notification_recipient_limit"));
            }
            Some(
                sqlx::query_scalar::<_, String>(
                    "SELECT grant_id FROM current_campaign_grants WHERE user_id=? AND channel=?",
                )
                .bind(user)
                .bind(ch.name())
                .fetch_optional(&mut **tx)
                .await?
                .ok_or_else(|| bad("campaign_recipients_unavailable"))?,
            )
        } else {
            None
        };
        grants.push(grant);
    }
    let id = Uuid::new_v4().to_string();
    let expires:i64=sqlx::query_scalar("INSERT INTO control_notice_campaigns(id,template_id,template_version,title,body,requested_by,expected_count,channel) VALUES(?,?,?,?,?,?,?,?) RETURNING expires_at")
        .bind(&id).bind(template).bind(source.version).bind(&source.title).bind(&source.body).bind(actor).bind(data.len() as i64).bind(channel.map_or("internal",Channel::name))
        .fetch_one(&mut **tx).await?;
    for (i, (user, name)) in data.iter().enumerate() {
        sqlx::query("INSERT INTO control_notice_campaign_recipients(campaign_id,recipient,login_preview,ordinal,consent_snapshot) VALUES(?,?,?,?,?)")
            .bind(&id).bind(user).bind(name).bind((i+1) as i64).bind(&grants[i]).execute(&mut **tx).await?;
    }
    Ok(Mutation {
        response: json!({"id":id,"status":"planned","matched":data.len(),"expires_at":expires,"channel":channel.map_or("internal",Channel::name),"impact":impact(channel),"title":source.title,"body":source.body,"recipients":data.iter().map(|(_,login)|login).collect::<Vec<_>>()}),
        from_state: None,
        to_state: Some(format!("planned:{}", data.len())),
    })
}
#[derive(sqlx::FromRow)]
struct Campaign {
    channel: String,
    template_id: String,
    template_version: i64,
    title: String,
    body: String,
}
async fn publish(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    id: &str,
    confirmation: &Value,
    enabled: fn(Channel) -> bool,
) -> Api<Mutation> {
    let campaign:Campaign=sqlx::query_as("SELECT c.channel,c.template_id,c.template_version,c.title,c.body FROM control_notice_campaigns c JOIN control_notice_templates t ON t.id=c.template_id AND t.version=c.template_version AND t.active=1 WHERE c.id=? AND c.requested_by=? AND c.state='planned' AND c.expires_at>unixepoch()")
        .bind(id).bind(actor).fetch_optional(&mut **tx).await?.ok_or_else(||conflict("campaign_stale_or_final"))?;
    let channel = external(&campaign.channel);
    let word = if channel.is_some() {
        "ОТПРАВИТЬ"
    } else {
        "ОПУБЛИКОВАТЬ"
    };
    if confirmation != word {
        return Err(bad("campaign_confirmation_required"));
    }
    if channel.is_some_and(|c| !enabled(c)) {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "notification_channel_disabled",
        ));
    }
    let recipients:Vec<(String,String,Option<String>)>=sqlx::query_as("SELECT recipient,login_preview,consent_snapshot FROM control_notice_campaign_recipients WHERE campaign_id=? AND status='pending' ORDER BY ordinal")
        .bind(id).fetch_all(&mut **tx).await?;
    if recipients.is_empty() || recipients.len() > MAX_RECIPIENTS {
        return Err(conflict("campaign_stale_or_final"));
    }
    let daily:i64=sqlx::query_scalar("SELECT count(*) FROM control_notice_campaign_recipients r JOIN control_notice_campaigns c ON c.id=r.campaign_id WHERE c.state='published' AND c.resolved_at>=unixepoch()-86400 AND r.status='in_inbox'")
        .fetch_one(&mut **tx).await?;
    if daily + (recipients.len() as i64) > MAX_TARGETS_DAY {
        return Err(conflict("campaign_daily_limit"));
    }
    let mut results = Vec::new();
    let mut delivered = 0;
    for (uid, login, grant) in recipients {
        let eligible: bool = sqlx::query_scalar(&format!(
            "SELECT EXISTS(SELECT 1 FROM users u WHERE u.id=? AND {ELIGIBLE})"
        ))
        .bind(&uid)
        .fetch_one(&mut **tx)
        .await?;
        let sent:i64=sqlx::query_scalar("SELECT count(*) FROM control_inbox_notices WHERE recipient=? AND created_at>=unixepoch()-86400")
            .bind(&uid).fetch_one(&mut **tx).await?;
        let opted = if let Some(ch) = channel {
            sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM current_campaign_grants WHERE user_id=? AND channel=? AND grant_id=?)")
                .bind(&uid).bind(ch.name()).bind(&grant).fetch_one(&mut **tx).await?
        } else {
            true
        };
        let (status, notice) = if !eligible || !opted {
            ("unavailable", None)
        } else if sent >= 20 {
            ("recipient_limit", None)
        } else {
            let notice = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO control_inbox_notices(id,recipient,template_id,template_version,title,body,authored_by) VALUES(?,?,?,?,?,?,?)")
                .bind(&notice).bind(&uid).bind(&campaign.template_id).bind(campaign.template_version)
                .bind(&campaign.title).bind(&campaign.body).bind(actor).execute(&mut **tx).await?;
            delivered += 1;
            ("in_inbox", Some(notice))
        };
        let changed=sqlx::query("UPDATE control_notice_campaign_recipients SET status=?,notice_id=? WHERE campaign_id=? AND recipient=? AND status='pending'")
            .bind(status).bind(&notice).bind(id).bind(&uid).execute(&mut **tx).await?.rows_affected();
        if changed != 1 {
            return Err(conflict("campaign_stale_or_final"));
        }
        let queued = if let (Some(ch), Some(nid), Some(g)) =
            (channel, notice.as_deref(), grant.as_deref())
        {
            crate::control_notice_delivery::enqueue_pinned(tx, nid, &uid, ch, Some(g)).await?;
            true
        } else {
            false
        };
        results.push(json!({"login":login,"status":status,"notice_id":notice,"queued":queued}));
    }
    let changed=sqlx::query("UPDATE control_notice_campaigns SET state='published',resolved_at=unixepoch() WHERE id=? AND requested_by=? AND state='planned' AND expires_at>unixepoch()")
        .bind(id).bind(actor).execute(&mut **tx).await?.rows_affected();
    if changed != 1 {
        return Err(conflict("campaign_stale_or_final"));
    }
    Ok(Mutation {
        response: json!({"id":id,"status":"published","matched":results.len(),"in_inbox":delivered,"queued":if channel.is_some(){delivered}else{0},"results":results}),
        from_state: Some("planned".into()),
        to_state: Some(format!("published:{delivered}/{}", results.len())),
    })
}
pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if actor.role != "owner" {
        return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
    }
    match (id, action) {
        ("new", "plan" | "plan-email" | "plan-telegram") => {
            let channel = action.strip_prefix("plan-").and_then(external);
            if channel.is_some_and(|ch| !ch.campaigns_available()) {
                return Err(ApiError(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "notification_channel_disabled",
                ));
            }
            Ok(Some(
                plan(
                    tx,
                    &actor.user_id,
                    body["template"]
                        .as_str()
                        .ok_or_else(|| bad("invalid_campaign_template"))?,
                    body["recipients"]
                        .as_str()
                        .ok_or_else(|| bad("invalid_campaign_recipients"))?,
                    channel,
                )
                .await?,
            ))
        }
        (_, "publish") => Ok(Some(
            publish(
                tx,
                &actor.user_id,
                id,
                &body["confirmation"],
                Channel::campaigns_available,
            )
            .await?,
        )),
        (_, "cancel") => {
            let changed=sqlx::query("UPDATE control_notice_campaigns SET state='cancelled',resolved_at=unixepoch() WHERE id=? AND requested_by=? AND state='planned'")
                .bind(id).bind(&actor.user_id).execute(&mut **tx).await?.rows_affected();
            if changed != 1 {
                return Err(conflict("campaign_stale_or_final"));
            }
            Ok(Some(Mutation {
                response: json!({"id":id,"status":"cancelled"}),
                from_state: Some("planned".into()),
                to_state: Some("cancelled".into()),
            }))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn staged_campaign_is_internal_scoped_idempotent_and_reports_recipient_limits() {
        let path = std::env::temp_dir().join(format!("velora-campaign-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let owner = core::register(&db, "campaign_owner", "$argon2id$fixture", &[51; 32])
            .await
            .unwrap();
        let a = core::register(&db, "target_alpha", "$argon2id$fixture", &[52; 32])
            .await
            .unwrap();
        let b = core::register(&db, "target_bravo", "$argon2id$fixture", &[53; 32])
            .await
            .unwrap();
        let other = core::register(&db, "other_fixture", "$argon2id$fixture", &[54; 32])
            .await
            .unwrap();
        let owner = {
            let mut a = crate::control_access::test_actor(owner.user_id);
            a.label = "campaign_owner".into();
            a.role = "owner".into();
            a
        };
        let denied = {
            let mut a = crate::control_access::test_actor(other.user_id.clone());
            a.label = "other_fixture".into();
            a.role = "operator".into();
            a
        };
        let other_owner = ControlActor {
            role: "owner".into(),
            ..denied
        };
        let template = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO control_notice_templates(id,title,body,updated_by) VALUES(?,'Test bulletin','Internal test content',?)")
            .bind(&template).bind(&owner.user_id).execute(&db).await.unwrap();
        let input =
            json!({"template":template,"recipients":"TARGET_ALPHA, target_bravo\ntarget_alpha"});
        let mut tx = db.begin().await.unwrap();
        assert!(
            mutate(
                &mut tx,
                &{
                    let mut a = crate::control_access::test_actor(other_owner.user_id.clone());
                    a.label = "operator".into();
                    a.role = "operator".into();
                    a
                },
                "new",
                "plan",
                &input
            )
            .await
            .is_err()
        );
        assert!(
            plan(
                &mut tx,
                &owner.user_id,
                &template,
                "target_alpha,doesnotexist",
                None
            )
            .await
            .is_err()
        );
        assert!(
            plan(
                &mut tx,
                &owner.user_id,
                &template,
                "target_alpha@example.test",
                None
            )
            .await
            .is_err()
        );
        let draft = mutate(&mut tx, &owner, "new", "plan", &input)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(draft.response["matched"], 2);
        let id = draft.response["id"].as_str().unwrap();
        assert!(sqlx::query("INSERT INTO control_notice_campaign_recipients(campaign_id,recipient,login_preview,ordinal) VALUES(?,?, 'other_fixture',3)")
            .bind(id).bind(&other.user_id).execute(&mut *tx).await.is_err());
        assert!(
            mutate(
                &mut tx,
                &owner,
                id,
                "publish",
                &json!({"confirmation":"wrong"})
            )
            .await
            .is_err()
        );
        assert!(
            mutate(
                &mut tx,
                &other_owner,
                id,
                "publish",
                &json!({"confirmation":"ОПУБЛИКОВАТЬ"})
            )
            .await
            .is_err()
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM control_inbox_notices")
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
            0
        );
        // Eligible recipient is pinned by ID, even when their login later changes.
        sqlx::query("UPDATE users SET username='changed_alpha' WHERE id=?")
            .bind(&a.user_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        for _ in 0..20 {
            sqlx::query("INSERT INTO control_inbox_notices(id,recipient,template_id,template_version,title,body,authored_by) VALUES(?,?,?,1,'Earlier notice','Fixture only',?)")
                .bind(Uuid::new_v4().to_string()).bind(&b.user_id).bind(&template).bind(&owner.user_id).execute(&mut *tx).await.unwrap();
        }
        let pubd = mutate(
            &mut tx,
            &owner,
            id,
            "publish",
            &json!({"confirmation":"ОПУБЛИКОВАТЬ"}),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(pubd.response["in_inbox"], 1);
        assert_eq!(pubd.response["results"][0]["login"], "target_alpha");
        assert_eq!(pubd.response["results"][0]["status"], "in_inbox");
        assert_eq!(pubd.response["results"][1]["status"], "recipient_limit");
        assert!(
            mutate(
                &mut tx,
                &owner,
                id,
                "publish",
                &json!({"confirmation":"ОПУБЛИКОВАТЬ"})
            )
            .await
            .is_err()
        );
        let stale = plan(&mut tx, &owner.user_id, &template, "changed_alpha", None)
            .await
            .unwrap();
        sqlx::query("UPDATE control_notice_templates SET version=version+1,body='Revised content' WHERE id=?")
            .bind(&template).execute(&mut *tx).await.unwrap();
        assert!(
            publish(
                &mut tx,
                &owner.user_id,
                stale.response["id"].as_str().unwrap(),
                &json!("ОПУБЛИКОВАТЬ"),
                Channel::campaigns_available
            )
            .await
            .is_err()
        );
        tx.commit().await.unwrap();
        let inbox = core::inbox::snapshot(&db, &[52; 32]).await.unwrap();
        assert!(
            inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["notice_title"] == "Test bulletin"
                    && r["notice_body"] == "Internal test content")
        );
        let inbox = core::inbox::snapshot(&db, &[54; 32]).await.unwrap();
        assert!(
            !inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["notice_title"] == "Test bulletin")
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM control_notice_deliveries")
                .fetch_one(&db)
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM control_inbox_notices WHERE recipient=?"
            )
            .bind(&a.user_id)
            .fetch_one(&db)
            .await
            .unwrap(),
            1
        );
        let published = crate::control_ops::detail(&db, "notice-campaigns", id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            published["record"]["recipients"][1]["status"],
            "recipient_limit"
        );
        assert_eq!(published["actions"], json!([]));
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod campaign_consent_tests {
    use super::*;
    use crate::control_notice_delivery::{Outcome, exercise_claim};
    const A: &[u8; 32] = &[72; 32];
    const B: &[u8; 32] = &[73; 32];
    fn pref<'a>(v: &'a Value, c: &str) -> &'a Value {
        v["channels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["channel"] == c)
            .unwrap()
    }
    async fn switch(db: &SqlitePool, t: &[u8], c: &str, enabled: bool) -> Value {
        let d = core::inbox::campaign_preferences(db, t).await.unwrap();
        core::inbox::set_campaign_preference(
            db,
            t,
            c,
            enabled,
            pref(&d, c)["version"].as_str().unwrap(),
        )
        .await
        .unwrap()
    }
    async fn staged(db: &SqlitePool, owner: &str, t: &str, names: &str, ch: Channel) -> String {
        let mut tx = db.begin().await.unwrap();
        let p = plan(&mut tx, owner, t, names, Some(ch)).await.unwrap();
        let id = p.response["id"].as_str().unwrap().to_string();
        assert_eq!(p.response["channel"], ch.name());
        assert_eq!(p.response["title"], "Local bulletin");
        assert!(!p.response.to_string().contains("@example.invalid"));
        tx.commit().await.unwrap();
        id
    }
    async fn confirmed(db: &SqlitePool, owner: &str, id: &str) -> Value {
        let mut tx = db.begin().await.unwrap();
        let p = publish(&mut tx, owner, id, &json!("ОТПРАВИТЬ"), |_| true)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        p.response
    }
    #[tokio::test]
    async fn external_campaign_pins_consent_through_preview_queue_and_retry_without_network() {
        let path = std::env::temp_dir().join(format!("notice-consent-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let owner = core::register(&db, "opt_owner", "$argon2id$fixture", &[71; 32])
            .await
            .unwrap()
            .user_id;
        let a = core::register(&db, "opt_alpha", "$argon2id$fixture", A)
            .await
            .unwrap()
            .user_id;
        let b = core::register(&db, "opt_bravo", "$argon2id$fixture", B)
            .await
            .unwrap()
            .user_id;
        let template = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO control_notice_templates(id,title,body,updated_by) VALUES(?,'Local bulletin','Test only, no provider.',?)").bind(&template).bind(&owner).execute(&db).await.unwrap();
        let no_binding = core::inbox::campaign_preferences(&db, A).await.unwrap();
        assert_eq!(pref(&no_binding, "email")["available"], false);
        for (u, n, tg) in [(&a, "a@example.invalid", 11), (&b, "b@example.invalid", 12)] {
            sqlx::query("UPDATE users SET email=?, email_verified=1 WHERE id=?")
                .bind(n)
                .bind(u)
                .execute(&db)
                .await
                .unwrap();
            sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,?)")
                .bind(u)
                .bind(tg)
                .execute(&db)
                .await
                .unwrap();
        }
        let d = core::inbox::campaign_preferences(&db, A).await.unwrap();
        let original_version = pref(&d, "email")["version"].as_str().unwrap().to_owned();
        assert_eq!(pref(&d, "email")["enabled"], false);
        assert_eq!(pref(&d, "telegram")["enabled"], false);
        assert!(
            core::inbox::set_campaign_preference(&db, B, "email", true, &original_version)
                .await
                .is_err()
        );
        assert!(
            core::inbox::campaign_preferences(&db, &[0; 32])
                .await
                .is_err()
        );
        // Matching contact does not imply consent; one missing target rejects the entire draft.
        let mut tx = db.begin().await.unwrap();
        assert!(
            plan(
                &mut tx,
                &owner,
                &template,
                "opt_alpha",
                Some(Channel::Email)
            )
            .await
            .is_err()
        );
        tx.rollback().await.unwrap();
        switch(&db, A, "email", true).await;
        switch(&db, B, "email", true).await;
        let id = staged(
            &db,
            &owner,
            &template,
            "opt_alpha opt_bravo",
            Channel::Email,
        )
        .await;
        switch(&db, A, "email", false).await;
        assert!(
            core::inbox::set_campaign_preference(&db, A, "email", true, &original_version)
                .await
                .is_err()
        );
        let d = switch(&db, A, "email", true).await;
        assert_eq!(pref(&d, "telegram")["enabled"], false);
        let mut tx = db.begin().await.unwrap();
        assert!(
            publish(&mut tx, &owner, &id, &json!("ОПУБЛИКОВАТЬ"), |_| true)
                .await
                .is_err()
        );
        assert!(
            publish(&mut tx, &owner, &id, &json!("ОТПРАВИТЬ"), |_| {
                false
            })
            .await
            .is_err()
        );
        tx.rollback().await.unwrap();
        let saved = confirmed(&db, &owner, &id).await;
        assert_eq!(saved["queued"], 1);
        assert_eq!(saved["results"][0]["status"], "unavailable");
        let mut tx = db.begin().await.unwrap();
        assert!(
            publish(&mut tx, &owner, &id, &json!("ОТПРАВИТЬ"), |_| true)
                .await
                .is_err()
        );
        tx.rollback().await.unwrap();
        switch(&db, B, "telegram", true).await;
        let d = switch(&db, B, "email", false).await;
        assert_eq!(pref(&d, "telegram")["enabled"], true);
        switch(&db, B, "email", true).await;
        assert!(
            exercise_claim(&db, Channel::Email, Outcome::Accepted)
                .await
                .is_none()
        );
        let s: (String, Option<String>) =
            sqlx::query_as("SELECT state,campaign_skip_reason FROM control_notice_deliveries")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(
            s,
            (
                "cancelled".into(),
                Some("consent_or_binding_changed".into())
            )
        );
        // Retry checks the binding, even if the same Telegram ID gets linked back and explicitly opts in anew.
        let id = staged(&db, &owner, &template, "opt_bravo", Channel::Telegram).await;
        assert_eq!(confirmed(&db, &owner, &id).await["queued"], 1);
        assert!(
            exercise_claim(&db, Channel::Telegram, Outcome::Retry(30))
                .await
                .is_some()
        );
        sqlx::query("DELETE FROM telegram_links WHERE user_id=?")
            .bind(&b)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,12)")
            .bind(&b)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            pref(
                &core::inbox::campaign_preferences(&db, B).await.unwrap(),
                "telegram"
            )["enabled"],
            false
        );
        switch(&db, B, "telegram", true).await;
        assert!(
            exercise_claim(&db, Channel::Telegram, Outcome::Accepted)
                .await
                .is_none()
        );
        // Changing a verified email, even without toggling verified off, also invalidates the consent.
        let id = staged(&db, &owner, &template, "opt_alpha", Channel::Email).await;
        sqlx::query("UPDATE users SET email='replacement@example.invalid' WHERE id=?")
            .bind(&a)
            .execute(&db)
            .await
            .unwrap();
        switch(&db, A, "email", true).await;
        assert_eq!(confirmed(&db, &owner, &id).await["queued"], 0);
        // Positive path actually claims and stores provider acceptance (not delivery); there is no real adapter.
        let id = staged(&db, &owner, &template, "opt_bravo", Channel::Email).await;
        assert_eq!(confirmed(&db, &owner, &id).await["queued"], 1);
        assert!(
            exercise_claim(&db, Channel::Email, Outcome::Accepted)
                .await
                .is_some()
        );
        assert!(
            exercise_claim(&db, Channel::Email, Outcome::Accepted)
                .await
                .is_none()
        );
        let record = crate::control_ops::detail(&db, "notice-campaigns", &id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            record["record"]["recipients"][0]["delivery_state"],
            "submitted"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM control_notice_attempts")
                .fetch_one(&db)
                .await
                .unwrap(),
            2
        );
        // Switching off only batch delivery must suppress already-queued campaigns.
        let gated = staged(&db, &owner, &template, "opt_bravo", Channel::Telegram).await;
        assert_eq!(confirmed(&db, &owner, &gated).await["queued"], 1);
        assert!(
            !crate::control_notice_delivery::exercise_disabled_campaign_gate(
                &db,
                Channel::Telegram
            )
            .await
        );
        let class:String=sqlx::query_scalar("SELECT d.campaign_skip_reason FROM control_notice_deliveries d JOIN control_notice_campaign_recipients r ON r.notice_id=d.notice_id WHERE r.campaign_id=?").bind(&gated).fetch_one(&db).await.unwrap();
        assert_eq!(class, "campaigns_disabled");
        // Channel capacity is shared with one-to-one service notices; a rejected batch writes no partial copies.
        let id = staged(&db, &owner, &template, "opt_alpha", Channel::Email).await;
        sqlx::query("WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<198) INSERT INTO control_inbox_notices(id,recipient,template_id,template_version,title,body,authored_by) SELECT 'cap-'||x,?,?,1,'Existing notice','Test fixture',? FROM seq").bind(&owner).bind(&template).bind(&owner).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO control_notice_deliveries(id,notice_id,channel) SELECT id,id,'email' FROM control_inbox_notices WHERE id LIKE 'cap-%'").execute(&db).await.unwrap();

        let mut tx = db.begin().await.unwrap();
        assert!(
            publish(&mut tx, &owner, &id, &json!("ОТПРАВИТЬ"), |_| true)
                .await
                .is_err()
        );
        tx.rollback().await.unwrap();
        let state:(String,String)=sqlx::query_as("SELECT c.state,r.status FROM control_notice_campaigns c JOIN control_notice_campaign_recipients r ON r.campaign_id=c.id WHERE c.id=?").bind(&id).fetch_one(&db).await.unwrap();
        assert_eq!(state, ("planned".into(), "pending".into()));
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
