//! Owner-approved in-bank campaigns. Explicit existing users, not external channels.
use super::*;
use crate::{control_access::ControlActor, control_center::Mutation};
use std::collections::BTreeSet;

const MAX_RECIPIENTS: usize = 20;
const MAX_TARGETS_DAY: i64 = 200;
const IMPACT: &str = "Сообщение появится только во внутренних уведомлениях выбранных пользователей. Email и Telegram-бот не используются.";

pub(crate) fn plan_action() -> Value {
    json!({"id":"plan","label":"Подготовить рассылку","fields":[
        {"key":"template","label":"ID активного шаблона","type":"text","required":true},
        {"key":"recipients","label":"Логины через запятую или пробел, не больше 20","type":"text","required":true}
    ]})
}
pub(crate) fn actions(record: &Value) -> Vec<Value> {
    if record["state"] != "planned" {
        return Vec::new();
    }
    vec![
        json!({"id":"publish","label":"Разослать внутри банка","fields":[{
            "key":"confirmation","label":"Для отправки введите ОПУБЛИКОВАТЬ","type":"text","required":true
        }]}),
        json!({"id":"cancel","label":"Отменить предварительный просмотр","fields":[]}),
    ]
}
pub(crate) async fn describe(
    tx: &mut Transaction<'_, Sqlite>,
    record: &mut Value,
    id: &str,
) -> Result<(), sqlx::Error> {
    let rows: Vec<(String,String,Option<String>)>=sqlx::query_as(
        "SELECT login_preview,status,notice_id FROM control_notice_campaign_recipients WHERE campaign_id=? ORDER BY ordinal")
        .bind(id).fetch_all(&mut **tx).await?;
    record["recipients"] = json!(
        rows.into_iter()
            .map(|(login, status, notice)| json!({
                "login":login,"status":status,"notice_id":notice
            }))
            .collect::<Vec<_>>()
    );
    record["impact"] = json!(IMPACT);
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
    let id = Uuid::new_v4().to_string();
    let expires:i64=sqlx::query_scalar("INSERT INTO control_notice_campaigns(id,template_id,template_version,title,body,requested_by,expected_count) VALUES(?,?,?,?,?,?,?) RETURNING expires_at")
        .bind(&id).bind(template).bind(source.version).bind(&source.title).bind(&source.body).bind(actor).bind(data.len() as i64)
        .fetch_one(&mut **tx).await?;
    for (i, (user, name)) in data.iter().enumerate() {
        sqlx::query("INSERT INTO control_notice_campaign_recipients(campaign_id,recipient,login_preview,ordinal) VALUES(?,?,?,?)")
            .bind(&id).bind(user).bind(name).bind((i+1) as i64).execute(&mut **tx).await?;
    }
    Ok(Mutation {
        response: json!({"id":id,"status":"planned","matched":data.len(),"expires_at":expires,"impact":IMPACT}),
        from_state: None,
        to_state: Some(format!("planned:{}", data.len())),
    })
}
#[derive(sqlx::FromRow)]
struct Campaign {
    template_id: String,
    template_version: i64,
    title: String,
    body: String,
}
async fn publish(tx: &mut Transaction<'_, Sqlite>, actor: &str, id: &str) -> Api<Mutation> {
    let campaign:Campaign=sqlx::query_as("SELECT c.template_id,c.template_version,c.title,c.body FROM control_notice_campaigns c JOIN control_notice_templates t ON t.id=c.template_id AND t.version=c.template_version AND t.active=1 WHERE c.id=? AND c.requested_by=? AND c.state='planned' AND c.expires_at>unixepoch()")
        .bind(id).bind(actor).fetch_optional(&mut **tx).await?.ok_or_else(||conflict("campaign_stale_or_final"))?;
    let recipients:Vec<(String,String)>=sqlx::query_as("SELECT recipient,login_preview FROM control_notice_campaign_recipients WHERE campaign_id=? AND status='pending' ORDER BY ordinal")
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
    for (uid, login) in recipients {
        let eligible: bool = sqlx::query_scalar(&format!(
            "SELECT EXISTS(SELECT 1 FROM users u WHERE u.id=? AND {ELIGIBLE})"
        ))
        .bind(&uid)
        .fetch_one(&mut **tx)
        .await?;
        let sent:i64=sqlx::query_scalar("SELECT count(*) FROM control_inbox_notices WHERE recipient=? AND created_at>=unixepoch()-86400")
            .bind(&uid).fetch_one(&mut **tx).await?;
        let (status, notice) = if !eligible {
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
        results.push(json!({"login":login,"status":status,"notice_id":notice}));
    }
    let changed=sqlx::query("UPDATE control_notice_campaigns SET state='published',resolved_at=unixepoch() WHERE id=? AND requested_by=? AND state='planned' AND expires_at>unixepoch()")
        .bind(id).bind(actor).execute(&mut **tx).await?.rows_affected();
    if changed != 1 {
        return Err(conflict("campaign_stale_or_final"));
    }
    Ok(Mutation {
        response: json!({"id":id,"status":"published","matched":results.len(),"in_inbox":delivered,"results":results}),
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
        ("new", "plan") => Ok(Some(
            plan(
                tx,
                &actor.user_id,
                body["template"]
                    .as_str()
                    .ok_or_else(|| bad("invalid_campaign_template"))?,
                body["recipients"]
                    .as_str()
                    .ok_or_else(|| bad("invalid_campaign_recipients"))?,
            )
            .await?,
        )),
        (_, "publish") => {
            if body["confirmation"] != "ОПУБЛИКОВАТЬ" {
                return Err(bad("campaign_confirmation_required"));
            }
            Ok(Some(publish(tx, &actor.user_id, id).await?))
        }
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
        let owner = ControlActor {
            user_id: owner.user_id,
            label: "campaign_owner".into(),
            role: "owner".into(),
        };
        let denied = ControlActor {
            user_id: other.user_id.clone(),
            label: "other_fixture".into(),
            role: "operator".into(),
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
                &ControlActor {
                    user_id: other_owner.user_id.clone(),
                    label: "operator".into(),
                    role: "operator".into()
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
                "target_alpha,doesnotexist"
            )
            .await
            .is_err()
        );
        assert!(
            plan(
                &mut tx,
                &owner.user_id,
                &template,
                "target_alpha@example.test"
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
        let stale = plan(&mut tx, &owner.user_id, &template, "changed_alpha")
            .await
            .unwrap();
        sqlx::query("UPDATE control_notice_templates SET version=version+1,body='Revised content' WHERE id=?")
            .bind(&template).execute(&mut *tx).await.unwrap();
        assert!(
            publish(
                &mut tx,
                &owner.user_id,
                stale.response["id"].as_str().unwrap()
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
