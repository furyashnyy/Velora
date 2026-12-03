use super::*;
use axum::extract::Path;

#[derive(Deserialize)]
#[serde(untagged)]
enum Amount {
    Minor(String),
    Clear(()),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Setting {
    enabled: bool,
    amount_minor: Amount,
    version: i64,
}

fn response(value: core::merchant_authorization::Setting) -> Json<Value> {
    Json(json!({
        "enabled": value.enabled,
        "amount_minor": value.amount_minor.map(|n| n.to_string()),
        "version": value.version
    }))
}

pub(crate) async fn get(
    State(app): State<App>,
    Path(merchant): Path<Uuid>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    limit(&app, &headers, "merchant-authorization-read", 60).await?;
    Ok(response(
        core::merchant_authorization::get(&app.db, &session_hash(&headers)?, merchant).await?,
    ))
}

pub(crate) async fn update(
    State(app): State<App>,
    Path(merchant): Path<Uuid>,
    headers: HeaderMap,
    Json(setting): Json<Setting>,
) -> Api<Json<Value>> {
    limit(&app, &headers, "merchant-authorization-update", 30).await?;
    let proposed = core::merchant_authorization::Setting {
        enabled: setting.enabled,
        amount_minor: match setting.amount_minor {
            Amount::Minor(raw) => Some(amount(&raw)?),
            Amount::Clear(()) => None,
        },
        version: setting.version,
    };
    Ok(response(
        core::merchant_authorization::configure(&app.db, &session_hash(&headers)?, merchant, proposed)
            .await?,
    ))
}
