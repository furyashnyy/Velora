//! Port of personal planning and payment drafts. No financial writes.
use super::*;
use serde_json::{Value,json};

pub(crate) async fn actor(tx:&mut Transaction<'_,Sqlite>, token:&[u8])->Result<String>{
    if token.len()!=32{return Err(Error::Unauthorized);}
    sqlx::query_scalar("SELECT s.user_id FROM sessions s JOIN users u ON u.id=s.user_id
         WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL
           AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=s.user_id)").bind(token).fetch_optional(&mut **tx).await?.ok_or(Error::Unauthorized)
}
fn label(s:&str, max:usize, empty:bool)->Result<&str>{
    if s.chars().count()>max || s.chars().any(char::is_control) || (!empty && s.trim().is_empty()){return Err(Error::Invalid);}
    Ok(s.trim())
}
fn amount(n:i64)->Result<i64>{if !(1..=1_000_000_000_000).contains(&n){Err(Error::Invalid)}else{Ok(n)}}
fn db_error(e:sqlx::Error)->Error{
    if let sqlx::Error::Database(ref d)=e{
        let msg=d.message();
        if msg=="planning_limit"||msg=="workspace_limit" {return Error::Limit;}
        if msg=="recipient_unavailable"{return Error::RecipientUnavailable;}
        if msg=="planning_not_found"{return Error::NotFound;}
        if msg=="planning_invalid"||msg=="workspace_invalid"{return Error::Invalid;}
        if d.is_unique_violation(){return Error::Duplicate;}
    } Error::Db(e)
}
async fn owned_posting(tx:&mut Transaction<'_,Sqlite>,u:&str,j:&str,a:&str)->Result<()> {
    let n:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM owned_postings WHERE user_id=? AND journal_id=? AND account_id=?)").bind(u).bind(j).bind(a).fetch_one(&mut **tx).await?;
    if n==0{Err(Error::NotFound)}else{Ok(())}
}
pub async fn budget_set(pool:&SqlitePool,token:&[u8],reference:Option<Uuid>,name:&str,currency:&str,event:&str,n:i64)->Result<String>{
    let name=label(name,48,false)?;let n=amount(n)?;
    if !matches!(event,"shop_purchase"|"transfer"|"rtgs"|"money_request"|"insurance_premium"|"loan_interest"){return Err(Error::Invalid);}
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    let new_id=if let Some(reference)=reference{
        let id=reference.to_string();
        let count=sqlx::query("UPDATE personal_budgets SET label=?,limit_minor=? WHERE user_id=? AND id=? AND currency=? AND event_type=?").bind(name).bind(n).bind(&u).bind(&id).bind(currency).bind(event).execute(&mut *tx).await?.rows_affected();
        if count!=1{return Err(Error::NotFound);}id
    }else{
        let id=id();sqlx::query("INSERT INTO personal_budgets(user_id,id,label,currency,event_type,limit_minor) VALUES(?,?,?,?,?,?)").bind(&u).bind(&id).bind(name).bind(currency).bind(event).bind(n).execute(&mut *tx).await.map_err(db_error)?;id
    };tx.commit().await?;Ok(new_id)
}
pub async fn budget_delete(pool:&SqlitePool,token:&[u8],reference:Uuid)->Result<()> {
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    sqlx::query("DELETE FROM personal_budgets WHERE user_id=? AND id=?").bind(u).bind(reference.to_string()).execute(&mut *tx).await?;tx.commit().await?;Ok(())
}
pub async fn contact_set(pool:&SqlitePool,token:&[u8],reference:Uuid,name:&str)->Result<()> {
    let name=label(name,48,false)?;let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    sqlx::query("INSERT INTO personal_contacts(user_id,account_id,label) VALUES(?,?,?) ON CONFLICT(user_id,account_id) DO UPDATE SET label=excluded.label").bind(u).bind(reference.to_string()).bind(name).execute(&mut *tx).await.map_err(db_error)?;tx.commit().await?;Ok(())
}
pub async fn contact_delete(pool:&SqlitePool,token:&[u8],reference:Uuid)->Result<()> {
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    sqlx::query("DELETE FROM personal_contacts WHERE user_id=? AND account_id=?").bind(u).bind(reference.to_string()).execute(&mut *tx).await?;tx.commit().await?;Ok(())
}
pub async fn note_set(pool:&SqlitePool,token:&[u8],journal:Uuid,account:Uuid,category:&str,note:&str)->Result<()> {
    let category=label(category,48,true)?;let note=label(note,240,true)?;if category.is_empty()&&note.is_empty(){return Err(Error::Invalid);}
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    sqlx::query("INSERT INTO personal_posting_notes(user_id,journal_id,account_id,category,note) VALUES(?,?,?,?,?) ON CONFLICT(user_id,journal_id,account_id) DO UPDATE SET category=excluded.category,note=excluded.note,updated_at=unixepoch()").bind(u).bind(journal.to_string()).bind(account.to_string()).bind(category).bind(note).execute(&mut *tx).await.map_err(db_error)?;tx.commit().await?;Ok(())
}
pub async fn note_delete(pool:&SqlitePool,token:&[u8],journal:Uuid,account:Uuid)->Result<()> {
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;let(j,a)=(journal.to_string(),account.to_string());owned_posting(&mut tx,&u,&j,&a).await?;
    sqlx::query("DELETE FROM personal_posting_notes WHERE user_id=? AND journal_id=? AND account_id=?").bind(u).bind(j).bind(a).execute(&mut *tx).await?;tx.commit().await?;Ok(())
}
pub async fn template_set(pool:&SqlitePool,token:&[u8],reference:Option<Uuid>,name:&str,recipient:Uuid,n:i64)->Result<String>{
    let name=label(name,48,false)?;let n=amount(n)?;let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    let dst=recipient.to_string();let new_id=if let Some(reference)=reference{
        let id=reference.to_string();let count=sqlx::query("UPDATE payment_templates SET label=?,recipient=?,amount=?,updated_at=unixepoch() WHERE user_id=? AND id=?").bind(name).bind(&dst).bind(n).bind(&u).bind(&id).execute(&mut *tx).await.map_err(db_error)?.rows_affected();if count!=1{return Err(Error::NotFound);}id
    }else{let id=id();sqlx::query("INSERT INTO payment_templates(user_id,id,label,recipient,amount) VALUES(?,?,?,?,?)").bind(&u).bind(&id).bind(name).bind(&dst).bind(n).execute(&mut *tx).await.map_err(db_error)?;id};tx.commit().await?;Ok(new_id)
}
pub async fn template_delete(pool:&SqlitePool,token:&[u8],reference:Uuid)->Result<()> {
    let mut tx=writer(pool).await?;let u=actor(&mut tx,token).await?;
    if sqlx::query("DELETE FROM payment_templates WHERE user_id=? AND id=?").bind(u).bind(reference.to_string()).execute(&mut *tx).await?.rows_affected()!=1{return Err(Error::NotFound);}tx.commit().await?;Ok(())
}
pub(crate) async fn value(tx:&mut Transaction<'_,Sqlite>,query:&str,u:&str)->Result<Value>{
    let raw:String=sqlx::query_scalar(query).bind(u).fetch_one(&mut **tx).await?;
    serde_json::from_str(&raw).map_err(|_|Error::Invalid)
}
async fn snapshot_tx(tx:&mut Transaction<'_,Sqlite>,u:&str)->Result<Value>{
    value(tx,include_str!("../queries/planning_snapshot.sql"),u).await
}
pub async fn snapshot(pool:&SqlitePool,token:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;let v=snapshot_tx(&mut tx,&u).await?;tx.commit().await?;Ok(v)}
pub async fn templates(pool:&SqlitePool,token:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;let v=value(&mut tx,include_str!("../queries/templates.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn categories(pool:&SqlitePool,token:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;let v=value(&mut tx,include_str!("../queries/categories.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn notes(pool:&SqlitePool,token:&[u8],refs:&[(Uuid,Uuid)])->Result<Value>{
    if refs.len()>100{return Err(Error::Invalid);}let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;
    let refs=Value::Array(refs.iter().map(|(j,a)|json!({"journal_id":j.to_string(),"account_id":a.to_string()})).collect());
    let raw:String=sqlx::query_scalar(include_str!("../queries/notes.sql")).bind(u).bind(refs.to_string()).fetch_one(&mut *tx).await?;tx.commit().await?;serde_json::from_str(&raw).map_err(|_|Error::Invalid)
}
pub async fn export(pool:&SqlitePool,token:&[u8])->Result<Value>{
    let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;let planning=snapshot_tx(&mut tx,&u).await?;
    let mut v=value(&mut tx,include_str!("../queries/export.sql"),&u).await?;v["planning"]=planning;tx.commit().await?;Ok(v)
}
