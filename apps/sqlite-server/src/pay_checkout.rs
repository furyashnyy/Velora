use super::*;
use axum::extract::Path as RoutePath;
use qrcode::{Color, EcLevel, QrCode};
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
        "SELECT json_object('id',id,'card_authorization',json(CASE card_authorization WHEN 1 THEN 'true' ELSE 'false' END),'returned_amount_minor',CAST((SELECT returned_minor FROM control_payment_return_display WHERE id=payment_context.id) AS TEXT),'captured_amount_minor',CAST((SELECT a.captured_amount FROM payment_actuals a WHERE a.id=payment_context.id) AS TEXT),'authorization_hold_seconds',authorization_hold_seconds,'verification_only',json(CASE verification_only WHEN 1 THEN 'true' ELSE 'false' END),'hold_expires_at',CASE WHEN buyer IS NOT NULL THEN COALESCE(hold_expires_at,expires_at) END,'amount_minor',CAST(amount AS TEXT),'merchant',merchant,\
        'terminal',terminal,'description',description,'currency','SIM:VLR',\
        'status',CASE WHEN (status='pending' OR (status='authorized' AND authorization_hold_seconds IS NULL AND card_authorization=0)) AND expires_at<=unixepoch() THEN 'expired' WHEN (SELECT fully_refunded FROM control_payment_return_display WHERE id=payment_context.id) THEN 'refunded' ELSE status END,\
        'expires_at',strftime('%Y-%m-%dT%H:%M:%SZ',expires_at,'unixepoch')) FROM payment_context WHERE id=?")
        .bind(id.to_string()).fetch_optional(&app.db).await?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "payment_not_found"))?;
    let Json(mut data) = json_text(&raw)?;
    let path = format!("/bank?checkout={id}");
    data["bank_url"] = json!(crate::service_hosts::bank_url(&app, &path).unwrap_or(path));
    data["fast_pay"] = json!(data["status"].as_str() == Some("pending") && mini::fast_pay_url(&app).await.is_some());
    Ok(Json(data))
}

fn render_qr(id: Uuid) -> Result<String, qrcode::types::QrError> {
    let code = QrCode::with_error_correction_level(format!("{QR_PREFIX}{id}").as_bytes(), EcLevel::H)?;
    let width = code.width();
    let side = width + 8;
    let mut finders = String::new();
    let mut modules = String::new();
    for (i, color) in code.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            let (x, y) = (i % width, i / width);
            let finder = (x < 7 && (y < 7 || y >= width - 7)) || (y < 7 && x >= width - 7);
            let path = if finder { &mut finders } else { &mut modules };
            let _ = write!(path, "M{} {}h1v1h-1z", x + 4, y + 4);
        }
    }
    // This fixed v1 payload has no central alignment pattern. Reserve a 7-module
    // square for the VelCard mark, leaving all three finders and the margin intact.
    let inset = (side - 7) / 2;
    Ok(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}" width="{side}" height="{side}" shape-rendering="crispEdges"><rect width="{side}" height="{side}" fill="white"/><path d="{finders}"/><path d="{modules}" fill="#253d5b"/><svg x="{inset}" y="{inset}" width="7" height="7" viewBox="0 0 30 30"><rect width="30" height="30" fill="white"/><path d="M2 7h6l6 10 6-10h7L16 25h-5Z" fill="#244975" shape-rendering="geometricPrecision"/></svg></svg>"##))
}

pub(crate) async fn qr(State(app): State<App>, RoutePath(id): RoutePath<Uuid>) -> Api<impl IntoResponse> {
    throttle(&app, "public_checkout_qr", 120).await?;
    if mini::fast_pay_url(&app).await.is_none() {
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
