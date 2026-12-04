//! Explicit owner-operated simulation profiles; previews never perform payments.
use super::*;
use crate::{control_access::ControlActor, control_center::Mutation};
use velora_sqlite_core::issuer_authorization::Settings;
const IMPACT: &str = "Только будущие оценочные авторизации карт, выпущенных Velora. Активные резервы, обычная оплата и остатки не меняются.";
pub(crate) fn enabled() -> bool {
    std::env::var("VELORA_CONTROL_SCENARIOS").ok().as_deref() == Some("1")
}
pub(crate) fn can_plan() -> Value {
    json!({"id":"plan","label":"Подготовить сценарий","fields":[{
        "key":"profile","label":"Профиль: standard (15 мин), extra_review (30 мин), pause_estimated (пауза)",
        "type":"text","required":true
    }]})
}
pub(crate) fn action_list(record: &Value) -> Vec<Value> {
    if record["state"] != "planned" {
        return Vec::new();
    }
    let mut actions = vec![json!({"id":"cancel","label":"Отменить сценарий","fields":[]})];
    if enabled() {
        actions.push(json!({"id":"apply","label":"Применить сценарий", "fields":[{
        "key":"confirmation","label":"Для применения введите ПРИМЕНИТЬ","type":"text","required":true
    }]}));
    }
    actions
}
#[derive(sqlx::FromRow)]
struct Plan {
    base_version: i64,
    before_enabled: bool,
    before_hold_seconds: i64,
    after_enabled: bool,
    after_hold_seconds: i64,
}
fn display(settings: Settings) -> Value {
    json!({"estimated_authorization":settings.enabled,"hold_seconds":settings.hold_seconds,"version":settings.version})
}
fn audit_state(settings: Settings) -> String {
    format!(
        "version={};estimated={};hold_seconds={}",
        settings.version, settings.enabled, settings.hold_seconds
    )
}
fn proposed(profile: &str, current: Settings) -> Api<Settings> {
    let (enabled, hold_seconds) = match profile {
        "standard" => (true, 900),
        "extra_review" => (true, 1800),
        "pause_estimated" => (false, current.hold_seconds),
        _ => return Err(bad("invalid_scenario_profile")),
    };
    Ok(Settings {
        enabled,
        hold_seconds,
        version: current.version,
    })
}
async fn plan(tx: &mut Transaction<'_, Sqlite>, actor: &str, profile: &str) -> Api<Mutation> {
    let before = core::issuer_authorization::platform_policy(tx).await?;
    let after = proposed(profile, before)?;
    if before.enabled == after.enabled && before.hold_seconds == after.hold_seconds {
        return Err(conflict("scenario_already_active"));
    }
    if before.version >= 1_000_000_000 {
        return Err(conflict("scenario_policy_limit"));
    }
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM control_scenarios WHERE requested_by=? AND created_at>=unixepoch()-3600")
        .bind(actor).fetch_one(&mut **tx).await?;
    if count >= 10 {
        return Err(conflict("scenario_rate_limit"));
    }
    let id = Uuid::new_v4().to_string();
    let expires:i64=sqlx::query_scalar("INSERT INTO control_scenarios(id,requested_by,profile,base_version,before_enabled,before_hold_seconds,after_enabled,after_hold_seconds) VALUES(?,?,?,?,?,?,?,?) RETURNING expires_at")
        .bind(&id).bind(actor).bind(profile).bind(before.version).bind(before.enabled).bind(before.hold_seconds)
        .bind(after.enabled).bind(after.hold_seconds).fetch_one(&mut **tx).await?;
    Ok(Mutation {
        response: json!({"id":id,"status":"planned","expires_at":expires,"impact":IMPACT,
        "before":display(before),"after":display(Settings{version:before.version+1,..after})}),
        from_state: Some(audit_state(before)),
        to_state: Some("planned".into()),
    })
}
async fn apply(tx: &mut Transaction<'_, Sqlite>, actor: &str, id: &str) -> Api<Mutation> {
    let plan:Plan=sqlx::query_as("SELECT base_version,before_enabled,before_hold_seconds,after_enabled,after_hold_seconds FROM control_scenarios WHERE id=? AND requested_by=? AND state='planned' AND expires_at>unixepoch()")
        .bind(id).bind(actor).fetch_optional(&mut **tx).await?.ok_or_else(||conflict("scenario_stale_or_final"))?;
    let before = Settings {
        enabled: plan.before_enabled,
        hold_seconds: plan.before_hold_seconds,
        version: plan.base_version,
    };
    let after = Settings {
        enabled: plan.after_enabled,
        hold_seconds: plan.after_hold_seconds,
        version: plan.base_version,
    };
    let info = core::issuer_authorization::apply_platform_preview(tx, actor, before, after).await?;
    let next = after.version + 1;
    let count=sqlx::query("UPDATE control_scenarios SET state='applied',applied_version=?,resolved_at=unixepoch() WHERE id=? AND state='planned' AND expires_at>unixepoch()")
        .bind(next).bind(id).execute(&mut **tx).await?.rows_affected();
    if count != 1 {
        return Err(conflict("scenario_stale_or_final"));
    }
    Ok(Mutation {
        response: json!({"id":id,"status":"applied","policy":info,"impact":IMPACT}),
        from_state: Some(audit_state(before)),
        to_state: Some(audit_state(Settings {
            version: next,
            ..after
        })),
    })
}
async fn cancel(tx: &mut Transaction<'_, Sqlite>, actor: &str, id: &str) -> Api<Mutation> {
    if sqlx::query("UPDATE control_scenarios SET state='cancelled',resolved_at=unixepoch() WHERE id=? AND requested_by=? AND state='planned'")
        .bind(id).bind(actor).execute(&mut **tx).await?.rows_affected()!=1 {
        return Err(conflict("scenario_stale_or_final"));
    }
    Ok(Mutation {
        response: json!({"id":id,"status":"cancelled"}),
        from_state: Some("planned".into()),
        to_state: Some("cancelled".into()),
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
        ("new", "plan") if enabled() => Ok(Some(
            plan(
                tx,
                &actor.user_id,
                body["profile"]
                    .as_str()
                    .ok_or_else(|| bad("invalid_scenario_profile"))?,
            )
            .await?,
        )),
        (_, "apply") if enabled() => {
            if body["confirmation"] != "ПРИМЕНИТЬ" {
                return Err(bad("scenario_confirmation_required"));
            }
            Ok(Some(apply(tx, &actor.user_id, id).await?))
        }
        (_, "cancel") => Ok(Some(cancel(tx, &actor.user_id, id).await?)),
        ("new", "plan") | (_, "apply") => Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "scenarios_not_enabled",
        )),
        _ => Ok(None),
    }
}
pub(crate) fn describe(record: &mut Value) {
    record["impact"] = json!(IMPACT);
    record["before_enabled"] = json!(record["before_enabled"] == 1);
    record["after_enabled"] = json!(record["after_enabled"] == 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn staged_issuer_scenarios_change_only_future_estimated_payments() {
        let path =
            std::env::temp_dir().join(format!("velora-scenarios-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let seller = core::register(&db, "seller_fixture", "$argon2id$fixture", &[51; 32])
            .await
            .unwrap();
        let buyer = core::register(&db, "buyer_fixture", "$argon2id$fixture", &[52; 32])
            .await
            .unwrap();
        let third = core::register(&db, "third_fixture", "$argon2id$fixture", &[53; 32])
            .await
            .unwrap();
        let sid = Uuid::parse_str(&seller.account_id).unwrap();
        core::transfer(
            &db,
            &[52; 32],
            Uuid::new_v4(),
            Uuid::parse_str(&buyer.account_id).unwrap(),
            sid,
            50_000,
        )
        .await
        .unwrap();
        core::transfer(
            &db,
            &[53; 32],
            Uuid::new_v4(),
            Uuid::parse_str(&third.account_id).unwrap(),
            sid,
            100_000,
        )
        .await
        .unwrap();
        fn id(v: &Value) -> Uuid {
            Uuid::parse_str(v["id"].as_str().unwrap()).unwrap()
        }
        let co =
            id(
                &core::business::establish(&db, &[51; 32], Uuid::new_v4(), "Fixture Company", 1)
                    .await
                    .unwrap(),
            );
        let me = id(
            &core::network::register_merchant(&db, &[51; 32], Uuid::new_v4(), co, 1)
                .await
                .unwrap(),
        );
        let pos = id(&core::network::register_terminal(
            &db,
            &[51; 32],
            Uuid::new_v4(),
            me,
            1,
            "Fixture POS",
        )
        .await
        .unwrap());
        let intent = || {
            core::network::create(
                &db,
                &[51; 32],
                Uuid::new_v4(),
                pos,
                2_000,
                "Fixture intent",
                core::network::HoldOptions {
                    card_authorization: true,
                    ..Default::default()
                },
            )
        };
        let first = id(&intent().await.unwrap());
        let second = id(&intent().await.unwrap());
        let card = id(&core::business::issue_card(
            &db,
            &[52; 32],
            Uuid::new_v4(),
            "azure",
            "velora",
            "SIM:VLR",
        )
        .await
        .unwrap());
        core::network::step(&db, &[52; 32], first, "authorize", Some(card), Some(2_000))
            .await
            .unwrap();
        let seconds = |pid: Uuid| {
            sqlx::query_scalar::<_,i64>("SELECT issuer_hold_seconds FROM payment_actions WHERE payment_id=? AND action='authorized'")
            .bind(pid.to_string()).fetch_one(&db)
        };
        assert_eq!(seconds(first).await.unwrap(), 900);
        let payments =
            || sqlx::query_scalar::<_, i64>("SELECT count(*) FROM payment_actions").fetch_one(&db);
        let before = payments().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        let actor = ControlActor {
            user_id: seller.user_id.clone(),
            label: "seller_fixture".into(),
            role: "operator".into(),
        };
        assert!(
            mutate(
                &mut tx,
                &actor,
                "new",
                "plan",
                &json!({"profile":"extra_review"})
            )
            .await
            .is_err()
        );
        assert!(plan(&mut tx, &seller.user_id, "standard").await.is_err());
        let staged = plan(&mut tx, &seller.user_id, "extra_review")
            .await
            .unwrap();
        let slow = staged.response["id"].as_str().unwrap();
        let stale = plan(&mut tx, &seller.user_id, "pause_estimated")
            .await
            .unwrap();
        let stale = stale.response["id"].as_str().unwrap();
        assert_eq!(staged.response["before"]["hold_seconds"], 900);
        assert_eq!(staged.response["after"]["hold_seconds"], 1800);
        assert_eq!(
            core::issuer_authorization::platform_policy(&mut tx)
                .await
                .unwrap()
                .version,
            0
        );
        tx.commit().await.unwrap();
        assert_eq!(payments().await.unwrap(), before);
        let mut tx = db.begin().await.unwrap();
        assert!(apply(&mut tx, &buyer.user_id, slow).await.is_err());
        apply(&mut tx, &seller.user_id, slow).await.unwrap();
        assert!(apply(&mut tx, &seller.user_id, stale).await.is_err());
        assert!(apply(&mut tx, &seller.user_id, slow).await.is_err());
        tx.commit().await.unwrap();
        assert_eq!(payments().await.unwrap(), before);
        assert_eq!(seconds(first).await.unwrap(), 900);
        core::network::step(&db, &[52; 32], second, "authorize", Some(card), Some(2_000))
            .await
            .unwrap();
        assert_eq!(seconds(second).await.unwrap(), 1800);
        let mut tx = db.begin().await.unwrap();
        let paused = plan(&mut tx, &seller.user_id, "pause_estimated")
            .await
            .unwrap();
        apply(
            &mut tx,
            &seller.user_id,
            paused.response["id"].as_str().unwrap(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let third_intent = id(&intent().await.unwrap());
        assert!(matches!(
            core::network::step(
                &db,
                &[52; 32],
                third_intent,
                "authorize",
                Some(card),
                Some(2_000)
            )
            .await,
            Err(core::Error::PreauthorizationDisabled)
        ));
        assert_eq!(seconds(first).await.unwrap(), 900);
        assert_eq!(seconds(second).await.unwrap(), 1800);
        let ordinary = id(&core::network::create(
            &db,
            &[51; 32],
            Uuid::new_v4(),
            pos,
            2_000,
            "Ordinary intent",
            Default::default(),
        )
        .await
        .unwrap());
        core::network::step(
            &db,
            &[52; 32],
            ordinary,
            "authorize",
            Some(card),
            Some(2_000),
        )
        .await
        .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM issuer_authorization_setting_events WHERE bank_id='velora'"
            )
            .fetch_one(&db)
            .await
            .unwrap(),
            2
        );
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
