//! Currency-specific simulated merchant tariffs; persisted authorization fee snapshots.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method { Card, FastPay }
impl Method {
 pub(crate) fn as_str(self) -> &'static str { match self { Self::Card => "card", Self::FastPay => "fast_pay" } }
}
pub(crate) async fn authorization_fee(tx:&mut Transaction<'_,Sqlite>,payment:&str,method:Method,amount:i64)->Result<(i64,i64)>{
    let bps:i64=sqlx::query_scalar("SELECT CASE WHEN ?='card' THEN card_bps ELSE fast_bps END FROM payment_tariff_rates WHERE id=?")
        .bind(method.as_str()).bind(payment).fetch_optional(&mut **tx).await?.ok_or(Error::TariffChanged)?;
    let fee=amount.checked_mul(bps).and_then(|n|n.checked_add(5000)).ok_or(Error::Invalid)?/10000;
    Ok((bps,fee))
}
