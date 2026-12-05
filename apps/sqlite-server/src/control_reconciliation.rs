use super::{decode, Resource};
use crate::{
    conflict, control_access::ControlActor, control_center::Mutation, string, uuid_field, Api,
    ApiError,
};
use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

pub(super) const CASES: Resource = Resource {
    id:"reconciliation-cases",label:"Расследования сверки",group:"economy",
    columns:&[("discrepancy_id","Расхождение"),("kind","Сверка"),("currency","Валюта"),
      ("live_state_label","Текущее состояние"),("status","Дело"),("created_at","Открыто")],
    select:"SELECT c.id,json_object('id',c.id,'discrepancy_id',c.discrepancy_id,'kind',c.kind,'subject_id',c.subject_id,
      'currency',c.currency,'live_state',v.live_state,'status',v.status,'created_at',c.created_at,
      'live_state_label',CASE WHEN v.live_state='matched' THEN 'Инвариант подтверждён'
        WHEN v.live_state='anchor_missing' THEN 'Нет исходных данных'
        WHEN v.status='resolved' THEN 'Расхождение повторилось' ELSE 'Есть расхождение' END,
      'opened_expected_minor',c.opened_expected_minor,'opened_observed_minor',c.opened_observed_minor,
      'opened_by',c.opened_by,'reason',c.reason,'expected_minor',v.expected_minor,'observed_minor',v.observed_minor,
      'last_outcome',v.last_outcome,'checked_at',v.checked_at,'closed_by',v.closed_by,'closed_at',v.closed_at,
      'close_reason',v.close_reason) AS record
      FROM control_reconciliation_cases c JOIN control_reconciliation_case_current v ON v.id=c.id",
    order:"created_at",
};

pub(super) async fn detail(
    db: &SqlitePool,
    section: &str,
    id: &str,
    record: &mut Value,
    actions: &mut Value,
) -> Result<(), sqlx::Error> {
    match section {
        "reconciliation" => {
            let case_id:Option<String>=sqlx::query_scalar(
                "SELECT id FROM control_reconciliation_case_current WHERE discrepancy_id=? AND status='investigating'")
                .bind(id).fetch_optional(db).await?;
            match case_id {
                Some(case_id) => record["active_case_id"] = json!(case_id),
                None => *actions = json!([{"id":"open-case","label":"Открыть расследование"}]),
            }
        }
        "reconciliation-cases" => {
            let checks:Vec<String>=sqlx::query_scalar(
                "SELECT json_object('id',c.id,'action',c.action,'outcome',c.outcome,'actor',c.actor,'reason',c.reason,
                   'expected_minor',c.expected_minor,'observed_minor',c.observed_minor,'created_at',c.created_at)
                 FROM control_reconciliation_case_checks c WHERE c.case_id=? ORDER BY c.seq DESC LIMIT 50")
                .bind(id).fetch_all(db).await?;
            record["checks"] = json!(checks
                .iter()
                .map(|raw| decode(raw))
                .collect::<Result<Vec<_>, _>>()?);
            let links:Vec<String>=sqlx::query_scalar(
                "SELECT json_object('id',l.proposal_id,'kind',p.kind,'decision',COALESCE(o.decision,'pending'),
                   'actor',l.actor,'created_at',l.created_at,'reason',l.reason,'settlement_id',s.id)
                 FROM control_reconciliation_case_links l JOIN control_adjustment_proposals p ON p.id=l.proposal_id
                 LEFT JOIN control_adjustment_outcomes o ON o.proposal_id=p.id
                 LEFT JOIN settlement_batches s ON s.id=o.id AND s.event_type='control_adjustment'
                 WHERE l.case_id=? ORDER BY l.created_at DESC,l.proposal_id LIMIT 50")
                .bind(id).fetch_all(db).await?;
            record["related_corrections"] = json!(links
                .iter()
                .map(|raw| decode(raw))
                .collect::<Result<Vec<_>, _>>()?);
            if record["status"] == "investigating" {
                let mut options = vec![
                    json!({"id":"recheck","label":"Перепроверить текущие данные"}),
                    json!({"id":"link-correction","label":"Связать с существующей заявкой на корректировку",
                        "fields":[{"key":"proposal_id","label":"UUID связанной финансовой заявки","type":"text","required":true}]}),
                ];
                if record["live_state"] == "matched" && record["last_outcome"] == "matched" {
                    options.insert(
                        0,
                        json!({"id":"close","label":"Закрыть после независимой проверки"}),
                    );
                }
                *actions = json!(options);
            }
        }
        _ => {}
    }
    Ok(())
}

fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "not_found")
}
fn denied() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "forbidden")
}

fn db_error(error: sqlx::Error) -> ApiError {
    match error.as_database_error().map(|e| e.message()) {
        Some("reconciliation discrepancy not present") => {
            conflict("reconciliation_discrepancy_not_present")
        }
        Some("reconciliation case already open") => conflict("reconciliation_case_already_open"),
        Some("reconciliation recheck changed") => conflict("reconciliation_recheck_changed"),
        Some("reconciliation requires independent reviewer and successful latest recheck") => {
            conflict("reconciliation_requires_verified_recheck")
        }
        Some("reconciliation unrelated adjustment") => {
            conflict("reconciliation_unrelated_adjustment")
        }
        _ => error.into(),
    }
}

pub(super) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    let (from, to, response) = match (section, action) {
        ("reconciliation", "open-case") => {
            let case_id = Uuid::new_v4().to_string();
            let reason = string(body, "reason")?;
            let n=sqlx::query("INSERT INTO control_reconciliation_cases(id,discrepancy_id,kind,subject_id,currency,
                opened_expected_minor,opened_observed_minor,opened_by,reason)
                SELECT ?1,m.id,m.kind,m.subject_id,m.currency,m.expected_minor,m.observed_minor,?2,?3
                  FROM control_reconciliation m WHERE m.id=?4")
                .bind(&case_id).bind(&actor.user_id).bind(reason).bind(id)
                .execute(&mut **tx).await.map_err(db_error)?.rows_affected();
            if n == 0 {
                return Err(conflict("reconciliation_discrepancy_not_present"));
            }
            (
                "mismatch",
                "investigating",
                json!({"id":case_id,"discrepancy_id":id,"status":"investigating"}),
            )
        }
        ("reconciliation-cases", "recheck" | "close") => {
            let close = action == "close";
            let (opened_by,live_state,status,last_action,last_outcome,expected,observed):(String,String,String,Option<String>,Option<String>,Option<String>,Option<String>)=
                sqlx::query_as("SELECT opened_by,live_state,status,last_action,last_outcome,expected_minor,observed_minor
                  FROM control_reconciliation_case_current WHERE id=?")
                    .bind(id).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
            if status != "investigating" {
                return Err(conflict("state_changed"));
            }
            if close && opened_by == actor.user_id {
                return Err(denied());
            }
            if close
                && (live_state != "matched"
                    || last_action.as_deref() != Some("recheck")
                    || last_outcome.as_deref() != Some("matched"))
            {
                return Err(conflict("reconciliation_requires_verified_recheck"));
            }
            let check = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO control_reconciliation_case_checks(id,case_id,actor,action,outcome,expected_minor,observed_minor,reason)
                  VALUES(?,?,?,?,?,?,?,?)")
                .bind(&check).bind(id).bind(&actor.user_id).bind(action).bind(&live_state)
                .bind(&expected).bind(&observed).bind(string(body,"reason")?)
                .execute(&mut **tx).await.map_err(db_error)?;
            let target = if close {
                "resolved"
            } else {
                match live_state.as_str() {
                    "matched" => "matched",
                    "anchor_missing" => "anchor_missing",
                    _ => "mismatch",
                }
            };
            (
                "investigating",
                target,
                json!({"id":id,"check_id":check,
              "status":if close {"resolved"}else{"investigating"},"outcome":live_state,
              "expected_minor":expected,"observed_minor":observed}),
            )
        }
        ("reconciliation-cases", "link-correction") => {
            if !actor.allows("financial-operations.read") {
                return Err(denied());
            }
            let proposal = uuid_field(body, "proposal_id")?.to_string();
            let status: String = sqlx::query_scalar(
                "SELECT status FROM control_reconciliation_case_current WHERE id=?",
            )
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(not_found)?;
            if status != "investigating" {
                return Err(conflict("state_changed"));
            }
            let n = sqlx::query(
                "INSERT INTO control_reconciliation_case_links(case_id,proposal_id,actor,reason)
                 VALUES(?,?,?,?) ON CONFLICT(case_id,proposal_id) DO NOTHING",
            )
            .bind(id)
            .bind(&proposal)
            .bind(&actor.user_id)
            .bind(string(body, "reason")?)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?
            .rows_affected();
            if n == 0 {
                return Err(conflict("reconciliation_correction_already_linked"));
            }
            (
                "investigating",
                "linked_evidence",
                json!({"id":id,"proposal_id":proposal,"status":"investigating"}),
            )
        }
        _ => return Ok(None),
    };
    Ok(Some(Mutation {
        response,
        from_state: Some(from.to_owned()),
        to_state: Some(to.to_owned()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn no_discrepancy_means_no_case_on_clean_migrated_database() {
        let path =
            std::env::temp_dir().join(format!("velora-reconcile-{}.sqlite3", Uuid::new_v4()));
        let db = crate::core::open(&path).await.unwrap();
        let data = super::super::list(&db, "reconciliation-cases", "", 1, "")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(data["total"], 0);
        let actor = crate::control_access::test_actor(Uuid::new_v4().to_string());
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let result = mutate(
            &mut tx,
            &actor,
            "reconciliation",
            "bank:velora",
            "open-case",
            &json!({"reason":"Healthy fixture shouldn't produce a case"}),
        )
        .await;
        assert!(matches!(
            result,
            Err(ApiError(
                StatusCode::CONFLICT,
                "reconciliation_discrepancy_not_present"
            ))
        ));
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM control_reconciliation_cases")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, 0);
        tx.rollback().await.unwrap();
        db.close().await;
        let _ = std::fs::remove_file(path);
    }
}
