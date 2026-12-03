use super::*;
use velora_sqlite_core::devices::web;

const COOKIE_NAME: &str = "__Host-velora_terminal";

fn same_origin(headers: &HeaderMap) -> Api<()> {
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if !browser::same_origin(headers, &host) {
        return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
    }
    Ok(())
}

fn session(headers: &HeaderMap) -> Api<&str> {
    browser::cookie(headers, COOKIE_NAME)
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(unauthorized)
}

async fn pair(State(app): State<App>, headers: HeaderMap) -> Api<Response> {
    same_origin(&headers)?;
    let key = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ")).ok_or_else(unauthorized)?;
    let (token, age) = web::pair(&app.db, key).await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    browser::set_cookie(response.headers_mut(), COOKIE_NAME, &token, age);
    Ok(response)
}

async fn info(State(app): State<App>, headers: HeaderMap) -> Api<Json<Value>> {
    Ok(Json(web::info(&app.db, session(&headers)?).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sale { terminal_id: Uuid, amount_minor: String }

async fn invoice(State(app): State<App>, headers: HeaderMap, Json(sale): Json<Sale>) -> Api<Json<Value>> {
    same_origin(&headers)?;
    let mut result = web::invoice(&app.db, session(&headers)?, sale.terminal_id,
                                  idem(&headers)?, amount(&sale.amount_minor)?).await?;
    let id = result["id"].as_str().ok_or_else(|| bad("invalid_projection"))?;
    let path = format!("/pay/{id}");
    result["checkout_url"] = json!(service_hosts::pay_url(&app, &path).unwrap_or(path));
    Ok(Json(result))
}

async fn management() -> Html<String> {
    let html = include_str!("../../web/terminal-management.html");
    Html(if std::env::var("VELORA_TERMINAL_DEV").as_deref() == Ok("1") {
        html.replace("data-terminal-dev=\"false\"", "data-terminal-dev=\"true\"")
    } else {
        html.to_owned()
    })
}

pub(crate) fn routes() -> Router<App> {
    Router::new()
        .route("/terminal/manage", get(management))
        .route("/assets/terminal-sale.js", get(async || (
            [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], include_str!("../../web/terminal-sale.js"))))
        .route("/api/v1/device/web/session", get(info).post(pair))
        .route("/api/v1/device/web/invoice", post(invoice))
}
