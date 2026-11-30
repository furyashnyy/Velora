use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Delete { password: String, confirmation: String, code: Option<String> }

pub(crate) async fn status(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    Ok(Json(core::account::status(&app.db, &session_hash(&h)?).await?))
}

pub(crate) async fn request(State(app): State<App>, h: HeaderMap, Json(b): Json<Delete>) -> Api<Json<Value>> {
    let _permit = password_permit(&app)?;
    Ok(Json(core::account::request(&app.db, &session_hash(&h)?, app.mfa_key.as_ref(), b.password, &b.confirmation, b.code.as_deref()).await?))
}

pub(crate) async fn cancel(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    Ok(Json(core::account::cancel(&app.db, &session_hash(&h)?).await?))
}

pub(crate) fn spawn_purge(db: SqlitePool) {
    tokio::spawn(async move {
        loop {
            match core::account::purge_due(&db).await {
                Ok(n) if n > 0 => tracing::info!(accounts = n, "expired accounts anonymized"),
                Err(_) => tracing::error!("account purge failed"),
                _ => {}
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}
