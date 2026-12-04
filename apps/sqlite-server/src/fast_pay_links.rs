use super::*;
use axum::extract::Path as RoutePath;
use qrcode::{Color,EcLevel,QrCode};
use std::fmt::Write as _;

fn escape(raw:&str)->String {
    let mut out=String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '&'=>out.push_str("&amp;"), '<'=>out.push_str("&lt;"), '>'=>out.push_str("&gt;"),
            '"'=>out.push_str("&quot;"), '\''=>out.push_str("&#39;"), other=>out.push(other),
        }
    }
    out
}

async fn public_page(State(app):State<App>,RoutePath(link):RoutePath<Uuid>) -> Api<Html<String>> {
    throttle(&app,"public_fast_pay_links",600).await?;
    let item=core::fast_pay_control::public_detail(&app.db,link).await?;
    let bank_path=format!("/bank?fast-pay-link={link}");
    let bank=escape(&service_hosts::bank_url(&app,&bank_path).unwrap_or(bank_path));
    let merchant=escape(item["merchant"].as_str().ok_or_else(||bad("invalid_projection"))?);
    let description=escape(item["description"].as_str().ok_or_else(||bad("invalid_projection"))?);
    let n=amount(item["amount_minor"].as_str().ok_or_else(||bad("invalid_projection"))?)?;
    let total=format!("{},{:02}",n/100,n%100);
    let page=format!(r#"<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="robots" content="noindex, nofollow"><link rel="stylesheet" href="/assets/pay-checkout.css"><title>Velora Fast Pay</title></head><body class="hosted"><header class="pay-top"><span class="pay-brand">Velora<span> Fast Pay</span></span><span class="simulation">СИМУЛЯЦИЯ</span></header><main class="pay-shell"><div class="checkout"><section class="summary" aria-labelledby="merchant"><p class="eyebrow">Платёжная ссылка</p><h1 id="merchant">{merchant}</h1><p class="description">{description}</p><p class="amount">{total} VLR</p></section><section class="methods" aria-label="Продолжение"><p class="metadata">Проверьте получателя и сумму. Подтверждение оплаты будет в банке.</p><a class="card-method" href="{bank}">Перейти к проверке оплаты</a></section></div><footer class="pay-footer">Только виртуальные VLR. Открытие ссылки ничего не списывает.</footer></main></body></html>"#);
    Ok(Html(page))
}

async fn public_qr(State(app):State<App>,RoutePath(link):RoutePath<Uuid>) -> Api<impl IntoResponse> {
    throttle(&app,"public_fast_pay_static_qr",180).await?;
    core::fast_pay_control::public_detail(&app.db,link).await?;
    let path=format!("/pay/fast/{link}");
    // Never use a request Host as QR data. Shared/local mode without a
    // canonical configured hostname uses the Velora scanner token instead.
    let payload=service_hosts::pay_url(&app,&path).unwrap_or_else(||format!("velora-fast-pay-link:v1:{link}"));
    let code=QrCode::with_error_correction_level(payload.as_bytes(),EcLevel::Q)
        .map_err(|_|ApiError(StatusCode::INTERNAL_SERVER_ERROR,"invalid_payment"))?;
    let width=code.width();
    let side=width+8;
    let mut dots=String::new();
    for (i,c) in code.to_colors().into_iter().enumerate() {
        if c==Color::Dark {let _=write!(dots,"M{} {}h1v1h-1z",i%width+4,i/width+4);}
    }
    let picture=format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="245" height="245" viewBox="0 0 {side} {side}" shape-rendering="crispEdges"><rect width="{side}" height="{side}" fill="white"/><path fill="#10233a" d="{dots}"/></svg>"##);
    Ok(([(header::CONTENT_TYPE,"image/svg+xml; charset=utf-8")],picture))
}

async fn open_intent(State(app):State<App>,RoutePath(link):RoutePath<Uuid>,h:HeaderMap,body:axum::body::Bytes)
  -> Api<Json<Value>> {
    if !body.is_empty() {return Err(bad("invalid_action"));}
    let host=h.get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if !browser::same_origin(&h,&host) {return Err(ApiError(StatusCode::FORBIDDEN,"forbidden"));}
    limit(&app,&h,"open_fast_pay_link",20).await?;
    Ok(Json(core::fast_pay_control::open_intent(&app.db,&session_hash(&h)?,link,idem(&h)?).await?))
}

pub(crate) fn routes()->Router<App>{
    Router::new().route("/pay/fast/{link}",get(public_page))
        .route("/api/v1/pay/fast/{link}/qr.svg",get(public_qr))
        .route("/api/v1/network/fast-pay-links/{link}/intent",post(open_intent))
}
