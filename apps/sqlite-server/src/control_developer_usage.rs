//! Read-only operator view of bounded developer credential endpoint counters.
use serde_json::{Value, json};
use sqlx::SqlitePool;

const SECTION: &str = "api-usage";
const PAGE: i64 = 25;
const SOURCE: &str = "FROM developer_key_usage WHERE bucket_start >= (unixepoch()/3600-167)*3600";
const IDENT: &str = "key_id||':'||bucket_start||':'||endpoint";
const RECORD: &str = "json_object('id',key_id||':'||bucket_start||':'||endpoint,
 'key_id',key_id,'period_start_at',bucket_start,'endpoint',endpoint,'last_seen_at',last_seen_at,
 'success_count',success_count,'scope_denied_count',scope_denied_count)";
const FILTER: &str = "AND instr(lower(key_id||' '||endpoint),lower(?))>0";
fn parse(raw: String) -> Result<Value, sqlx::Error> {
    serde_json::from_str(&raw).map_err(|e| sqlx::Error::Decode(Box::new(e)))
}
pub(crate) fn sections() -> Vec<Value> {
    vec![
        json!({"id":SECTION,"label":"История использования ключей","group":"operations",
        "columns":[{"key":"key_id","label":"ID ключа"},{"key":"endpoint","label":"Метод"},
            {"key":"period_start_at","label":"Начало часа UTC"},{"key":"success_count","label":"Успешные"},
            {"key":"scope_denied_count","label":"Отказы по правам"},{"key":"last_seen_at","label":"Последний запрос"}]}),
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
        "endpoint" => "endpoint ASC,bucket_start DESC,key_id",
        "-endpoint" => "endpoint DESC,bucket_start DESC,key_id",
        "last_seen_at" => "last_seen_at ASC,key_id,endpoint",
        "-last_seen_at" => "last_seen_at DESC,key_id,endpoint",
        "key_id" => "key_id ASC,bucket_start DESC,endpoint",
        "-key_id" => "key_id DESC,bucket_start DESC,endpoint",
        "success_count" => "success_count ASC,bucket_start DESC,key_id,endpoint",
        "-success_count" => "success_count DESC,bucket_start DESC,key_id,endpoint",
        "scope_denied_count" => "scope_denied_count ASC,bucket_start DESC,key_id,endpoint",
        "-scope_denied_count" => "scope_denied_count DESC,bucket_start DESC,key_id,endpoint",
        "period_start_at" => "bucket_start ASC,key_id,endpoint",
        _ => "bucket_start DESC,key_id,endpoint",
    };
    let mut tx = db.begin().await?;
    let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) {SOURCE} {FILTER}"))
        .bind(&q)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query_scalar::<_, String>(&format!(
        "SELECT {RECORD} {SOURCE} {FILTER} ORDER BY {order} LIMIT ? OFFSET ?",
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
    let raw: Option<String> =
        sqlx::query_scalar(&format!("SELECT {RECORD} {SOURCE} AND ({IDENT})=?"))
            .bind(id)
            .fetch_optional(db)
            .await?;
    raw.map(|raw| parse(raw).map(|record| json!({"record":record,"actions":[]})))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core;
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    #[tokio::test]
    async fn measured_scoped_calls_have_no_payload_and_keep_bounded_history() {
        let dir = std::env::temp_dir().join(format!("velora-dev-usage-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let db = core::open(&dir.join("test.sqlite")).await.unwrap();
        let r = core::auth::register_user(&db, "api_usage_staff", "never-a-real-password".into())
            .await
            .unwrap();
        let session = Sha256::digest(r["token"].as_str().unwrap().as_bytes());
        let issued = core::auth::developer_issue(
            &db,
            session.as_slice(),
            None,
            "Synthetic",
            "accounts:read",
            None,
        )
        .await
        .unwrap();
        let key = issued["key"].as_str().unwrap();
        let kid = issued["id"].as_str().unwrap();
        core::auth::developer_read(&db, key, "accounts:read")
            .await
            .unwrap();
        core::auth::developer_read(&db, key, "accounts:read")
            .await
            .unwrap();
        assert!(matches!(
            core::auth::developer_read(&db, key, "history:read").await,
            Err(core::Error::ScopeDenied)
        ));
        assert!(matches!(
            core::auth::developer_read(&db, &format!("vdev_{}", "0".repeat(64)), "accounts:read")
                .await,
            Err(core::Error::Unauthorized)
        ));
        let total: (i64, i64) = sqlx::query_as(
            "SELECT success_7d,scope_denied_7d FROM control_developer_key_usage_7d WHERE key_id=?",
        )
        .bind(kid)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(total, (2, 1));
        sqlx::query("INSERT INTO developer_key_usage VALUES(?,(unixepoch()/3600-168)*3600,'accounts',1,0,(unixepoch()/3600-168)*3600)")
            .bind(kid).execute(&db).await.unwrap();
        assert_eq!(
            list(&db, SECTION, kid, 1, "").await.unwrap().unwrap()["total"],
            2
        );
        let all = list(&db, SECTION, kid, 1, "endpoint")
            .await
            .unwrap()
            .unwrap();
        let row = all["rows"][0]["id"].as_str().unwrap();
        let item = detail(&db, SECTION, row).await.unwrap().unwrap();
        assert_eq!(item["record"]["success_count"], 2);
        assert!(item["record"].get("body").is_none());
        assert!(!all.to_string().contains(key));
        core::auth::developer_revoke(&db, session.as_slice(), Uuid::parse_str(kid).unwrap())
            .await
            .unwrap();
        assert!(matches!(
            core::auth::developer_read(&db, key, "accounts:read").await,
            Err(core::Error::Unauthorized)
        ));
        let total: (i64, i64) = sqlx::query_as(
            "SELECT success_7d,scope_denied_7d FROM control_developer_key_usage_7d WHERE key_id=?",
        )
        .bind(kid)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(total, (2, 1));
        sqlx::query("DELETE FROM developer_keys WHERE id=?")
            .bind(kid)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            list(&db, SECTION, kid, 1, "").await.unwrap().unwrap()["total"],
            0
        );
        db.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
