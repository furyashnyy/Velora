//! Verification codes for simulator-only VelCards. Never persist or log a code.
use super::*;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

pub(crate) async fn init_key(pool: &SqlitePool) -> Result<()> {
    let candidate = auth::random::<32>();
    sqlx::query("INSERT INTO virtual_card_secrets (key_id, secret) VALUES ('cvv-v1', ?) ON CONFLICT(key_id) DO NOTHING")
        .bind(candidate.as_slice()).execute(pool).await?;
    Ok(())
}

async fn key(tx: &mut Transaction<'_, Sqlite>) -> Result<[u8;32]> {
    let key: Vec<u8> = sqlx::query_scalar("SELECT secret FROM virtual_card_secrets WHERE key_id='cvv-v1'")
        .fetch_one(&mut **tx).await?;
    key.try_into().map_err(|_| Error::Invalid)
}

async fn code(tx: &mut Transaction<'_, Sqlite>, card: Uuid) -> Result<String> {
    Ok(derive(&key(tx).await?, card))
}

fn derive(key: &[u8; 32], card: Uuid) -> String {
    let mut tag = Hmac::<Sha256>::new_from_slice(key).expect("fixed HMAC key size");
    tag.update(b"velora:simulated-card:cvv:v1\0");
    tag.update(card.as_bytes());
    let prefix = u64::from_be_bytes(tag.finalize().into_bytes()[..8].try_into().expect("SHA256 tag prefix"));
    format!("{:03}", prefix % 1000)
}

pub(crate) async fn verify(tx: &mut Transaction<'_, Sqlite>, card: Uuid, supplied: &str) -> Result<()> {
    if supplied.len() != 3 || !supplied.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::CardUnavailable);
    }
    let expected = code(tx, card).await?;
    if !bool::from(expected.as_bytes().ct_eq(supplied.as_bytes())) {
        return Err(Error::CardUnavailable);
    }
    Ok(())
}

async fn owner(tx: &mut Transaction<'_, Sqlite>, token: &[u8], card: Uuid) -> Result<String> {
    let owner = personal::actor(tx, token).await?;
    let number: String = sqlx::query_scalar(
        "SELECT n.number FROM virtual_cards c JOIN virtual_card_numbers n ON n.card_id=c.id
         JOIN users u ON u.id=c.owner_id WHERE c.id=? AND c.owner_id=?
         AND c.status='active' AND c.expires_at>unixepoch()
         AND u.deletion_requested_at IS NULL AND u.deleted_at IS NULL
         AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
         AND NOT EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=c.id)"
    ).bind(card.to_string()).bind(&owner).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
    if card_transfers::normalize_number(&number).is_none() {
        return Err(Error::NotFound);
    }
    Ok(owner)
}

const CHALLENGE_TTL: i64 = 300;

pub struct RevealChallenge {
    pub id: Uuid,
    pub method: &'static str,
    pub expires_in: i64,
    pub email_delivery: Option<(String, String)>,
}

async fn step_up_method(tx: &mut Transaction<'_, Sqlite>, user: &str, mfa_configured: bool) -> Result<(&'static str, Option<String>)> {
    let (telegram_only, mfa, email): (bool, bool, Option<String>) = sqlx::query_as(
        "SELECT u.telegram_only, EXISTS(SELECT 1 FROM mfa_factors WHERE user_id=u.id),
         CASE WHEN u.email_verified=1 THEN u.email END FROM users u WHERE u.id=?"
    ).bind(user).fetch_one(&mut **tx).await?;
    if mfa {
        if !mfa_configured { return Err(Error::MfaUnavailable); }
        return Ok(("totp", None));
    }
    if !telegram_only { return Ok(("password", None)); }
    Ok(("email", Some(email.ok_or(Error::ScopeDenied)?)))
}

fn mail_proof(key: &[u8;32], challenge: Uuid, email: &str, code: &str) -> Vec<u8> {
    let mut tag = Hmac::<Sha256>::new_from_slice(key).expect("fixed HMAC key size");
    tag.update(b"velora:simulated-card:reveal-email:v1\0");
    tag.update(challenge.as_bytes());
    tag.update(email.as_bytes());
    tag.update(b"\0");
    tag.update(code.as_bytes());
    tag.finalize().into_bytes().to_vec()
}

/// Prepare a challenge without deriving or revealing a card verification code.
pub async fn challenge(pool: &SqlitePool, token: &[u8], card: Uuid, mfa_configured: bool) -> Result<RevealChallenge> {
    let user = auth::user_for_token(pool, token).await?;
    auth::rate(pool, &format!("card-cvv:issue:{user}"), 5).await?;
    let mut tx = writer(pool).await?;
    if owner(&mut tx, token, card).await? != user { return Err(Error::Unauthorized); }
    let (method, email) = step_up_method(&mut tx, &user, mfa_configured).await?;
    let challenge = Uuid::new_v4();
    sqlx::query("DELETE FROM virtual_card_reveal_challenges WHERE expires_at<=unixepoch()")
        .execute(&mut *tx).await?;
    let (email_delivery, mail_hash) = if let Some(email) = email {
        let recent: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM virtual_card_reveal_challenges WHERE user_id=? AND method='email' AND created_at>unixepoch()-60)")
            .bind(&user).fetch_one(&mut *tx).await?;
        if recent { return Err(Error::RateLimited); }
        let otp = format!("{:06}", u32::from_be_bytes(auth::random::<4>()) % 1_000_000);
        let tag = mail_proof(&key(&mut tx).await?, challenge, &email, &otp);
        (Some((email, otp)), Some(tag))
    } else { (None, None) };
    sqlx::query("DELETE FROM virtual_card_reveal_challenges WHERE token_hash=? AND card_id=?")
        .bind(token).bind(card.to_string()).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO virtual_card_reveal_challenges (id,token_hash,user_id,card_id,method,mail_hash,expires_at) VALUES (?,?,?,?,?,?,unixepoch()+?)")
        .bind(challenge.to_string()).bind(token).bind(user).bind(card.to_string()).bind(method).bind(mail_hash).bind(CHALLENGE_TTL)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(RevealChallenge { id: challenge, method, expires_in: CHALLENGE_TTL, email_delivery })
}

/// A short-lived challenge is usable once, only by the owner who requested it
/// for this card from the same still-authorized session.
pub async fn reveal(pool: &SqlitePool, token: &[u8], card: Uuid, challenge: Uuid, credential: String, mfa_key: Option<&[u8;32]>) -> Result<String> {
    let user = auth::user_for_token(pool, token).await?;
    auth::rate(pool, &format!("card-cvv:confirm:{user}"), 5).await?;
    if credential.is_empty() || credential.len() > 128 { return Err(Error::PasswordIncorrect); }
    let mut tx = writer(pool).await?;
    if owner(&mut tx, token, card).await? != user { return Err(Error::Unauthorized); }
    let challenge_id = challenge.to_string();
    let card_id = card.to_string();
    let method: String = sqlx::query_scalar(
        "UPDATE virtual_card_reveal_challenges SET attempts=attempts+1 WHERE id=? AND token_hash=?
         AND user_id=? AND card_id=? AND expires_at>unixepoch() AND attempts<5 RETURNING method"
    ).bind(&challenge_id).bind(token).bind(&user).bind(&card_id).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
    tx.commit().await?;
    let password = if method == "password" {
        Some(auth::password_for(pool, &user, credential.clone()).await?)
    } else { None };
    let mut tx = writer(pool).await?;
    if owner(&mut tx, token, card).await? != user { return Err(Error::Unauthorized); }
    let (current_method, email) = step_up_method(&mut tx, &user, mfa_key.is_some()).await?;
    if current_method != method { return Err(Error::NotFound); }
    let (mail_hash,): (Option<Vec<u8>>,) = sqlx::query_as(
        "SELECT mail_hash FROM virtual_card_reveal_challenges WHERE id=? AND token_hash=? AND user_id=? AND card_id=? AND expires_at>unixepoch()"
    ).bind(&challenge_id).bind(token).bind(&user).bind(&card_id).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
    match method.as_str() {
        "password" => auth::password_still(&mut tx, &user, &password.ok_or(Error::PasswordIncorrect)?).await?,
        "totp" => {
            if credential.len()!=6 || !credential.bytes().all(|b| b.is_ascii_digit()) ||
                !auth::consume(&mut tx, &user, mfa_key, Some(&credential)).await? { return Err(Error::MfaInvalid); }
        }
        "email" => {
            if credential.len()!=6 || !credential.bytes().all(|b| b.is_ascii_digit()) { return Err(Error::PasswordIncorrect); }
            let expected = mail_proof(&key(&mut tx).await?, challenge, &email.ok_or(Error::ScopeDenied)?, &credential);
            let actual = mail_hash.ok_or(Error::PasswordIncorrect)?;
            if !bool::from(expected.as_slice().ct_eq(actual.as_slice())) { return Err(Error::PasswordIncorrect); }
        }
        _ => return Err(Error::Invalid),
    }
    let used = sqlx::query("DELETE FROM virtual_card_reveal_challenges WHERE id=? AND token_hash=? AND user_id=? AND card_id=? AND expires_at>unixepoch()")
        .bind(challenge_id).bind(token).bind(user).bind(card_id).execute(&mut *tx).await?.rows_affected();
    if used!=1 { return Err(Error::NotFound); }
    let cvv = code(&mut tx, card).await?;
    tx.commit().await?;
    Ok(cvv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn code_stays_stable_and_owner_only_after_reopening_database() {
        let path = std::env::temp_dir().join(format!("velora-cvv-{}.db", Uuid::new_v4()));
        let pool = open(&path).await.unwrap();
        let password = "disposable-pass-cvv1";
        let initial = auth::register_user(&pool, "cvv_fixture", password.into()).await.unwrap();
        let other = auth::register_user(&pool, "cvv_other", "disposable-pass-cvv2".into()).await.unwrap();
        let token = auth::digest(initial["token"].as_str().unwrap());
        let other = auth::digest(other["token"].as_str().unwrap());
        let issued = business::issue_card(&pool, &token, Uuid::new_v4(), "azure", "velora", "SIM:VLR").await.unwrap();
        let card = Uuid::parse_str(issued["id"].as_str().unwrap()).unwrap();
        // Recreate the isolated pre-0038 database state while keeping the existing card.
        let mut tx = writer(&pool).await.unwrap();
        sqlx::query("DROP TABLE virtual_card_reveal_challenges").execute(&mut *tx).await.unwrap();
        sqlx::query("DROP TABLE virtual_card_secrets").execute(&mut *tx).await.unwrap();
        assert_eq!(sqlx::query("DELETE FROM _sqlx_migrations WHERE version=38")
            .execute(&mut *tx).await.unwrap().rows_affected(), 1);
        tx.commit().await.unwrap();
        pool.close().await;
        let pool = open_existing(&path).await.unwrap();
        let proof = challenge(&pool, &token, card, false).await.unwrap();
        assert_eq!(proof.method, "password");
        assert!(proof.email_delivery.is_none());
        assert!(matches!(challenge(&pool, &other, card, false).await, Err(Error::NotFound)));
        assert!(matches!(reveal(&pool, &token, card, Uuid::new_v4(), password.into(), None).await, Err(Error::NotFound)));
        assert!(matches!(reveal(&pool, &token, card, proof.id, "invalid fixture password".into(), None).await, Err(Error::PasswordIncorrect)));
        let revealed = reveal(&pool, &token, card, proof.id, password.into(), None).await.unwrap();
        assert!(matches!(reveal(&pool, &token, card, proof.id, password.into(), None).await, Err(Error::NotFound)));
        assert_eq!(revealed.len(), 3);
        assert!(revealed.bytes().all(|b| b.is_ascii_digit()));
        assert!(business::card_detail(&pool, &token, card).await.unwrap()["card"].get("cvv").is_none());
        let mut tx = pool.begin().await.unwrap();
        verify(&mut tx, card, &revealed).await.unwrap();
        assert!(matches!(verify(&mut tx, card, "untrusted").await, Err(Error::CardUnavailable)));
        tx.commit().await.unwrap();
        pool.close().await;
        let pool = open_existing(&path).await.unwrap();
        let proof = challenge(&pool, &token, card, false).await.unwrap();
        assert!(reveal(&pool, &token, card, proof.id, password.into(), None).await.unwrap() == revealed);
        business::change_card(&pool, &token, card, 1, "frozen").await.unwrap();
        assert!(matches!(challenge(&pool, &token, card, false).await, Err(Error::NotFound)));
        pool.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
