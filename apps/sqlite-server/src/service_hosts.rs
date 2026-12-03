use super::*;
use axum::http::{Method, Uri};

#[derive(Clone, Debug, Default)]
pub(crate) struct ServiceHosts {
    pub(crate) pay: Option<String>,
    pub(crate) merchant: Option<String>,
    pub(crate) terminal: Option<String>,
    pub(crate) developers: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Surface { Pay, Merchant, Terminal, Developers }

impl Surface {
    fn home(self) -> &'static str {
        match self {
            Self::Pay => "/pay",
            Self::Merchant => "/merchant",
            Self::Terminal => "/terminal",
            Self::Developers => "/developers",
        }
    }
}

pub(crate) fn valid_authority(raw: &str) -> bool {
    let (host, port) = match raw.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (raw, None),
    };
    host.len() <= 253 && !host.is_empty()
        && host.split('.').all(|label| {
            let b = label.as_bytes();
            !b.is_empty() && b.len() <= 63
                && b.first().is_some_and(u8::is_ascii_alphanumeric)
                && b.last().is_some_and(u8::is_ascii_alphanumeric)
                && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
        })
        && port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
            && p.parse::<u16>().is_ok_and(|n| n > 0))
}

impl ServiceHosts {
    pub(crate) fn authority(&self, surface: Surface) -> Option<&str> {
        match surface {
            Surface::Pay => self.pay.as_deref(),
            Surface::Merchant => self.merchant.as_deref(),
            Surface::Terminal => self.terminal.as_deref(),
            Surface::Developers => self.developers.as_deref(),
        }
    }
    fn for_host(&self, host: &str) -> Option<Surface> {
        [Surface::Pay, Surface::Merchant, Surface::Terminal, Surface::Developers]
            .into_iter().find(|&surface| self.authority(surface) == Some(host))
    }
}

fn origin(host: Option<&str>) -> Option<String> { host.map(|h| format!("https://{h}")) }
fn path_url(host: Option<&str>, path: &str) -> Option<String> {
    origin(host).map(|base| format!("{base}{path}"))
}

pub(crate) fn pay_url(app: &App, path: &str) -> Option<String> {
    path_url(app.services.pay.as_deref(), path)
}

pub(crate) fn bank_url(app: &App, path: &str) -> Option<String> {
    path_url(app.bank_host.as_deref(), path)
}

pub(crate) async fn links(State(app): State<App>) -> Json<Value> {
    Json(json!({
        "bank": origin(app.bank_host.as_deref()),
        "pay": origin(app.services.pay.as_deref()),
        "merchant": origin(app.services.merchant.as_deref()),
        "terminal": origin(app.services.terminal.as_deref()),
        "developers": origin(app.services.developers.as_deref()),
    }))
}

pub(crate) fn rewrite_links(app: &App, mut html: String) -> String {
    for s in [Surface::Pay, Surface::Merchant, Surface::Terminal, Surface::Developers] {
        let Some(base) = origin(app.services.authority(s)) else { continue };
        let path = s.home();
        for suffix in ["\"", "/"] {
            let from = format!("href=\"{path}{suffix}");
            let to = format!("href=\"{base}{path}{suffix}");
            html = html.replace(&from, &to);
        }
    }
    html
}

fn document_surface(path: &str) -> Option<Surface> {
    for surface in [Surface::Pay, Surface::Merchant, Surface::Terminal, Surface::Developers] {
        let home = surface.home();
        if path == home || path.strip_prefix(home).is_some_and(|tail| tail.starts_with('/')) {
            return Some(surface);
        }
    }
    None
}

fn network_parts(path: &str) -> Option<(&str, &str, Option<&str>)> {
    let rest = path.strip_prefix("/api/v1/network/")?;
    let mut parts = rest.split('/');
    let group = parts.next()?;
    let id = parts.next()?;
    Uuid::parse_str(id).ok()?;
    let action = parts.next();
    if parts.next().is_some() { return None; }
    Some((group, id, action))
}

fn terminal_credential(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/api/v1/network/terminals/") else { return false };
    let Some((id, action)) = rest.split_once('/') else { return false };
    Uuid::parse_str(id).is_ok() && matches!(action, "credential" | "credential/revoke")
}

fn merchant_api(method: &Method, path: &str) -> bool {
    let read = matches!(*method, Method::GET | Method::HEAD);
    let write = *method == Method::POST;
    match path {
        "/api/v1/network/quote" | "/api/v1/network/merchant-payments" => read,
        "/api/v1/network/merchants" => read || write,
        "/api/v1/network/terminals" | "/api/v1/network/payments" => write,
        _ => terminal_credential(path) || match network_parts(path) {
            Some(("payments", _, None)) => read,
            Some(("payments", _, Some("capture" | "cancel" | "refund"))) => write,
            _ => false,
        },
    }
}

fn allowed(surface: Surface, method: &Method, path: &str) -> bool {
    if path == "/healthz" || path == "/api/v1/service-links" || path == "/assets/style.css"
        || path == "/assets/velora-mark.svg" || path == "/assets/i18n.js" {
        return true;
    }
    if document_surface(path) == Some(surface) { return true; }
    match surface {
        Surface::Pay => path.starts_with("/assets/pay-") || path.starts_with("/api/v1/pay/"),
        Surface::Merchant => path.starts_with("/assets/merchant.")
            || matches!(path, "/api/v1/auth/email/login" | "/api/v1/auth/browser/session"
                | "/api/v1/auth/browser/logout" | "/api/v1/me")
            || (path == "/api/v1/companies" && matches!(*method, Method::GET | Method::HEAD))
            || merchant_api(method, path),
        Surface::Terminal => matches!(path, "/assets/terminal.css" | "/assets/terminal.js"
            | "/assets/terminal-receipt.css" | "/assets/terminal-receipt.js"
            | "/assets/terminal-devpad.css" | "/assets/terminal-devpad.js") || path == "/api/v1/auth/login"
            || path == "/api/v1/auth/logout" || path == "/api/v1/device/info"
            || path == "/api/v1/device/payments" || path.starts_with("/api/v1/device/payments/")
            || (path == "/api/v1/network/merchants" && matches!(*method, Method::GET | Method::HEAD))
            || terminal_credential(path),
        Surface::Developers => path == "/assets/developers.css",
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Route { Serve, Redirect(String), Deny }
fn decision(hosts: &ServiceHosts, host: &str, method: &Method, uri: &Uri) -> Route {
    let path = uri.path();
    if matches!(*method, Method::GET | Method::HEAD) {
        if path == "/" {
            if let Some(surface) = hosts.for_host(host) { return Route::Redirect(surface.home().to_owned()); }
        }
        if let Some(surface) = document_surface(path) {
            if let Some(authority) = hosts.authority(surface) {
                if authority != host {
                    // Only the path is forwarded: old/referring origins may have sensitive query parameters.
                    return Route::Redirect(format!("https://{authority}{path}"));
                }
            }
        }
    }
    if hosts.for_host(host).is_some_and(|surface| !allowed(surface, method, path)) {
        return Route::Deny;
    }
    Route::Serve
}

pub(crate) fn guard(app: &App, host: &str, method: &Method, uri: &Uri) -> Option<Response> {
    match decision(&app.services, host, method, uri) {
        Route::Serve => None,
        Route::Redirect(target) => {
            let mut r = axum::response::Redirect::temporary(&target).into_response();
            r.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
            r.headers_mut().insert(header::REFERRER_POLICY, header::HeaderValue::from_static("no-referrer"));
            Some(r)
        }
        Route::Deny => Some(StatusCode::NOT_FOUND.into_response()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hosts() -> ServiceHosts {
        ServiceHosts { pay: Some("pay.example.test".into()), merchant: Some("merchant.example.test".into()),
            terminal: Some("terminal.example.test".into()), developers: Some("dev.example.test".into()) }
    }
    fn route(host: &str, method: Method, path: &str) -> Route {
        decision(&hosts(), host, &method, &path.parse().unwrap())
    }
    #[test] fn redirects_only_safe_navigation_to_canonical_origins() {
        assert_eq!(route("bank.example.test", Method::GET, "/pay/aaaaaaaa?token=private"), Route::Redirect("https://pay.example.test/pay/aaaaaaaa".into()));
        assert_eq!(route("merchant.example.test", Method::HEAD, "/"), Route::Redirect("/merchant".into()));
        assert_eq!(route("terminal.example.test", Method::POST, "/pay/x"), Route::Deny);
        assert_eq!(route("bank.example.test", Method::GET, "/payroll"), Route::Serve);
        assert_eq!(route("terminal.example.test", Method::GET, "/developers/openapi.json"), Route::Redirect("https://dev.example.test/developers/openapi.json".into()));
    }
    #[test] fn service_origins_are_scoped() {
        assert_eq!(route("pay.example.test", Method::GET, "/mini"), Route::Deny);
        assert_eq!(route("pay.example.test", Method::GET, "/api/v1/pay/checkout/x"), Route::Serve);
        assert_eq!(route("pay.example.test", Method::POST, "/api/v1/transfers"), Route::Deny);
        assert_eq!(route("merchant.example.test", Method::GET, "/api/v1/companies"), Route::Serve);
        assert_eq!(route("merchant.example.test", Method::POST, "/api/v1/companies"), Route::Deny);
        assert_eq!(route("merchant.example.test", Method::POST, "/api/v1/network/payments/771762cb-5f8c-4365-9866-e9865436e2eb/authorize-card"), Route::Deny);
        assert_eq!(route("merchant.example.test", Method::POST, "/api/v1/network/payments/771762cb-5f8c-4365-9866-e9865436e2eb/capture"), Route::Serve);
        assert_eq!(route("terminal.example.test", Method::GET, "/api/v1/network/merchants"), Route::Serve);
        assert_eq!(route("terminal.example.test", Method::POST, "/api/v1/network/merchants"), Route::Deny);
        assert_eq!(route("terminal.example.test", Method::POST, "/api/v1/network/terminals/771762cb-5f8c-4365-9866-e9865436e2eb/credential/revoke"), Route::Serve);
        assert_eq!(route("dev.example.test", Method::GET, "/api/v1/me"), Route::Deny);
    }
    #[test] fn valid_hosts_have_no_url_syntax() {
        for h in ["pay.example.test", "localhost:8080", "127.0.0.1:8000"] { assert!(valid_authority(h)); }
        for h in ["https://example.test", "example.test:0", "example.test:99999", "example.test:", ".test", "-x.test", "a..b", "x/y", "x@y.test"] { assert!(!valid_authority(h)); }
    }
}
