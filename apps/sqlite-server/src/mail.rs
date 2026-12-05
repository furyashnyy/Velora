use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::MultiPart, transport::smtp::authentication::Credentials};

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

/// All mail copy is local and static; only a strictly numeric OTP enters the body.
fn code_copy(purpose: &str, code: &str) -> Option<(&'static str, String, String)> {
    if code.len()!=6 || !code.bytes().all(|c|c.is_ascii_digit()){return None;}
    let (title, instruction, expires)=match purpose{
        "password_set"=>("Установка пароля", "Введи этот код в Velora, чтобы установить пароль для входа.", "10 минут"),
        "reset"=>("Восстановление пароля", "Введи этот код в Velora, чтобы восстановить пароль.", "15 минут"),
        "security"=>("Подтверждение действия", "Введи этот код в разделе безопасности Velora.", "10 минут"),
        _=>("Подтверждение почты", "Введи этот код в Velora, чтобы подтвердить адрес почты.", "15 минут"),
    };
    let plain=format!("Velora · Безопасность\n\n{title}\n\n{instruction}\n\n{code}\n\nКод действует {expires}. Никому его не сообщай. Если ты не запрашивал код, просто проигнорируй письмо.\n\nVelora — банковский симулятор. Реальные деньги не используются.");
    let html=format!(r#"<!doctype html>
<html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title} · Velora</title></head>
<body style="margin:0;background:#eef0f4;font-family:Arial,Helvetica,sans-serif;color:#171a23">
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="background:#eef0f4"><tr><td align="center" style="padding:28px 12px">
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="max-width:520px;background:#ffffff;border:1px solid #e0e4ed;border-radius:16px">
<tr><td style="padding:24px;background:#141924;color:#ffffff;border-radius:15px 15px 0 0"><strong style="font-size:28px;letter-spacing:-1px">velora.</strong><span style="display:block;margin-top:5px;font-size:13px;color:#ccd4e2">Безопасность</span></td></tr>
<tr><td style="padding:24px"><h1 style="margin:0 0 12px;font-size:25px;line-height:1.25">{title}</h1>
<p style="margin:0 0 20px;font-size:15px;line-height:1.6;color:#424b5d">{instruction}</p>
<p style="margin:0 0 18px;padding:15px 8px;border:1px solid #ccd5ef;border-radius:10px;background:#eef2fc;color:#182748;text-align:center;font-family:Consolas,Menlo,monospace;font-weight:700;font-size:28px;letter-spacing:5px" dir="ltr">{code}</p>
<p style="margin:0;font-size:14px;line-height:1.55;color:#424b5d">Код действует {expires}. Никому его не сообщай. Если ты не запрашивал код, просто проигнорируй письмо.</p></td></tr>
<tr><td style="border-top:1px solid #e0e4ed;padding:18px 24px;color:#586278;font-size:12px;line-height:1.55">Velora — банковский симулятор. Реальные деньги не используются.</td></tr>
</table></td></tr></table>
</body></html>"#);
    Some((title,plain,html))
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
    let (title,plain,html)=code_copy(purpose,code).ok_or_else(||config_error("code_format"))?;
    let recipient_domain=to.rsplit_once('@').map(|(_,d)|d).filter(|d|d.len()<=253&&d.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'))).unwrap_or("invalid");
    let from_mailbox:lettre::message::Mailbox=from.parse().map_err(|_|config_error("sender"))?;
    let sender_matches_login=user.is_empty()||from_mailbox.email.to_string().eq_ignore_ascii_case(&user);
    let mode=if tls&&port==465{"implicit_tls"}else if tls{"starttls"}else{"plain"};
    tracing::info!(event="smtp_send_start",smtp_host=%host,port,mode,purpose,recipient_domain,authenticated=!user.is_empty(),sender_matches_login,"Submitting message");
    if !sender_matches_login{tracing::warn!(event="smtp_sender_mismatch","SMTP_FROM differs from SMTP_USER; verify sender alias permissions");}
    let message = Message::builder()
        .from(from_mailbox)
        .to(to.parse().map_err(|_| config_error("recipient"))?)
        .subject(format!("Velora · {title}"))
        .multipart(MultiPart::alternative_plain_html(plain,html))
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

// Unlike the account OTP feature, optional bulk-capable service delivery
// never allows unencrypted production SMTP. All destination data stays in memory.
pub(crate) fn notice_configured()->bool {
    env("SMTP_TLS").is_none_or(|v|!matches!(v.to_ascii_lowercase().as_str(),"false"|"0"|"no"))
        && env("SMTP_HOST").is_some()
        && configured()
}
fn notice_message(from:&str,to:&str,id:&str,title:&str,body:&str)->Result<Message,()> {
    if title.chars().any(char::is_control) || title.chars().count()>100 || body.chars().count()>1200
        || uuid::Uuid::parse_str(id).is_err() {return Err(());}
    Message::builder().from(from.parse().map_err(|_|())?).to(to.parse().map_err(|_|())?)
        .message_id(Some(format!("<notice-{id}@velora.invalid>")))
        .subject(format!("Velora · {title}"))
        // Plain ASCII is the MIME default if the charset is omitted; mark
        // campaign text explicitly so Russian and all other UTF-8 render intact.
        .header(lettre::message::header::ContentType::TEXT_PLAIN)
        .body(format!("{body}\n\nVelora — банковский симулятор.\nНе отправляйте в ответ пароли или реквизиты."))
        .map_err(|_|())
}
async fn submit_notice(transport:&AsyncSmtpTransport<Tokio1Executor>,message:Message)->crate::control_notice_delivery::Outcome {
    use crate::control_notice_delivery::Outcome;
    match tokio::time::timeout(std::time::Duration::from_secs(20),transport.send(message)).await {
        Ok(Ok(_))=>Outcome::Accepted,
        Ok(Err(e)) if e.is_transient()=>Outcome::Retry(60),
        Ok(Err(e)) if e.is_permanent()=>Outcome::Rejected,
        _=>Outcome::Unknown
    }
}
pub(crate) async fn send_notice(to:&str,id:&str,title:&str,body:&str)->crate::control_notice_delivery::Outcome {
    use crate::control_notice_delivery::Outcome;
    if !notice_configured(){return Outcome::Rejected;}
    let Some(host)=env("SMTP_HOST") else { return Outcome::Rejected; };
    let port=env("SMTP_PORT").and_then(|v|v.parse::<u16>().ok()).unwrap_or(587);
    let username=env("SMTP_USER");
    let password=env("SMTP_PASS");
    let Some(from)=env("SMTP_FROM").or_else(||username.clone()) else {return Outcome::Rejected;};
    let Ok(message)=notice_message(&from,to,id,title,body) else {return Outcome::Rejected;};
    let builder=if port==465{
        AsyncSmtpTransport::<Tokio1Executor>::relay(&host)
    }else{
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
    };
    let Ok(builder)=builder else {return Outcome::Rejected;};
    let mut builder=builder.port(port).timeout(Some(std::time::Duration::from_secs(8)));
    // A test-built server can trust only its ephemeral loopback CA for this relay.
    #[cfg(test)]
    if let Some(ca_file)=std::env::var_os("VELORA_TEST_NOTICE_CA"){
        use lettre::transport::smtp::client::{Certificate,CertificateStore,Tls,TlsParameters};
        assert_eq!(host,"127.0.0.1");
        let root=Certificate::from_pem(&std::fs::read(ca_file).unwrap()).unwrap();
        let tls=TlsParameters::builder(host).certificate_store(CertificateStore::None).add_root_certificate(root).build().unwrap();
        let local_port:u16=std::env::var("VELORA_TEST_SMTP_NOTICE_PORT").unwrap().parse().unwrap();
        assert!(local_port>1024);
        builder=builder.port(local_port).tls(if port==465{Tls::Wrapper(tls)}else{Tls::Required(tls)});
    }
    if let (Some(u),Some(p))=(username,password){builder=builder.credentials(Credentials::new(u,p));}
    submit_notice(&builder.build(),message).await
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_are_local_and_match_the_code_purpose() {
        for (purpose,subject,ttl) in [("password_set","Установка пароля","10 минут"),
            ("security","Подтверждение действия","10 минут"),("reset","Восстановление пароля","15 минут"),
            ("verify","Подтверждение почты","15 минут")] {
            let (title,plain,html)=code_copy(purpose,"012345").unwrap();
            assert_eq!(title,subject);
            assert!(plain.contains("\n012345\n") && plain.contains(ttl));
            assert!(html.contains(">012345</p>") && html.contains(ttl));
            assert!(!html.contains("src=") && !html.contains("href=") && !html.contains("<script"));
        }
        assert!(code_copy("security","<12345").is_none());
        assert!(code_copy("security","1234").is_none());
    }
}

#[cfg(test)]
#[tokio::test]
async fn service_notice_to_local_disposable_smtp_fixture() {
    use tokio::io::{AsyncBufReadExt,AsyncWriteExt,BufReader};
    use crate::control_notice_delivery::Outcome;
    let fixture=tokio::net::TcpListener::bind(("127.0.0.1",0)).await.unwrap();
    let port=fixture.local_addr().unwrap().port();
    let server=tokio::spawn(async move {
        let (socket,peer)=fixture.accept().await.unwrap();
        assert!(peer.ip().is_loopback());
        let (read,mut send)=socket.into_split();
        let mut read=BufReader::new(read);
        send.write_all(b"220 localhost fixture\r\n").await.unwrap();
        for expected in ["EHLO","MAIL FROM:<admin@example.test>","RCPT TO:<recipient@example.test>","DATA"] {
            let mut line=String::new();
            read.read_line(&mut line).await.unwrap();
            assert!(line.starts_with(expected),"unexpected fixture command: {line}");
            send.write_all(if expected=="DATA"{b"354 Start message\r\n"}else{b"250 OK\r\n"}).await.unwrap();
        }
        let mut content=String::new();
        loop {
            let mut line=String::new();
            assert!(read.read_line(&mut line).await.unwrap()>0);
            if line==".\r\n"{break;}
            content.push_str(&line);
        }
        let (headers,encoded)=content.split_once("\r\n\r\n").unwrap();
        assert!(headers.contains("@velora.invalid>"));
        let decoded=if headers.to_ascii_lowercase().contains("content-transfer-encoding: base64") {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(encoded.replace(|c:char|c.is_ascii_whitespace(),"")).unwrap()
        } else { encoded.as_bytes().to_vec() };
        assert!(std::str::from_utf8(&decoded).unwrap().contains("Demo notice body."));
        send.write_all(b"250 Accepted\r\n").await.unwrap();
        let mut line=String::new();
        read.read_line(&mut line).await.unwrap();
        if line.starts_with("QUIT"){send.write_all(b"221 Bye\r\n").await.unwrap();}
    });
    let id=uuid::Uuid::new_v4().to_string();
    assert!(notice_message("admin@example.test","recipient@example.test",&id,"Inject\r\nCc: no","body").is_err());
    let message=notice_message("admin@example.test","recipient@example.test",&id,"Service notice","Demo notice body.").unwrap();
    // Only the fixture deliberately permits cleartext. Production send_notice
    // enforces implicit TLS or mandatory STARTTLS and fixed trusted SMTP config.
    let transport=AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1").port(port).build();
    assert!(matches!(submit_notice(&transport,message).await,Outcome::Accepted));
    tokio::time::timeout(std::time::Duration::from_secs(5),server).await.unwrap().unwrap();
}
