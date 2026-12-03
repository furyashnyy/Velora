//! Quote and commit virtual-card transfers. Neither PAN nor another user's ID is returned.
use super::*;
use crate::{personal::actor, settlement};
use serde_json::{json, Value};

/// Accept ASCII FictiPAN-17 numbers only; the final digit deliberately fails Luhn.
pub fn normalize_number(raw: &str) -> Option<String> {
    if raw.len() > 32 { return None; }
    let digits: Vec<_> = raw.bytes().filter(|b| !matches!(b, b' ' | b'-')).collect();
    if digits.len() != 17 || digits[0] != b'0' || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let sum: u32 = digits[..16].iter().enumerate().map(|(i, b)| {
        let n = u32::from(*b - b'0');
        if i % 2 == 0 { n } else if n < 5 { n * 2 } else { n * 2 - 9 }
    }).sum();
    (u32::from(digits[16] - b'0') == (15 - sum % 10) % 10)
        .then(|| digits.into_iter().map(char::from).collect())
}

const ROUTES: &str = r#"
WITH receiver AS (
 SELECT c.id,c.owner_id FROM virtual_cards c
 JOIN users u ON u.id=c.owner_id
 JOIN accounts a ON a.id=c.account_id
 JOIN institution_licenses d ON d.institution_id=a.book AND d.kind='deposit' AND d.status='active'
 WHERE c.id=?1 AND c.status='active' AND c.expires_at>unixepoch()
   AND u.id<>?2 AND u.deletion_requested_at IS NULL AND u.deleted_at IS NULL
   AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
   AND NOT EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=c.id)
), eligible AS (
 SELECT c.id,a.id AS account_id,a.book,i.name, ROW_NUMBER() OVER (PARTITION BY a.book ORDER BY (c.id=?1) DESC,c.created_at DESC,c.id) AS rn
 FROM receiver r JOIN virtual_cards c ON c.owner_id=r.owner_id
 JOIN accounts a ON a.owner_id=r.owner_id AND a.kind='deposit' AND a.currency=?4
  AND (a.id=c.account_id OR (a.book='velora' AND EXISTS(SELECT 1 FROM virtual_multicurrency_cards m WHERE m.card_id=c.id)))
 JOIN institutions i ON i.id=a.book
 JOIN institution_licenses d ON d.institution_id=i.id AND d.kind='deposit' AND d.status='active'
 WHERE c.status='active' AND c.expires_at>unixepoch()
 AND NOT EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=c.id)
 AND (a.book=?3 OR (?4='SIM:VLR' AND
  EXISTS(SELECT 1 FROM bank_reserve_accounts s JOIN accounts sl ON sl.id=s.liability_id
   JOIN bank_reserve_accounts t ON t.bank_id=a.book JOIN accounts tl ON tl.id=t.liability_id AND tl.book=sl.book
   WHERE s.bank_id=?3)))
)
SELECT id,account_id,book,name FROM eligible WHERE rn=1 ORDER BY name,id"#;

pub(crate) async fn transfer_actor(tx: &mut Transaction<'_, Sqlite>, token: &[u8]) -> Result<String> {
    let owner = actor(tx, token).await?;
    let allowed: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users u WHERE u.id=? AND u.deletion_requested_at IS NULL AND u.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id))")
        .bind(&owner).fetch_one(&mut **tx).await?;
    if allowed == 0 { return Err(Error::Unauthorized); }
    Ok(owner)
}

async fn source(tx: &mut Transaction<'_, Sqlite>, from: &str, owner: &str) -> Result<(String, String)> {
    sqlx::query_as("SELECT a.book,a.currency FROM accounts a JOIN institution_licenses d ON d.institution_id=a.book AND d.kind='deposit' AND d.status='active' WHERE a.id=? AND a.owner_id=? AND a.kind='deposit'")
        .bind(from).bind(owner).fetch_optional(&mut **tx).await?.ok_or(Error::AccountNotFound)
}

pub async fn quote(pool: &SqlitePool, token: &[u8], from: Uuid, raw_number: &str, amount: i64) -> Result<Value> {
    if !(1..=1_000_000_000_000).contains(&amount) { return Err(Error::Invalid); }
    let number = normalize_number(raw_number).ok_or(Error::RecipientUnavailable)?;
    let from = from.to_string();
    let mut tx = writer(pool).await?;
    let owner = transfer_actor(&mut tx, token).await?;
    let (book, currency) = source(&mut tx, &from, &owner).await?;
    let route_card: String = sqlx::query_scalar("SELECT card_id FROM virtual_card_numbers WHERE number=?")
        .bind(&number).fetch_optional(&mut *tx).await?.ok_or(Error::RecipientUnavailable)?;
    let routes: Vec<(String, String, String, String)> = sqlx::query_as(ROUTES)
        .bind(&route_card).bind(&owner).bind(&book).bind(&currency).fetch_all(&mut *tx).await?;
    if routes.is_empty() { return Err(Error::RecipientUnavailable); }
    sqlx::query("DELETE FROM card_transfer_quotes WHERE expires_at<=unixepoch()")
        .execute(&mut *tx).await?;
    let mut options = Vec::new();
    let group_id = id();
    for (card, account, _, bank_name) in routes {
        let quote_id = id();
        sqlx::query("INSERT INTO card_transfer_quotes(id,actor,group_id,from_id,route_card,destination_card,destination_account,amount,expires_at) VALUES(?,?,?,?,?,?,?,?,unixepoch()+300)")
            .bind(&quote_id).bind(&owner).bind(&group_id).bind(&from).bind(&route_card).bind(card).bind(account).bind(amount).execute(&mut *tx).await?;
        options.push(json!({"quote_id":quote_id,"bank_name":bank_name}));
    }
    tx.commit().await?;
    Ok(json!({"options":options,"currency":currency,"amount_minor":amount.to_string(),"fee_minor":"0","last_four":&number[13..],"expires_in":300}))
}

pub async fn send(pool: &SqlitePool, token: &[u8], idem: Uuid, quote_id: Uuid) -> Result<Transfer> {
    let (idem, quote_id) = (idem.to_string(), quote_id.to_string());
    let mut tx = writer(pool).await?;
    let owner = transfer_actor(&mut tx, token).await?;
    let burned: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM currency_burn_receipts WHERE actor=? AND idem=?)")
        .bind(&owner).bind(&idem).fetch_one(&mut *tx).await?;
    if burned != 0 { return Err(Error::IdempotencyConflict); }
    let prior: Option<(String, String)> = sqlx::query_as("SELECT id,quote_id FROM card_transfer_receipts WHERE actor=? AND idem=?")
        .bind(&owner).bind(&idem).fetch_optional(&mut *tx).await?;
    if let Some((id, prior_quote)) = prior {
        if prior_quote != quote_id { return Err(Error::IdempotencyConflict); }
        tx.commit().await?;
        return Ok(Transfer { id, replayed: true });
    }
    let (group_id, from, route, chosen, to, n): (String, String, String, String, String, i64) = sqlx::query_as("SELECT group_id,from_id,route_card,destination_card,destination_account,amount FROM card_transfer_quotes WHERE id=? AND actor=? AND expires_at>unixepoch()")
        .bind(&quote_id).bind(&owner).fetch_optional(&mut *tx).await?.ok_or(Error::RecipientUnavailable)?;
    let (book, currency) = source(&mut tx, &from, &owner).await?;
    let routes: Vec<(String, String, String, String)> = sqlx::query_as(ROUTES)
        .bind(&route).bind(&owner).bind(&book).bind(&currency).fetch_all(&mut *tx).await?;
    if !routes.iter().any(|(id, account, _, _)| id == &chosen && account == &to) { return Err(Error::RecipientUnavailable); }
    let receipt_id = settlement::card_transfer_in_tx(&mut tx, &owner, &from, &to, n).await?;
    sqlx::query("INSERT INTO card_transfer_receipts(id,actor,idem,quote_id,from_id,to_id,amount) VALUES(?,?,?,?,?,?,?)")
        .bind(&receipt_id).bind(&owner).bind(idem).bind(&quote_id).bind(&from).bind(&to).bind(n).execute(&mut *tx).await?;
    // Snapshot only the masked card the sender entered and the masked card
    // the recipient owns. The actual numbers stay in the card store.
    let snap = sqlx::query("INSERT INTO card_transfer_masks(receipt_id,sender_last_four,recipient_last_four)
        SELECT ?,substr(s.number,-4),substr(d.number,-4) FROM virtual_card_numbers s CROSS JOIN virtual_card_numbers d
        WHERE s.card_id=? AND d.card_id=?")
        .bind(&receipt_id).bind(&route).bind(&chosen).execute(&mut *tx).await?;
    if snap.rows_affected()!=1 { return Err(Error::RecipientUnavailable); }
    sqlx::query("DELETE FROM card_transfer_quotes WHERE group_id=?").bind(group_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Transfer { id: receipt_id, replayed: false })
}
