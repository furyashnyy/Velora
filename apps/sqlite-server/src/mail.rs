use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::header::ContentType, transport::smtp::authentication::Credentials};

pub(crate) fn configured() -> bool {
    std::env::var("SMTP_HOST").map(|v| !v.trim().is_empty()).unwrap_or(false)
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

pub(crate) async fn send_code(to: &str, purpose: &str, code: &str) -> Result<(), ()> {
    let host = env("SMTP_HOST").ok_or(())?;
    if host.len() > 253 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) { return Err(()); }
    let port: u16 = env("SMTP_PORT").and_then(|v| v.parse().ok()).filter(|v| *v > 0).unwrap_or(587);
    let user = env("SMTP_USER").unwrap_or_default();
    let pass = env("SMTP_PASS").unwrap_or_default();
    let from = env("SMTP_FROM").or_else(|| Some(user.clone())).filter(|v| v.contains('@')).ok_or(())?;
    let tls = env("SMTP_TLS").map(|v| !matches!(v.to_ascii_lowercase().as_str(), "false" | "0" | "no")).unwrap_or(true);
    let (subject, body) = if purpose == "reset" {
        ("Velora password reset", format!("Your Velora password reset code is {code}.\nIt expires in 15 minutes. If you did not ask for this, ignore the message."))
    } else {
        ("Velora confirmation code", format!("Your Velora confirmation code is {code}.\nIt expires in 15 minutes."))
    };
    let message = Message::builder()
        .from(from.parse().map_err(|_| ())?)
        .to(to.parse().map_err(|_| ())?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body)
        .map_err(|_| ())?;
    let mut builder = if tls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host).map_err(|_| ())?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
    };
    builder = builder.port(port);
    if !user.is_empty() { builder = builder.credentials(Credentials::new(user, pass)); }
    let mailer = builder.build();
    mailer.send(message).await.map_err(|e| {
        // Never log the recipient address or message body.
        tracing::warn!(error = %e, "SMTP delivery failed");
    }).map(|_| ())
}
