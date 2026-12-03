//! Currency-specific simulated merchant tariffs; persisted authorization fee snapshots.
use super::*;
use serde_json::{Value,json};
const PUBLIC_ROW: &str = "json_object('currency',currency,'qr_free_minor',CAST(qr_free_minor AS TEXT),'qr_one_minor',CAST(qr_one_minor AS TEXT),'qr_two_minor',CAST(qr_two_minor AS TEXT),'card_bps',card_bps,'version',version)";
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method { Card, FastPay }
impl Method {
 pub(crate) fn as_str(self) -> &'static str { match self { Self::Card => "card", Self::FastPay => "fast_pay" } }
}
pub async fn tariffs(pool:&SqlitePool)->Result<Value>{
    let sql=format!("SELECT json_object('items',json(COALESCE((SELECT json_group_array({PUBLIC_ROW}) FROM (SELECT * FROM payment_tariffs ORDER BY currency)),'[]')),'currencies',json(COALESCE((SELECT json_group_array(json_object('code',code,'name',name)) FROM (SELECT code,name FROM currencies ORDER BY code)),'[]')))");
    let raw:String=sqlx::query_scalar(&sql).fetch_one(pool).await?;
    serde_json::from_str(&raw).map_err(|_|Error::Invalid)
}
pub struct TariffEdit { pub free:i64, pub one:i64, pub two:i64, pub card_bps:i64, pub expected_version:i64 }
pub async fn set_tariff(pool:&SqlitePool,owner_telegram_id:i64,currency:&str,edit:TariffEdit)->Result<Value>{
    let TariffEdit{free,one,two,card_bps,expected_version}=edit;
    if owner_telegram_id<=0||currency.len()>16||!currency.starts_with("SIM:")
        ||free<0||free>=one||one>=two||two>1_000_000_000_000||!(200..=400).contains(&card_bps)
        ||!(0..999_999_999).contains(&expected_version){return Err(Error::Invalid);}
    let mut tx=writer(pool).await?;
    if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM currencies WHERE code=?)").bind(currency).fetch_one(&mut *tx).await?{return Err(Error::NotFound);}
    let sql=format!("SELECT version,{PUBLIC_ROW} FROM payment_tariffs WHERE currency=?");
    let existing:Option<(i64,String)>=sqlx::query_as(&sql).bind(currency).fetch_optional(&mut *tx).await?;
    let version=existing.as_ref().map(|(v,_)|*v).unwrap_or(0);
    if expected_version!=version{return Err(Error::TariffChanged);}
    let after=json!({"currency":currency,"qr_free_minor":free.to_string(),"qr_one_minor":one.to_string(),"qr_two_minor":two.to_string(),
        "card_bps":card_bps,"version":version+1});
    sqlx::query("INSERT INTO payment_tariffs(currency,qr_free_minor,qr_one_minor,qr_two_minor,card_bps,version) VALUES(?,?,?,?,?,?) ON CONFLICT(currency) DO UPDATE SET qr_free_minor=excluded.qr_free_minor,qr_one_minor=excluded.qr_one_minor,qr_two_minor=excluded.qr_two_minor,card_bps=excluded.card_bps,version=excluded.version")
        .bind(currency).bind(free).bind(one).bind(two).bind(card_bps).bind(version+1).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO payment_tariff_audit(id,owner_telegram_id,currency,before_json,after_json) VALUES(?,?,?,?,?)")
        .bind(id()).bind(owner_telegram_id).bind(currency).bind(existing.map(|(_,v)|v)).bind(after.to_string()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(after)
}
pub(crate) async fn authorization_fee(tx:&mut Transaction<'_,Sqlite>,payment:&str,method:Method,amount:i64)->Result<(i64,i64)>{
    let bps:i64=sqlx::query_scalar("SELECT CASE WHEN ?='card' THEN card_bps ELSE fast_bps END FROM payment_tariff_rates WHERE id=?")
        .bind(method.as_str()).bind(payment).fetch_optional(&mut **tx).await?.ok_or(Error::TariffChanged)?;
    let fee=amount.checked_mul(bps).and_then(|n|n.checked_add(5000)).ok_or(Error::Invalid)?/10000;
    Ok((bps,fee))
}
