use super::{action, decode, field, number, text_input, uuid_input};
use crate::{Api, bad, conflict, control_center::Mutation};
use serde_json::{Value,json};
use sqlx::{Sqlite, SqliteConnection, Transaction};
use uuid::Uuid;

const PROJECTION: &str = "
 json_object('id',id,'amount_minor',CAST(amount_minor AS TEXT),'paid_from',paid_from,'paid_until',paid_until,
 'source',CASE WHEN idempotency_key GLOB 'renewal:*' THEN 'scheduled' ELSE 'operator' END,
 'mandate_id',CASE WHEN idempotency_key GLOB 'renewal:*' THEN substr(idempotency_key,9,36) END,
 'refunded_minor',CAST(refunded AS TEXT),'refundable_minor',CAST(refundable AS TEXT),
 'allocation',json(CASE WHEN version IS NOT NULL THEN json_object('version',version,'operations_bps',operations_bps,
 'platform_minor',CAST(platform_minor AS TEXT),'operations_minor',CAST(operations_minor AS TEXT),
 'platform_remaining_minor',CAST(platform_remaining_minor AS TEXT),'operations_remaining_minor',CAST(operations_remaining_minor AS TEXT)) END),
 'refunds',json((SELECT json_group_array(json_object('id',id,'amount_minor',CAST(amount_minor AS TEXT),'created_at',created_at))
  FROM (SELECT id,amount_minor,created_at FROM subscription_installment_refunds r
   WHERE r.charge_id=x.id ORDER BY created_at DESC,id LIMIT 25))),
 'refund_count',(SELECT count(*) FROM subscription_installment_refunds r WHERE r.charge_id=x.id))";
pub(super) async fn charges(
    conn:&mut SqliteConnection,id:&str,before:Option<(i64,String)>,admin:bool,
)->Result<(Vec<Value>,Option<String>,i64),sqlx::Error>{
    let (time,cursor)=before.unwrap_or((i64::MAX,String::new()));
    let mut rows=sqlx::query_scalar::<_,String>(&format!(
        "SELECT {PROJECTION} FROM subscription_installment_overview x
         WHERE subscription_id=? AND paid_from<=? AND (paid_from<? OR id>?) ORDER BY paid_from DESC,id LIMIT 26"
    )).bind(id).bind(time).bind(time).bind(cursor).fetch_all(&mut *conn).await?
      .into_iter().map(decode).collect::<Result<Vec<_>,_>>()?;
    let next=if rows.len()>25 {
        rows.pop();
        rows.last().and_then(|v|v["id"].as_str()).map(str::to_owned)
    }else{None};
    if !admin {
        for row in &mut rows{
            if let Some(fields)=row.as_object_mut(){fields.remove("allocation");fields.remove("mandate_id");}
        }
    }
    let count=sqlx::query_scalar("SELECT count(*) FROM tariff_subscription_charges WHERE subscription_id=?").bind(id).fetch_one(conn).await?;
    Ok((rows,next,count))
}
pub(super) async fn plan(conn:&mut SqliteConnection,id:&str)->Result<Value,sqlx::Error>{
    let found:Option<(i64,i64)>=sqlx::query_as(
        "SELECT version,operations_bps FROM subscription_installment_policies WHERE plan_id=? ORDER BY version DESC LIMIT 1"
    ).bind(id).fetch_optional(conn).await?;
    let (version,bps)=found.unwrap_or((0,0));
    Ok(json!({"version":version,"operations_bps":bps,"platform_bps":10000-bps}))
}
pub(super) fn split_action(policy:&Value)->Value{
    let mut percent=field("operations_bps","Доля операционного фонда Velora (0–10 000 б. п.)","integer");
    percent["default"]=policy["operations_bps"].clone();
    let mut version=field("expected_version","Ожидаемая версия распределения","integer");
    version["default"]=policy["version"].clone();
    action("set-installment-split","Распределить будущие взносы",vec![percent,version])
}
pub(super) fn refund_action()->Value{
    action("refund-installment","Вернуть взнос подписки",vec![
        field("charge_id","ID оплаченного взноса","text"),
        field("amount_minor","Сумма возврата в мин. ед. VLR","text"),
    ])
}
pub(super) async fn set_split(tx:&mut Transaction<'_,Sqlite>,actor:&str,id:&str,body:&Value)->Api<Mutation>{
    let expected=number(body,"expected_version",0,999_999_999)?;
    let bps=number(body,"operations_bps",0,10000)?;
    let before=plan(&mut **tx,id).await?;
    if before["version"]!=expected{
        return Err(conflict("installment_policy_changed"));
    }
    sqlx::query("INSERT INTO subscription_installment_policies(plan_id,version,operations_bps,actor_id,reason)
     VALUES(?,?,?,?,?)").bind(id).bind(expected+1).bind(bps).bind(actor)
     .bind(text_input(body,"reason",4,300)?).execute(&mut **tx).await.map_err(accounting_error)?;
    let after=json!({"version":expected+1,"operations_bps":bps,"platform_bps":10000-bps});
    Ok(Mutation{response:json!({"id":id,"version":expected+1,"basis_points":bps}),
        from_state:Some(before.to_string()),to_state:Some(after.to_string())})
}
pub(super) async fn refund(tx:&mut Transaction<'_,Sqlite>,actor:&str,id:&str,body:&Value,key:Uuid)->Api<Mutation>{
    let charge=uuid_input(body,"charge_id")?;
    let raw=body["amount_minor"].as_str().ok_or_else(||bad("invalid_subscription_data"))?;
    let amount=number(body,"amount_minor",1,1_000_000_000_000)?;
    if raw!=amount.to_string(){return Err(bad("invalid_subscription_data"));}
    let prior:Option<(i64,i64)>=sqlx::query_as(
        "SELECT refunded,refundable FROM subscription_installment_overview WHERE id=? AND subscription_id=?"
    ).bind(&charge).bind(id).fetch_optional(&mut **tx).await?;
    let (already,refundable)=prior.ok_or(super::NOT_FOUND)?;
    if amount>refundable{return Err(conflict("installment_refund_exceeds_available"));}
    let refund_id=Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO subscription_installment_refunds(id,charge_id,actor_id,request_id,amount_minor,cumulative_minor,reason)
     VALUES(?,?,?,?,?,?,?)").bind(&refund_id).bind(&charge).bind(actor).bind(key.to_string())
     .bind(amount).bind(already+amount).bind(text_input(body,"reason",4,300)?)
     .execute(&mut **tx).await.map_err(accounting_error)?;
    let status=if amount==refundable{"refunded"}else{"partially_refunded"};
    let before=json!({"charge_id":charge,"refunded_minor":already.to_string(),"refundable_minor":refundable.to_string()});
    let after=json!({"charge_id":charge,"refund_id":refund_id,"refunded_minor":(already+amount).to_string(),
        "refundable_minor":(refundable-amount).to_string()});
    Ok(Mutation{response:json!({"id":refund_id,"amount_minor":amount.to_string(),"status":status}),
        from_state:Some(before.to_string()),to_state:Some(after.to_string())})
}
fn accounting_error(error:sqlx::Error)->crate::ApiError{
    match error.as_database_error().map(|d|d.message()){
        Some("installment_policy_changed")=>conflict("installment_policy_changed"),
        Some("installment_refund_exceeds_available")=>conflict("installment_refund_exceeds_available"),
        Some("insufficient_installment_funds"|"insufficient funds or ledger limit")=>conflict("insufficient_installment_funds"),
        _=>error.into()
    }
}
