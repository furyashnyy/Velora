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
    amount_minor: Amount,
}

fn response(value: Option<i64>) -> Json<Value> {
    Json(json!({ "amount_minor": value.map(|n| n.to_string()) }))
}

pub(crate) async fn get(
    State(app): State<App>,
    Path(terminal): Path<Uuid>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    limit(&app, &headers, "terminal-authorization-read", 60).await?;
    Ok(response(
        core::terminal_authorization::get(&app.db, &session_hash(&headers)?, terminal).await?,
    ))
}

pub(crate) async fn update(
    State(app): State<App>,
    Path(terminal): Path<Uuid>,
    headers: HeaderMap,
    Json(setting): Json<Setting>,
) -> Api<Json<Value>> {
    limit(&app, &headers, "terminal-authorization-update", 30).await?;
    let value = match setting.amount_minor {
        Amount::Minor(raw) => Some(amount(&raw)?),
        Amount::Clear(()) => None,
    };
    Ok(response(
        core::terminal_authorization::configure(&app.db, &session_hash(&headers)?, terminal, value).await?,
    ))
}
