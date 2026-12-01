use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::header::ContentType, transport::smtp::authentication::Credentials};

pub(crate) fn configured() -> bool {
    let user=env("SMTP_USER");let pass=env("SMTP_PASS");
    let host_ok=env("SMTP_HOST").is_some_and(|h|h.len()<=253&&h.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-')));
    let port_ok=env("SMTP_PORT").is_none_or(|p|p.parse::<u16>().is_ok_and(|n|n>0));
    let auth_ok=user.is_some()==pass.is_some();
    let from_ok=env("SMTP_FROM").or(user).is_some_and(|v|v.parse::<lettre::message::Mailbox>().is_ok());
    if !(host_ok&&port_ok&&auth_ok&&from_ok){
        tracing::warn!(event="smtp_config_invalid",host_ok,port_ok,auth_ok,from_ok,"SMTP configuration incomplete or invalid");
    }
    host_ok&&port_ok&&auth_ok&&from_ok
}
fn config_error(stage:&'static str){
    tracing::warn!(event="smtp_config_error",stage,"SMTP setup failed");
}
fn smtp_error(e:&lettre::transport::smtp::Error,stage:&'static str,purpose:&str,elapsed_ms:u64){
    use std::error::Error as _;
    let mut source=e.source();let mut io_kind=None;let mut os_code=None;
    while let Some(err)=source {
        if let Some(io)=err.downcast_ref::<std::io::Error>(){io_kind=Some(io.kind());os_code=io.raw_os_error();break;}
        source=err.source();
    }
    let status=e.status().map(|s|s.to_string()).unwrap_or_default();
    let category=if e.is_timeout(){"timeout"}else if e.is_tls(){"tls"}else if e.is_permanent(){"permanent_rejection"}else if e.is_transient(){"temporary_rejection"}else if e.is_response(){"protocol_response"}else if e.is_client(){"client_or_connection"}else{"transport"};
    tracing::warn!(event="smtp_failed",stage,purpose,category,smtp_status=%status,?io_kind,?os_code,elapsed_ms,"SMTP failure (response text redacted)");
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

pub(crate) async fn send_code(to: &str, purpose: &str, code: &str) -> Result<(), ()> {
    if !configured(){return Err(());}
    let started=std::time::Instant::now();
    let host = env("SMTP_HOST").ok_or_else(||config_error("host"))?;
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
    let recipient_domain=to.rsplit_once('@').map(|(_,d)|d).filter(|d|d.len()<=253&&d.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'))).unwrap_or("invalid");
    let from_mailbox:lettre::message::Mailbox=from.parse().map_err(|_|config_error("sender"))?;
    let sender_matches_login=user.is_empty()||from_mailbox.email.to_string().eq_ignore_ascii_case(&user);
    let mode=if tls&&port==465{"implicit_tls"}else if tls{"starttls"}else{"plain"};
    tracing::info!(event="smtp_send_start",smtp_host=%host,port,mode,purpose,recipient_domain,authenticated=!user.is_empty(),sender_matches_login,"Submitting message");
    if !sender_matches_login{tracing::warn!(event="smtp_sender_mismatch","SMTP_FROM differs from SMTP_USER; verify sender alias permissions");}
    let message = Message::builder()
        .from(from_mailbox)
        .to(to.parse().map_err(|_| config_error("recipient"))?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body)
        .map_err(|_| config_error("message_builder"))?;
    let mut builder = if tls && port==465 {
        AsyncSmtpTransport::<Tokio1Executor>::relay(&host).map_err(|e|smtp_error(&e,"tls_setup",purpose,started.elapsed().as_millis() as u64))?
    } else if tls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host).map_err(|e|smtp_error(&e,"starttls_setup",purpose,started.elapsed().as_millis() as u64))?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
    };
    builder = builder.port(port).timeout(Some(std::time::Duration::from_secs(8)));
    if !user.is_empty() { builder = builder.credentials(Credentials::new(user, pass)); }
    let mailer = builder.build();
    match tokio::time::timeout(std::time::Duration::from_secs(20),mailer.send(message)).await {
        Ok(Ok(response))=>{
            tracing::info!(event="smtp_accepted",smtp_status=%response.code(),purpose,recipient_domain,elapsed_ms=started.elapsed().as_millis() as u64,"SMTP accepted message (not a guarantee of inbox delivery)");
            Ok(())
        },
        Ok(Err(e))=>{smtp_error(&e,"send",purpose,started.elapsed().as_millis() as u64);Err(())},
        Err(_)=>{tracing::warn!(event="smtp_failed",category="total_timeout",purpose,recipient_domain,elapsed_ms=started.elapsed().as_millis() as u64,"SMTP submission exceeded 20 seconds");Err(())}
    }
}
