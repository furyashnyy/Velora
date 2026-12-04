//! SQLite-backed read models. No fabricated reservations or FX data.
use super::*;
use crate::personal::{actor,value};
use serde_json::Value;
async fn read(pool:&SqlitePool,token:&[u8],query:&str)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;let v=value(&mut tx,query,&u).await?;tx.commit().await?;Ok(v)}
pub async fn accounts(pool:&SqlitePool,token:&[u8])->Result<Value>{read(pool,token,include_str!("../queries/accounts_network.sql")).await}
pub async fn history(pool:&SqlitePool,token:&[u8])->Result<Value>{history_page(pool,token,None).await}

pub async fn history_page(pool:&SqlitePool,token:&[u8],before:Option<&str>)->Result<Value>{
    let mut tx=pool.begin().await?;
    let user=actor(&mut tx,token).await?;
    let page=history_page_for(&mut tx,&user,before,false).await?;
    tx.commit().await?;
    Ok(page)
}

const HISTORY_ID_MAX:usize=256;
const HISTORY_CURSOR_MAX:usize=1100;
struct HistoryCursor { epoch:i64,journal:String,account:String }
impl HistoryCursor {
    fn decode(encoded:&str)->Result<Self> {
        fn id(hex:&str)->Result<String>{
            if hex.is_empty()||hex.len()>HISTORY_ID_MAX*2||hex.len()%2!=0
                ||!hex.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err(Error::Invalid);}
            let bytes=hex.as_bytes().chunks_exact(2).map(|pair|
                std::str::from_utf8(pair).ok().and_then(|v|u8::from_str_radix(v,16).ok()).ok_or(Error::Invalid)
            ).collect::<Result<Vec<_>>>()?;
            String::from_utf8(bytes).map_err(|_|Error::Invalid)
        }
        if encoded.len()>HISTORY_CURSOR_MAX{return Err(Error::Invalid);}
        let mut parts=encoded.split('.');
        if parts.next()!=Some("v2"){return Err(Error::Invalid);}
        let date=parts.next().ok_or(Error::Invalid)?;
        let epoch:i64=date.parse().map_err(|_|Error::Invalid)?;
        if epoch.to_string()!=date{return Err(Error::Invalid);}
        let journal=id(parts.next().ok_or(Error::Invalid)?)?;
        let account=id(parts.next().ok_or(Error::Invalid)?)?;
        if parts.next().is_some(){return Err(Error::Invalid);}
        Ok(Self{epoch,journal,account})
    }
    fn encode(&self)->String{format!("v2.{}.{}.{}",self.epoch,auth::hex(self.journal.as_bytes()),auth::hex(self.account.as_bytes()))}
}

pub(crate) async fn history_page_for(tx:&mut Transaction<'_,Sqlite>,user:&str,before:Option<&str>,lite:bool)->Result<Value>{
    let anchor=before.map(HistoryCursor::decode).transpose()?;
    if let Some(cursor)=&anchor {
        let own:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM owned_postings
            WHERE user_id=? AND created_at=? AND journal_id=? AND account_id=?)")
            .bind(user).bind(cursor.epoch).bind(&cursor.journal).bind(&cursor.account)
            .fetch_one(&mut **tx).await?;
        if !own{return Err(Error::Invalid);}
    }
    let size=if lite{50}else{100};
    let (query,id)=if lite{(include_str!("../queries/mini_history.sql"),"journal_id")}
        else{(include_str!("../queries/history.sql"),"id")};
    let raw:String=sqlx::query_scalar(query).bind(user)
        .bind(anchor.as_ref().map(|x|x.epoch)).bind(anchor.as_ref().map(|x|x.journal.as_str()))
        .bind(anchor.as_ref().map(|x|x.account.as_str())).bind(size+1)
        .fetch_one(&mut **tx).await?;
    let mut page:Value=serde_json::from_str(&raw).map_err(|_|Error::Invalid)?;
    let items=page["items"].as_array_mut().ok_or(Error::Invalid)?;
    let next=if items.len()>size as usize {
        items.pop();
        let last=items.last().ok_or(Error::Invalid)?;
        let epoch=last["_cursor_epoch"].as_i64().ok_or(Error::Invalid)?;
        let parse=|key:&str|last[key].as_str().filter(|s|!s.is_empty()&&s.len()<=HISTORY_ID_MAX).map(str::to_owned).ok_or(Error::Invalid);
        Some(HistoryCursor{epoch,journal:parse(id)?,account:parse("account_id")?}.encode())
    }else{None};
    for item in items {if let Some(row)=item.as_object_mut(){row.remove("_cursor_epoch");}}
    page["next_cursor"]=serde_json::json!(next);
    Ok(page)
}
pub async fn receipt(pool:&SqlitePool,token:&[u8],journal:Uuid,account:Uuid)->Result<Value>{
    let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;
    let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/receipt.sql")).bind(u).bind(journal.to_string()).bind(account.to_string()).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    let mut receipt: Value=serde_json::from_str(&raw.ok_or(Error::NotFound)?).map_err(|_|Error::Invalid)?;
    if let Some(details)=receipt["details"].as_object_mut(){
        // Checkout descriptions are user-written. Do not repeat obvious
        // credential-like prose or card numbers through the receipt API.
        for field in ["comment","merchant_name"]{
            if details.get(field).and_then(Value::as_str).is_some_and(sensitive_receipt_text){details.remove(field);}
        }
    }
    Ok(receipt)
}
fn sensitive_receipt_text(raw:&str)->bool{
    if raw.contains('@') || raw.chars().any(char::is_control){return true;}
    let lower=raw.to_lowercase();
    if ["cvv","cvc","api key","api_key","token=","password","пароль","секретный код","код безопасности","secret="]
        .iter().any(|marker|lower.contains(marker)){return true;}
    let mut digits=0;
    for char in raw.chars(){
        if char.is_ascii_digit(){digits+=1;if digits>=13{return true;}}
        else if !matches!(char,' '|'-'|'\u{00a0}'|'\u{202f}'){digits=0;}
    }
    false
}
pub async fn recipient(pool:&SqlitePool,token:&[u8],account:Uuid)->Result<Value>{
    let mut tx=pool.begin().await?;let u=actor(&mut tx,token).await?;
    let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/recipient.sql")).bind(u).bind(account.to_string()).fetch_optional(&mut *tx).await?;
    tx.commit().await?;serde_json::from_str(&raw.ok_or(Error::RecipientUnavailable)?).map_err(|_|Error::Invalid)
}
pub async fn catalog(pool:&SqlitePool)->Result<Value>{let raw:String=sqlx::query_scalar(include_str!("../queries/catalog.sql")).fetch_one(pool).await?;serde_json::from_str(&raw).map_err(|_|Error::Invalid)}
