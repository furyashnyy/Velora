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
    pub expires_in: i64,
}

// The prefix makes old credential challenges ineligible for confirmation-only
// reveal. The legacy method column still requires one of its original values.
fn confirmation_id(id: Uuid) -> String {
    format!("confirm-v1:{id}")
}

/// Prepare a challenge without deriving or revealing a card verification code.
pub async fn challenge(pool: &SqlitePool, token: &[u8], card: Uuid) -> Result<RevealChallenge> {
    let user = auth::user_for_token(pool, token).await?;
    auth::rate(pool, &format!("card-cvv:issue:{user}"), 5).await?;
    let mut tx = writer(pool).await?;
    if owner(&mut tx, token, card).await? != user { return Err(Error::Unauthorized); }
    let challenge = Uuid::new_v4();
    sqlx::query("DELETE FROM virtual_card_reveal_challenges WHERE expires_at<=unixepoch()")
        .execute(&mut *tx).await?;
    sqlx::query("DELETE FROM virtual_card_reveal_challenges WHERE token_hash=? AND card_id=?")
        .bind(token).bind(card.to_string()).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO virtual_card_reveal_challenges (id,token_hash,user_id,card_id,method,expires_at) VALUES (?,?,?,?,'password',unixepoch()+?)")
        .bind(confirmation_id(challenge)).bind(token).bind(user).bind(card.to_string()).bind(CHALLENGE_TTL)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(RevealChallenge { id: challenge, expires_in: CHALLENGE_TTL })
}

/// Confirm a short-lived challenge once from the same authorized owner session.
pub async fn reveal(pool: &SqlitePool, token: &[u8], card: Uuid, challenge: Uuid) -> Result<String> {
    let user = auth::user_for_token(pool, token).await?;
    auth::rate(pool, &format!("card-cvv:confirm:{user}"), 5).await?;
    let mut tx = writer(pool).await?;
    if owner(&mut tx, token, card).await? != user { return Err(Error::Unauthorized); }
    let used = sqlx::query("DELETE FROM virtual_card_reveal_challenges WHERE id=? AND token_hash=? AND user_id=? AND card_id=? AND expires_at>unixepoch()")
        .bind(confirmation_id(challenge)).bind(token).bind(user).bind(card.to_string())
        .execute(&mut *tx).await?.rows_affected();
    if used != 1 { return Err(Error::NotFound); }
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
        let proof = challenge(&pool, &token, card).await.unwrap();
        assert_eq!(proof.expires_in, CHALLENGE_TTL);
        assert!(matches!(challenge(&pool, &other, card).await, Err(Error::NotFound)));
        assert!(matches!(reveal(&pool, &token, card, Uuid::new_v4()).await, Err(Error::NotFound)));
        let old = Uuid::new_v4();
        sqlx::query("INSERT INTO virtual_card_reveal_challenges (id,token_hash,user_id,card_id,method,expires_at) SELECT ?,s.token_hash,s.user_id,?,'password',unixepoch()+300 FROM sessions s WHERE s.token_hash=?")
            .bind(old.to_string()).bind(card.to_string()).bind(&token[..]).execute(&pool).await.unwrap();
        assert!(matches!(reveal(&pool, &token, card, old).await, Err(Error::NotFound)));
        let revealed = reveal(&pool, &token, card, proof.id).await.unwrap();
        assert!(matches!(reveal(&pool, &token, card, proof.id).await, Err(Error::NotFound)));
        let expired = challenge(&pool, &token, card).await.unwrap();
        sqlx::query("UPDATE virtual_card_reveal_challenges SET expires_at=unixepoch()-1 WHERE id=?")
            .bind(confirmation_id(expired.id)).execute(&pool).await.unwrap();
        assert!(matches!(reveal(&pool, &token, card, expired.id).await, Err(Error::NotFound)));
        assert_eq!(revealed.len(), 3);
        assert!(revealed.bytes().all(|b| b.is_ascii_digit()));
        assert!(business::card_detail(&pool, &token, card).await.unwrap()["card"].get("cvv").is_none());
        let mut tx = pool.begin().await.unwrap();
        verify(&mut tx, card, &revealed).await.unwrap();
        assert!(matches!(verify(&mut tx, card, "untrusted").await, Err(Error::CardUnavailable)));
        tx.commit().await.unwrap();
        sqlx::query("UPDATE auth_attempts SET window_start=unixepoch()-120 WHERE bucket LIKE 'card-cvv:confirm:%'")
            .execute(&pool).await.unwrap();
        pool.close().await;
        let pool = open_existing(&path).await.unwrap();
        let proof = challenge(&pool, &token, card).await.unwrap();
        assert!(reveal(&pool, &token, card, proof.id).await.unwrap() == revealed);
        business::change_card(&pool, &token, card, 1, "frozen").await.unwrap();
        assert!(matches!(challenge(&pool, &token, card).await, Err(Error::NotFound)));
        pool.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
