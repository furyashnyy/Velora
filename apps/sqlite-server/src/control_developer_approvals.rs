//! Staff can approve a bounded scope, but cannot create or retrieve the actual key.
use super::{Api, ApiError, bad, conflict};
use crate::{control_access::ControlActor, control_center::Mutation};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

const SECTION: &str = "api-key-approvals";
const PAGE: i64 = 25;
const TTL: i64 = 86400;
const SOURCE: &str = "FROM developer_key_approvals";
const STATUS: &str =
    "CASE WHEN status='pending' AND expires_at<=unixepoch() THEN 'expired' ELSE status END";
const FILTER: &str = "WHERE instr(lower(user_id||' '||scope||' '||CASE WHEN status='pending' AND expires_at<=unixepoch() THEN 'expired' ELSE status END),lower(?))>0";
fn projection() -> String {
    format!(
        "json_object('id',id,'user_id',user_id,'approved_by',approved_by,
     'scope',scope,'status',{STATUS},'created_at',created_at,'expires_at',expires_at,
     'finished_at',finished_at,'redeemed_key_id',redeemed_key_id)"
    )
}
fn parse(raw: String) -> Result<Value, sqlx::Error> {
    serde_json::from_str(&raw).map_err(|e| sqlx::Error::Decode(Box::new(e)))
}
pub(crate) fn sections() -> Vec<Value> {
    vec![
        json!({"id":SECTION,"label":"Одобрения выпуска API-ключей","group":"operations",
        "columns":[{"key":"user_id","label":"ID держателя"},{"key":"scope","label":"Разрешение"},
            {"key":"status","label":"Статус"},{"key":"created_at","label":"Одобрено"},{"key":"expires_at","label":"Действует до"}],
        "actions":[{"id":"create","label":"Одобрить выпуск","fields":[
            {"key":"user_id","label":"ID пользователя","type":"text","required":true},
            {"key":"scope","label":"Доступ только на чтение","type":"select","required":true,
                "options":[{"value":"accounts:read","label":"Остатки своих счетов"},
                    {"value":"history:read","label":"История своих операций"}]}]}]}),
    ]
}
pub(crate) async fn list(
    db: &SqlitePool,
    section: &str,
    q: &str,
    page: u32,
    sort: &str,
) -> Result<Option<Value>, sqlx::Error> {
    if section != SECTION {
        return Ok(None);
    }
    let page = page.max(1);
    let offset = (i64::from(page) - 1) * PAGE;
    let q: String = q.trim().chars().take(100).collect();
    let order = match sort {
        "user_id" => "user_id ASC,created_at DESC,id",
        "-user_id" => "user_id DESC,created_at DESC,id",
        "scope" => "scope ASC,created_at DESC,id",
        "-scope" => "scope DESC,created_at DESC,id",
        "expires_at" => "expires_at ASC,id",
        "-expires_at" => "expires_at DESC,id",
        "created_at" => "created_at ASC,id",
        _ => "created_at DESC,id",
    };
    let mut tx = db.begin().await?;
    let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) {SOURCE} {FILTER}"))
        .bind(&q)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query_scalar::<_, String>(&format!(
        "SELECT {} {SOURCE} {FILTER} ORDER BY {order} LIMIT ? OFFSET ?",
        projection()
    ))
    .bind(q)
    .bind(PAGE)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(parse)
    .collect::<Result<Vec<_>, _>>()?;
    tx.commit().await?;
    Ok(Some(
        json!({"rows":rows,"total":count,"page":page,"page_size":PAGE}),
    ))
}
pub(crate) async fn detail(
    db: &SqlitePool,
    section: &str,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    if section != SECTION {
        return Ok(None);
    }
    let record: Option<String> =
        sqlx::query_scalar(&format!("SELECT {} {SOURCE} WHERE id=?", projection()))
            .bind(id)
            .fetch_optional(db)
            .await?;
    record
        .map(|r| {
            let record = parse(r)?;
            let actions = if record["status"] == "pending" {
                vec![json!({"id":"revoke","label":"Отозвать одобрение"})]
            } else {
                vec![]
            };
            Ok(json!({"record":record,"actions":actions}))
        })
        .transpose()
}
pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if section != SECTION || !matches!(action, "create" | "revoke") {
        return Ok(None);
    }
    if !actor.allows(&format!("{SECTION}.{action}")) {
        return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
    }
    if action == "create" {
        if id != "new" {
            return Err(bad("invalid_approval_action"));
        }
        let user_id = body
            .get("user_id")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| bad("invalid_user_id"))?
            .to_string();
        let scope = body
            .get("scope")
            .and_then(Value::as_str)
            .filter(|s| matches!(*s, "accounts:read" | "history:read"))
            .ok_or_else(|| bad("invalid_developer_scope"))?;
        if user_id == actor.user_id {
            return Err(bad("approval_self_not_allowed"));
        }
        let recent: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM developer_key_approvals
            WHERE approved_by=? AND created_at>=unixepoch()-3600",
        )
        .bind(&actor.user_id)
        .fetch_one(&mut **tx)
        .await?;
        if recent >= 10 {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "approval_rate_limited",
            ));
        }
        let eligible: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM users u JOIN mfa_factors f ON f.user_id=u.id
            WHERE u.id=? AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
            AND u.telegram_only=0 AND u.email IS NOT NULL AND u.email_verified=1
            AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id))",
        )
        .bind(&user_id)
        .fetch_one(&mut **tx)
        .await?;
        if eligible != 1 {
            return Err(conflict("approval_target_not_eligible"));
        }
        sqlx::query(
            "UPDATE developer_key_approvals SET status='expired',finished_at=expires_at
            WHERE user_id=? AND scope=? AND status='pending' AND expires_at<=unixepoch()",
        )
        .bind(&user_id)
        .bind(scope)
        .execute(&mut **tx)
        .await?;
        let approval_id = Uuid::new_v4().to_string();
        let expiry: Option<i64> = sqlx::query_scalar(
            "INSERT INTO developer_key_approvals(id,user_id,approved_by,scope,expires_at)
            VALUES(?,?,?,?,unixepoch()+?) ON CONFLICT(user_id,scope) WHERE status='pending'
            DO NOTHING RETURNING expires_at",
        )
        .bind(&approval_id)
        .bind(&user_id)
        .bind(&actor.user_id)
        .bind(scope)
        .bind(TTL)
        .fetch_optional(&mut **tx)
        .await?;
        let expiry = expiry.ok_or_else(|| conflict("approval_already_pending"))?;
        return Ok(Some(Mutation {
            response: json!({"id":approval_id,"status":"pending","expires_at":expiry}),
            from_state: None,
            to_state: Some("pending".into()),
        }));
    }
    let id = Uuid::parse_str(id)
        .map_err(|_| bad("invalid_approval_id"))?
        .to_string();
    let changed = sqlx::query(
        "UPDATE developer_key_approvals SET status='revoked',finished_at=unixepoch()
        WHERE id=? AND status='pending' AND expires_at>unixepoch()",
    )
    .bind(&id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(conflict("approval_no_longer_pending"));
    }
    Ok(Some(Mutation {
        response: json!({"id":id,"status":"revoked"}),
        from_state: Some("pending".into()),
        to_state: Some("revoked".into()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{control_access::test_actor, core};

    #[tokio::test]
    async fn approval_and_revocation_are_metadata_only() {
        let dir =
            std::env::temp_dir().join(format!("velora-developer-approval-api-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let db = core::open(&dir.join("test.sqlite")).await.unwrap();
        core::auth::register_user(&db, "eligible_user", "not-a-live-password".into())
            .await
            .unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM users WHERE username='eligible_user'")
            .fetch_one(&db)
            .await
            .unwrap();
        let body = json!({"user_id":id,"scope":"accounts:read"});
        let actor = test_actor(Uuid::new_v4().to_string());
        let mut tx = db.begin().await.unwrap();
        assert!(
            mutate(&mut tx, &actor, SECTION, "new", "create", &body)
                .await
                .is_err()
        );
        tx.rollback().await.unwrap();
        sqlx::query("UPDATE users SET email='synthetic@example.test',email_verified=1 WHERE id=?")
            .bind(&id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO mfa_factors(user_id,id,sealed,last_counter) VALUES(?,?,zeroblob(48),0)",
        )
        .bind(&id)
        .bind(Uuid::new_v4().to_string())
        .execute(&db)
        .await
        .unwrap();
        let mut tx = db.begin().await.unwrap();
        let approval = mutate(&mut tx, &actor, SECTION, "new", "create", &body)
            .await
            .unwrap()
            .unwrap();
        assert!(approval.response.get("key").is_none());
        let approval_id = approval.response["id"].as_str().unwrap();
        let key_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM developer_keys WHERE user_id=?")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(key_count, 0);
        tx.commit().await.unwrap();
        let row = detail(&db, SECTION, approval_id).await.unwrap().unwrap();
        assert_eq!(row["record"]["status"], "pending");
        assert_eq!(row["actions"][0]["id"], "revoke");
        assert_eq!(
            list(&db, SECTION, &id, 1, "").await.unwrap().unwrap()["total"],
            1
        );
        let mut tx = db.begin().await.unwrap();
        mutate(&mut tx, &actor, SECTION, approval_id, "revoke", &json!({}))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            detail(&db, SECTION, approval_id).await.unwrap().unwrap()["record"]["status"],
            "revoked"
        );
        db.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
