//! Mailbox-bound invitations: normal email registration remains the only onboarding path.
use super::{Api, ApiError, bad, conflict, core};
use crate::{control_access::ControlActor, control_center::Mutation};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

const PAGE: i64 = 25;
const SECTION: &str = "user-invitations";
const FROM: &str = "FROM control_user_invitations";
const STATUS: &str =
    "CASE WHEN status='pending' AND expires_at<=unixepoch() THEN 'expired' ELSE status END";
const FILTER: &str = "WHERE instr(lower(email_label||' '||id||' '||CASE WHEN expires_at<=unixepoch() AND status='pending' THEN 'expired' ELSE status END),lower(?))>0";
fn projection() -> String {
    format!(
        "json_object('id',id,'email_label',email_label,'status',{STATUS},
     'created_at',created_at,'expires_at',expires_at,'completed_at',completed_at,
     'created_by',created_by,'accepted_user_id',accepted_user_id)"
    )
}
fn parse(raw: String) -> Result<Value, sqlx::Error> {
    serde_json::from_str(&raw).map_err(|e| sqlx::Error::Decode(Box::new(e)))
}
fn expire_action() -> Value {
    json!({"id":"expire","label":"Отозвать приглашение"})
}
pub(crate) fn sections() -> Vec<Value> {
    vec![
        json!({"id":SECTION,"label":"Приглашения пользователей","group":"Участники",
        "columns":[{"key":"email_label","label":"Адрес (скрыт)"},{"key":"status","label":"Статус"},
            {"key":"created_at","label":"Создано"},{"key":"expires_at","label":"Действует до"}],
        "actions":[{"id":"create","label":"Создать приглашение","fields":[
            {"key":"email","label":"Email получателя","type":"email","required":true},
            {"key":"ttl_hours","label":"Срок действия","type":"select","required":true,"default":"24",
                "options":[{"value":"1","label":"1 час"},{"value":"24","label":"24 часа"},
                    {"value":"72","label":"3 дня"}]}]}]}),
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
        "email_label" => "email_label,id",
        "-email_label" => "email_label DESC,id DESC",
        "created_at" => "created_at,id",
        "expires_at" => "expires_at,id",
        "-expires_at" => "expires_at DESC,id DESC",
        "status" => {
            return list_sorted_status(db, &q, page, offset, false)
                .await
                .map(Some);
        }
        "-status" => {
            return list_sorted_status(db, &q, page, offset, true)
                .await
                .map(Some);
        }
        _ => "created_at DESC,id DESC",
    };
    Ok(Some(run_list(db, &q, page, offset, order).await?))
}
async fn list_sorted_status(
    db: &SqlitePool,
    q: &str,
    page: u32,
    offset: i64,
    descending: bool,
) -> Result<Value, sqlx::Error> {
    let order = if descending {
        format!("{STATUS} DESC,id DESC")
    } else {
        format!("{STATUS},id")
    };
    run_list(db, q, page, offset, &order).await
}
async fn run_list(
    db: &SqlitePool,
    q: &str,
    page: u32,
    offset: i64,
    order: &str,
) -> Result<Value, sqlx::Error> {
    let mut tx = db.begin().await?;
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {FROM} {FILTER}"))
        .bind(q)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query_scalar::<_, String>(&format!(
        "SELECT {} {FROM} {FILTER} ORDER BY {order} LIMIT ? OFFSET ?",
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
    Ok(json!({"rows":rows,"total":total,"page":page,"page_size":PAGE}))
}
pub(crate) async fn detail(
    db: &SqlitePool,
    section: &str,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    if section != SECTION {
        return Ok(None);
    }
    let raw: Option<String> =
        sqlx::query_scalar(&format!("SELECT {} {FROM} WHERE id=?", projection()))
            .bind(id)
            .fetch_optional(db)
            .await?;
    raw.map(|raw| {
        let record = parse(raw)?;
        let actions = if record["status"] == "pending" {
            vec![expire_action()]
        } else {
            vec![]
        };
        Ok(json!({"record":record,"actions":actions}))
    })
    .transpose()
}

fn label(email: &str) -> String {
    let (local, domain) = email.split_once('@').expect("normalized email");
    format!(
        "{}***@{domain}",
        local.chars().next().expect("nonempty local part")
    )
}
fn ttl_hours(body: &Value) -> Api<i64> {
    let value = body.get("ttl_hours");
    match value {
        None => Ok(24),
        Some(value) => value
            .as_i64()
            .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
            .filter(|value| matches!(*value, 1 | 24 | 72))
            .ok_or_else(|| bad("invalid_invitation_ttl")),
    }
}

pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if section != SECTION || !matches!(action, "create" | "expire") {
        return Ok(None);
    }
    if !actor.allows(&format!("{SECTION}.{action}")) {
        return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
    }
    if action == "create" {
        if id != "new" {
            return Err(bad("invalid_invitation_action"));
        }
        let email = body
            .get("email")
            .and_then(Value::as_str)
            .and_then(core::email_auth::normalize_email)
            .ok_or_else(|| bad("invalid_invitation_email"))?;
        let ttl = ttl_hours(body)? * 3600;
        let hash = core::email_auth::invitation_email_hash(&email)
            .ok_or_else(|| bad("invalid_invitation_email"))?;
        let (personal, total): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER(WHERE created_by=?),count(*) FROM control_user_invitations
             WHERE created_at>unixepoch()-3600",
        )
        .bind(&actor.user_id)
        .fetch_one(&mut **tx)
        .await?;
        if personal >= 10 || total >= 100 {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "invitation_rate_limited",
            ));
        }
        let exists: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email=?)")
            .bind(&email)
            .fetch_one(&mut **tx)
            .await?;
        if exists != 0 {
            return Err(conflict("invitation_unavailable"));
        }
        // Materialize an expired invitation for this mailbox so it cannot block a new cycle.
        sqlx::query(
            "UPDATE control_user_invitations SET status='expired',completed_at=expires_at
            WHERE email_hash=? AND status='pending' AND expires_at<=unixepoch()",
        )
        .bind(&hash)
        .execute(&mut **tx)
        .await?;
        let new_id = Uuid::new_v4().to_string();
        let expires_at: Option<i64> = sqlx::query_scalar(
            "INSERT INTO control_user_invitations(id,email_hash,email_label,created_by,expires_at)
             VALUES(?,?,?,?,unixepoch()+?) ON CONFLICT(email_hash) WHERE status='pending'
             DO NOTHING RETURNING expires_at",
        )
        .bind(&new_id)
        .bind(&hash)
        .bind(label(&email))
        .bind(&actor.user_id)
        .bind(ttl)
        .fetch_optional(&mut **tx)
        .await?;
        let expires_at = expires_at.ok_or_else(|| conflict("invitation_unavailable"))?;
        return Ok(Some(Mutation {
            response: json!({"id":new_id,"status":"pending","expires_at":expires_at}),
            from_state: None,
            to_state: Some("pending".into()),
        }));
    }
    let id = Uuid::parse_str(id)
        .map_err(|_| bad("invalid_invitation_id"))?
        .to_string();
    let n = sqlx::query(
        "UPDATE control_user_invitations SET status='expired',completed_at=unixepoch()
        WHERE id=? AND status='pending' AND expires_at>unixepoch()",
    )
    .bind(&id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(conflict("invitation_no_longer_pending"));
    }
    Ok(Some(Mutation {
        response: json!({"id":id,"status":"expired"}),
        from_state: Some("pending".into()),
        to_state: Some("expired".into()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn invite_management_is_persisted_without_a_secret_or_raw_address() {
        let dir = std::env::temp_dir().join(format!("velora-invite-api-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let db = core::open(&dir.join("test.sqlite")).await.unwrap();
        let actor = crate::control_access::test_actor(Uuid::new_v4().to_string());
        let email = "invitee@example.test";
        let body = json!({"email":email,"ttl_hours":"1"});
        let mut tx = db.begin().await.unwrap();
        let result = mutate(&mut tx, &actor, SECTION, "new", "create", &body)
            .await
            .unwrap()
            .unwrap();
        let id = result.response["id"].as_str().unwrap();
        assert!(result.response.get("proof").is_none());
        assert!(!result.response.to_string().contains(email));
        tx.commit().await.unwrap();
        let d = detail(&db, SECTION, id).await.unwrap().unwrap();
        assert_eq!(d["record"]["email_label"], "i***@example.test");
        assert_eq!(d["actions"][0]["id"], "expire");
        assert_eq!(
            list(&db, SECTION, "pending", 1, "status")
                .await
                .unwrap()
                .unwrap()["total"],
            1
        );
        let mut tx = db.begin().await.unwrap();
        assert!(
            mutate(&mut tx, &actor, SECTION, "new", "create", &body)
                .await
                .is_err()
        );
        tx.rollback().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        mutate(&mut tx, &actor, SECTION, id, "expire", &json!({}))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            detail(&db, SECTION, id).await.unwrap().unwrap()["actions"],
            json!([])
        );
        drop(result);
        db.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bounded_invites_no_token_and_masked_label() {
        assert_eq!(label("alice@example.test"), "a***@example.test");
        assert_eq!(ttl_hours(&json!({"ttl_hours":"1"})).unwrap(), 1);
        assert!(ttl_hours(&json!({"ttl_hours":"-1"})).is_err());
        assert!(ttl_hours(&json!({"ttl_hours":"73"})).is_err());
    }
}
