use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::header::ContentType, transport::smtp::authentication::Credentials};

pub(crate) fn configured() -> bool {
    let user=env("SMTP_USER");
    let pass=env("SMTP_PASS");
    env("SMTP_HOST").is_some() && user.is_some()==pass.is_some() && env("SMTP_FROM").or(user).is_some_and(|v|v.parse::<lettre::message::Mailbox>().is_ok())
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

pub(crate) async fn send_code(to: &str, purpose: &str, code: &str) -> Result<(), ()> {
    let host = env("SMTP_HOST").ok_or(())?;
    if host.len() > 253 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) { return Err(()); }
    let port: u16 = match env("SMTP_PORT") { Some(v)=>v.parse::<u16>().ok().filter(|v|*v>0).ok_or(())?,None=>587 };
    let user = env("SMTP_USER").unwrap_or_default();
    let pass = env("SMTP_PASS").unwrap_or_default();
    if user.is_empty()!=pass.is_empty(){return Err(());}
    let from = env("SMTP_FROM").or_else(|| Some(user.clone())).filter(|v| v.contains('@')).ok_or(())?;
    let tls = env("SMTP_TLS").map(|v| !matches!(v.to_ascii_lowercase().as_str(), "false" | "0" | "no")).unwrap_or(true);
    let (subject, body) = if purpose == "reset" {
        ("Velora password reset", format!("VELORA | Security\n\nPassword reset\n\n{code}\n\nThis one-time code expires in 15 minutes. Never share it with anyone. If you did not request a reset, ignore this message.\n\nVelora is a financial simulation. No real money is involved."))
    } else if purpose=="security" {
        ("Velora security confirmation",format!("VELORA | Security\n\nConfirm a sensitive account action\n\n{code}\n\nThis one-time code expires in 10 minutes. Never share it. If you did not request this action, ignore this message.\n\nVelora is a financial simulation."))
    } else {
        ("Velora confirmation code", format!("VELORA | Security\n\nConfirm your email address\n\n{code}\n\nThis one-time code expires in 15 minutes. Never share it with anyone. If you did not request this code, ignore this message.\n\nVelora is a financial simulation. No real money is involved."))
    };
    let message = Message::builder()
        .from(from.parse().map_err(|_| ())?)
        .to(to.parse().map_err(|_| ())?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body)
        .map_err(|_| ())?;
    let mut builder = if tls && port==465 {
        AsyncSmtpTransport::<Tokio1Executor>::relay(&host).map_err(|_| ())?
    } else if tls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host).map_err(|_| ())?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
    };
    builder = builder.port(port);
    if !user.is_empty() { builder = builder.credentials(Credentials::new(user, pass)); }
    let mailer = builder.build();
    mailer.send(message).await.map_err(|_| {
        // SMTP replies may contain addresses or message fragments; never log them.
        tracing::warn!("SMTP delivery failed");
    }).map(|_| ())
}
