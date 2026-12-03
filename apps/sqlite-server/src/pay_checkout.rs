use super::*;
use axum::extract::Path as RoutePath;
use qrcode::{Color, QrCode};
use std::fmt::Write as _;

const QR_PREFIX: &str = "velora-fast-pay:v1:";

pub(crate) async fn page(State(app): State<App>) -> Html<String> {
    Html(service_hosts::rewrite_links(&app, include_str!("../../web/pay-checkout.html").to_owned()))
}

pub(crate) async fn js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/pay-checkout.js"))
}

pub(crate) async fn css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../web/pay-checkout.css"))
}

pub(crate) async fn detail(State(app): State<App>, RoutePath(id): RoutePath<Uuid>) -> Api<Json<Value>> {
    throttle(&app, "public_checkout", 600).await?;
    let raw: String = sqlx::query_scalar(
        "SELECT json_object('id',id,'card_authorization',json(CASE card_authorization WHEN 1 THEN 'true' ELSE 'false' END),'captured_amount_minor',CAST((SELECT a.captured_amount FROM payment_actuals a WHERE a.id=payment_context.id) AS TEXT),'authorization_hold_seconds',authorization_hold_seconds,'verification_only',json(CASE verification_only WHEN 1 THEN 'true' ELSE 'false' END),'hold_expires_at',CASE WHEN buyer IS NOT NULL THEN COALESCE(hold_expires_at,expires_at) END,'amount_minor',CAST(amount AS TEXT),'merchant',merchant,\
        'terminal',terminal,'description',description,'currency','SIM:VLR',\
        'status',CASE WHEN (status='pending' OR (status='authorized' AND authorization_hold_seconds IS NULL AND card_authorization=0)) AND expires_at<=unixepoch() THEN 'expired' ELSE status END,\
        'expires_at',strftime('%Y-%m-%dT%H:%M:%SZ',expires_at,'unixepoch')) FROM payment_context WHERE id=?")
        .bind(id.to_string()).fetch_optional(&app.db).await?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "payment_not_found"))?;
    let Json(mut data) = json_text(&raw)?;
    let path = format!("/bank?checkout={id}");
    data["bank_url"] = json!(crate::service_hosts::bank_url(&app, &path).unwrap_or(path));
    data["fast_pay"] = json!(data["status"].as_str() == Some("pending") && mini::fast_pay_url(&app).is_some());
    Ok(Json(data))
}

fn render_qr(id: Uuid) -> Result<String, qrcode::types::QrError> {
    let code = QrCode::new(format!("{QR_PREFIX}{id}").as_bytes())?;
    let width = code.width();
    let side = width + 8;
    let mut path = String::new();
    for (i, c) in code.to_colors().into_iter().enumerate() {
        if c == Color::Dark {
            let _ = write!(path, "M{} {}h1v1h-1z", i % width + 4, i / width + 4);
        }
    }
    Ok(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}" width="{side}" height="{side}" shape-rendering="crispEdges"><rect width="{side}" height="{side}" fill="white"/><path d="{path}"/></svg>"#))
}

pub(crate) async fn qr(State(app): State<App>, RoutePath(id): RoutePath<Uuid>) -> Api<impl IntoResponse> {
    throttle(&app, "public_checkout_qr", 120).await?;
    if mini::fast_pay_url(&app).is_none() {
        return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "mini_disabled"));
    }
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM payment_intents WHERE id=? AND status='pending' AND expires_at>unixepoch())")
        .bind(id.to_string()).fetch_one(&app.db).await?;
    if !pending { return Err(ApiError(StatusCode::NOT_FOUND, "payment_not_found")); }
    let svg = render_qr(id).map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "invalid_payment"))?;
    Ok(([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], svg))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_pay_qr_has_quiet_zone_and_no_external_references() {
        let svg = render_qr(Uuid::nil()).unwrap();
        assert!(svg.contains("d=\"M4 4h1v1h-1z"));
        assert!(!svg.contains("href"));
        assert!(!svg.contains("<script"));
        assert!(!svg.contains(QR_PREFIX));
    }
}
