//! Velora's simulated Fast Pay routing controls. Bank rules cannot enable a
//! route without its deposit license, acquiring license and paired reserves.
use super::{Error,Result,Sqlite,Transaction};
use serde_json::{Value,json};

pub async fn configure_in_tx(
    tx:&mut Transaction<'_,Sqlite>, actor:&str, bank:&str, enabled:bool, version:i64, reason:&str
) -> Result<Value> {
    let reason=reason.trim();
    if bank.is_empty() || bank.len()>100 || version<0 || !(4..=240).contains(&reason.chars().count())
       || reason.chars().any(char::is_control) {return Err(Error::Invalid);}
    let current:Option<i64>=sqlx::query_scalar("SELECT version FROM control_fast_pay_participants WHERE id=?")
        .bind(bank).fetch_optional(&mut **tx).await?;
    if current.ok_or(Error::NotFound)?!=version {return Err(Error::IdempotencyConflict);}
    let next=version.checked_add(1).ok_or(Error::Limit)?;
    if version==0 {
        sqlx::query("INSERT INTO control_fast_pay_bank_policy(bank_id,enabled,version,actor,reason) VALUES(?,?,?,?,?)")
            .bind(bank).bind(enabled).bind(next).bind(actor).bind(reason)
            .execute(&mut **tx).await?;
    }else{
        sqlx::query("UPDATE control_fast_pay_bank_policy SET enabled=?,version=?,actor=?,reason=?,updated_at=unixepoch() WHERE bank_id=?")
            .bind(enabled).bind(next).bind(actor).bind(reason).bind(bank)
            .execute(&mut **tx).await?;
    }
    let eligible:bool=sqlx::query_scalar("SELECT eligible FROM control_fast_pay_participants WHERE id=?")
        .bind(bank).fetch_one(&mut **tx).await?;
    Ok(json!({"id":bank,"enabled":enabled,"version":next,"eligible":eligible}))
}

pub(crate) async fn check_route_in_tx(tx:&mut Transaction<'_,Sqlite>,bank:&str) -> Result<()> {
    let allowed:Option<bool>=sqlx::query_scalar("SELECT eligible FROM control_fast_pay_participants WHERE id=?")
        .bind(bank).fetch_optional(&mut **tx).await?;
    if allowed!=Some(true) {return Err(Error::CardUnavailable);}
    Ok(())
}

mod links;
pub use links::{issue_in_tx, open_intent, public_detail, revoke_in_tx};
pub(crate) use links::check_payment_link_in_tx;
