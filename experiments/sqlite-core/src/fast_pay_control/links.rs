use super::{Error,Result,Sqlite,Transaction,Value,json};
use crate::{id,network,personal,writer};
use sqlx::SqlitePool;
use uuid::Uuid;

const SQL_DETAIL: &str =
    "SELECT json_object('id',id,'terminal_id',terminal_id,'merchant',merchant,'terminal',terminal,
        'description',description,'currency',currency,'amount_minor',amount_minor,
        'expires_at',expires_at,'status',status,'public_path',public_path,'qr_path',qr_path)
     FROM control_fast_pay_links WHERE id=?";

async fn detail_in_tx(tx:&mut Transaction<'_,Sqlite>,link:&str) -> Result<Value> {
    let raw:Option<String>=sqlx::query_scalar(SQL_DETAIL).bind(link).fetch_optional(&mut **tx).await?;
    serde_json::from_str(&raw.ok_or(Error::NotFound)?).map_err(|_|Error::Invalid)
}

pub async fn issue_in_tx(
    tx:&mut Transaction<'_,Sqlite>,actor:&str,terminal:Uuid,amount:i64,lifetime_seconds:i64,
    description:&str,key:Uuid
) -> Result<Value> {
    let description=description.trim();
    if !(1..=1_000_000_000_000).contains(&amount) || !(60..=2_678_400).contains(&lifetime_seconds)
       || !(1..=120).contains(&description.chars().count()) || description.chars().any(char::is_control)
       || key.is_nil() {return Err(Error::Invalid);}
    let terminal=terminal.to_string();
    let key=key.to_string();
    let prior:Option<(String,String,i64,i64,String)>=sqlx::query_as(
        "SELECT id,terminal_id,amount,expires_at-created_at,description FROM control_fast_pay_links_store WHERE actor=? AND create_idem=?",
    ).bind(actor).bind(&key).fetch_optional(&mut **tx).await?;
    if let Some((id,t,n,ttl,desc))=prior {
        if t!=terminal || n!=amount || ttl!=lifetime_seconds || desc!=description {return Err(Error::IdempotencyConflict);}
        let mut v=detail_in_tx(tx,&id).await?;
        v["replayed"]=json!(true);
        return Ok(v);
    }
    let owner:Option<bool>=sqlx::query_scalar(
        "SELECT u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
           AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
         FROM payment_terminals t JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id
         JOIN users u ON u.id=c.founder WHERE t.id=?",
    ).bind(&terminal).fetch_optional(&mut **tx).await?;
    if owner!=Some(true) {return Err(Error::NotFound);}
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM control_fast_pay_links WHERE terminal_id=? AND status='active'")
        .bind(&terminal).fetch_one(&mut **tx).await?;
    if count>=25 {return Err(Error::Limit);}
    let id=id();
    sqlx::query("INSERT INTO control_fast_pay_links_store(id,terminal_id,actor,create_idem,amount,description,expires_at)
                 VALUES(?,?,?,?,?,?,unixepoch()+?)")
        .bind(&id).bind(&terminal).bind(actor).bind(&key).bind(amount).bind(description).bind(lifetime_seconds)
        .execute(&mut **tx).await?;
    let mut v=detail_in_tx(tx,&id).await?;
    v["replayed"]=json!(false);
    Ok(v)
}

pub async fn revoke_in_tx(tx:&mut Transaction<'_,Sqlite>,actor:&str,link:Uuid) -> Result<Value> {
    let link=link.to_string();
    detail_in_tx(tx,&link).await?;
    let n=sqlx::query("INSERT INTO control_fast_pay_link_revocations(link_id,actor) VALUES(?,?) ON CONFLICT(link_id) DO NOTHING")
        .bind(&link).bind(actor).execute(&mut **tx).await?.rows_affected();
    Ok(json!({"id":link,"status":"revoked","replayed":n==0}))
}

pub async fn public_detail(pool:&SqlitePool,link:Uuid) -> Result<Value> {
    let mut tx=pool.begin().await?;
    let v=detail_in_tx(&mut tx,&link.to_string()).await?;
    tx.commit().await?;
    if v["status"]!="active" {return Err(Error::NotFound);}
    Ok(v)
}

/// A browser/webview must authorize normally after opening a priced intent.
pub async fn open_intent(pool:&SqlitePool,token:&[u8],link:Uuid,key:Uuid) -> Result<Value> {
    if key.is_nil() {return Err(Error::Invalid);}
    let mut tx=writer(pool).await?;
    let payer=personal::actor(&mut tx,token).await?;
    let link=link.to_string();
    let key=key.to_string();
    let prior:Option<String>=sqlx::query_scalar(
        "SELECT payment_id FROM control_fast_pay_link_requests WHERE link_id=? AND payer=? AND idem=?",
    ).bind(&link).bind(&payer).bind(&key).fetch_optional(&mut *tx).await?;
    if let Some(id)=prior {
        tx.commit().await?;
        return Ok(json!({"id":id,"replayed":true}));
    }
    let (terminal,amount,description,owner):(String,i64,String,String)=sqlx::query_as(
        "SELECT l.terminal_id,s.amount,l.description,c.founder FROM control_fast_pay_links l
         JOIN control_fast_pay_links_store s ON s.id=l.id JOIN payment_terminals t ON t.id=l.terminal_id
         JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id
         WHERE l.id=? AND l.status='active'",
    ).bind(&link).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
    if payer==owner {return Err(Error::ScopeDenied);}
    let previous:Option<String>=sqlx::query_scalar(
        "SELECT i.payment_id FROM control_fast_pay_link_intents i JOIN payment_intents p ON p.id=i.payment_id
         WHERE i.link_id=? AND i.payer=? AND p.status IN ('pending','authorized')
         AND COALESCE(p.hold_expires_at,p.expires_at)>unixepoch()
         ORDER BY i.created_at DESC,i.payment_id LIMIT 1",
    ).bind(&link).bind(&payer).fetch_optional(&mut *tx).await?;
    let replayed=previous.is_some();
    let payment=if let Some(id)=previous {id} else {
        let v=network::create_in_tx(&mut tx,&owner,Uuid::new_v4(),&terminal,amount,&description,Default::default()).await?;
        let id=v["id"].as_str().ok_or(Error::Invalid)?.to_string();
        sqlx::query("INSERT INTO control_fast_pay_link_intents(payment_id,link_id,payer) VALUES(?,?,?)")
            .bind(&id).bind(&link).bind(&payer).execute(&mut *tx).await?;
        id
    };
    sqlx::query("INSERT INTO control_fast_pay_link_requests(link_id,payer,idem,payment_id) VALUES(?,?,?,?)")
        .bind(link).bind(payer).bind(key).bind(&payment).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"id":payment,"replayed":replayed}))
}

pub(crate) async fn check_payment_link_in_tx(tx:&mut Transaction<'_,Sqlite>,payment:&str,payer:&str) -> Result<()> {
    let state:Option<(String,String)>=sqlx::query_as(
        "SELECT i.payer,l.status FROM control_fast_pay_link_intents i JOIN control_fast_pay_links l ON l.id=i.link_id
         WHERE i.payment_id=?",
    ).bind(payment).fetch_optional(&mut **tx).await?;
    if let Some((owner,status))=state {
        if owner!=payer||status!="active" {return Err(Error::NotFound);}
    }
    Ok(())
}
