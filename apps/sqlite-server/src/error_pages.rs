use axum::{
    extract::Request,
    http::{Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};

pub(crate) async fn css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")],
     include_str!("../../web/error.css"))
}

pub(crate) async fn render(req: Request, next: Next) -> Response {
    let method = req.method();
    let path = req.uri().path();
    let head = method == Method::HEAD;
    let admin_document = path == "/admin" || path.starts_with("/admin/")
        || path == "/control" || path.starts_with("/control/")
        || path == "/mini/control" || path.starts_with("/mini/control/");
    let mini = path == "/mini" || path.starts_with("/mini/");
    let accepts_html = req.headers().get(header::ACCEPT).and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|entry| entry.split(';').next().is_some_and(|mime| mime.trim() == "text/html")));
    let document = matches!(*method, Method::GET | Method::HEAD)
        && (admin_document || accepts_html)
        && !path.starts_with("/api/") && !path.starts_with("/assets/")
        && !path.ends_with(".json") && path != "/healthz";
    let response = next.run(req).await;
    if !document { return response; }
    let status = response.status();
    let (title, description) = match status {
        StatusCode::NOT_FOUND => ("Страница не найдена", "Проверьте адрес или вернитесь на главную."),
        StatusCode::FORBIDDEN => ("Доступ ограничен", "Для этой страницы нужны дополнительные права."),
        StatusCode::INTERNAL_SERVER_ERROR => ("Что-то пошло не так", "Попробуйте снова чуть позже."),
        StatusCode::SERVICE_UNAVAILABLE => ("Сервис временно недоступен", "Попробуйте снова через несколько минут."),
        _ => return response,
    };
    let home = if mini { "/mini" } else { "/" };
    let html = format!(
        r#"<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="color-scheme" content="dark"><link rel="stylesheet" href="/assets/error.css"><title>{title} · Velora</title></head><body><main><p class="brand">Velora</p><p class="code">{}</p><h1>{title}</h1><p class="description">{description}</p><a href="{home}">На главную <span aria-hidden="true">→</span></a></main></body></html>"#,
        status.as_u16()
    );
    let mut result = (status, Html(if head { String::new() } else { html })).into_response();
    let headers = result.headers_mut();
    headers.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    headers.insert(header::REFERRER_POLICY, header::HeaderValue::from_static("no-referrer"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, header::HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_SECURITY_POLICY, header::HeaderValue::from_static(
        "default-src 'none'; style-src 'self'; base-uri 'none'; frame-ancestors https://web.telegram.org; form-action 'none'"
    ));
    result
}
