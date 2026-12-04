use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirm { telegram_id:String }
use reqwest::Client;
pub(crate) fn configured() -> bool { bot_token().is_some() }
pub(crate) fn bot_token() -> Option<String> {
    let s=std::env::var("TELEGRAM_BOT_TOKEN").ok()?;
    let (a,b)=s.split_once(':')?;
    if a.is_empty() || !a.bytes().all(|c|c.is_ascii_digit()) || b.len()<20 || b.len()>100 || !b.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_')) {return None;}
    Some(s)
}
fn private_message(update:&Value) -> Option<(i64,&str)> {
    let m=update.get("message")?; let chat=m.get("chat")?; let from=m.get("from")?;
    let id=chat.get("id")?.as_i64()?;
    if id<=0 || chat.get("type")?.as_str()? != "private" || from.get("id")?.as_i64()? != id || from.get("is_bot")?.as_bool()? { return None; }
    let date=m.get("date")?.as_u64()?;
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if date>now.saturating_add(60) || now.saturating_sub(date)>600 {return None;}
    Some((id,m.get("text")?.as_str()?))
}
static PUBLIC_BOT_NAME:std::sync::OnceLock<String>=std::sync::OnceLock::new();

pub(crate) fn pay_chat_link(id:Uuid)->Option<String>{
    let username=PUBLIC_BOT_NAME.get()?;
    Some(format!("https://t.me/{username}?start=pay_{id}"))
}
async fn pay_command_markup(app:&App,text:&str)->Option<Value>{
    let base=mini::fast_pay_url(app).await?;
    let mut words=text.split_whitespace();
    words.next();
    let (label,url)=match words.next(){
        None=>("Сканировать QR",base),
        Some(raw)=>{
            let id=Uuid::parse_str(raw).ok()?;
            if raw!=id.to_string() || words.next().is_some(){return None;}
            ("Открыть счёт",format!("{base}&invoice={id}"))
        }
    };
    Some(json!({"inline_keyboard":[[{"text":label,"web_app":{"url":url}}]]}))
}
async fn reply(app:&App,id:i64,text:&str) -> Api<String> {
    let mut words=text.split_whitespace(); let cmd=words.next().unwrap_or("");
    if cmd=="/id"{return Ok(format!("Ваш Telegram ID: {id}"));}
    if cmd=="/start" || cmd=="/help" {
        return Ok("Velora — симуляция банка.\n\nОстатки, уведомления и Mini App — кнопками ниже.\nТолько вымышленные деньги, никаких реальных счетов.\n\nКоманда /id покажет ваш Telegram ID.\nНикогда не отправляйте пароли и настоящие реквизиты.".into());
    }
    if cmd=="/pay" {
        if words.next().is_some(){
            return Ok(if pay_command_markup(app,text).await.is_some(){"Откройте счёт и проверьте продавца и сумму перед подтверждением."}else{"Не удалось открыть счёт. Проверьте команду или отправьте /pay для сканирования QR."}.into());
        }
        return Ok(if mini::fast_pay_url(app).await.is_some(){
            "Откройте сканер, наведите камеру на QR Velora Fast Pay и проверьте сумму и продавца перед подтверждением. Только виртуальные VLR.".into()
        }else{"Сканер Velora Fast Pay пока недоступен.".into()});
    }
    if cmd=="/app" {
        return Ok(if mini::launch_url(app).is_some(){"Откройте Mini App кнопкой ниже. Войдите в свой аккаунт. Переводы и платежи доступны после подтверждения доступа к банку.".into()}else{"Mini App не настроен сервером.".into()});
    }
    if cmd=="/link" {

        let t=words.next().filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()));
        if let Some(t)=t.filter(|_|words.next().is_none()) {
            let ok=core::telegram::claim(&app.db,id,t).await?;
            if ok {return Ok(format!("Подтвердите привязку в веб-банке. Ваш Telegram ID: {id}. Код больше никому не отправляйте."));}
        }
        return Ok("Код недействителен, уже использован или истёк. Создайте новый в веб-банке.".into());
    }
    if cmd=="/balance" || cmd=="/notifications" {

        let v=core::telegram::summary(&app.db,id).await?;
        let Some(v)=v else {return Ok("Сначала привяжите Telegram в профиле веб-банка.".into());};
        if cmd=="/notifications" {return Ok(format!("Непрочитанные уведомления: {}. Подробности в веб-банке.",v["unread"].as_i64().unwrap_or(0)));}
        let mut lines=vec!["SIMULATION · НЕ НАСТОЯЩИЕ ДЕНЬГИ".to_owned(),"Доступные остатки по валютам:".into()];
        if let Some(a)=v["accounts"].as_array(){for x in a {if let (Some(c),Some(n))=(x["currency"].as_str(),x["amount_minor"].as_str().and_then(|s|s.parse::<i128>().ok())){lines.push(format!("{}: {}{}.{:02}",c.trim_start_matches("SIM:"),if n<0{"−"}else{""},n.unsigned_abs()/100,n.unsigned_abs()%100));}}}
        return Ok(lines.join("\n"));
    }
    Ok("Velora — симуляция банка.\n\nОстатки, уведомления и Mini App доступны кнопками.\n\nНикогда не отправляйте пароли и настоящие реквизиты.".into())
}
async fn menu_markup(app:&App,id:i64)->Value {
    let mut rows=vec![
        json!([{"text":"Баланс","callback_data":"v:balance"},{"text":"Уведомления","callback_data":"v:notifications"}]),
        json!([{"text":"Помощь","callback_data":"v:help"}]),
    ];
    if let Some(url)=mini::launch_url(app){rows.push(json!([{"text":"Открыть Velora","web_app":{"url":url}}]));}
    if let Some(url)=mini::fast_pay_url(app).await{rows.push(json!([{"text":"Velora Fast Pay · Сканировать QR","web_app":{"url":url}}]));}
    if control_center::mini_launch_url(app).is_some() && control_mini_access::eligible_telegram(app,id).await {
        if let Some(url)=mini::launch_url(app) {
            rows.push(json!([{"text":"Консоль управления","web_app":{"url":format!("{url}?view=control")}}]));
        }
    }
    json!({"inline_keyboard":rows})
}
fn app_markup(app:&App)->Value {
    match mini::launch_url(app){Some(url)=>json!({"inline_keyboard":[[{"text":"Открыть Velora","web_app":{"url":url}}]]}),None=>json!({"inline_keyboard":[]})}
}
fn callback_update(update:&Value)->Option<(i64,String,String,i64)> {
    let cb=update.get("callback_query")?;
    let from=cb.get("from")?;
    let id=from.get("id")?.as_i64()?;
    if id<=0 || from.get("is_bot")?.as_bool()? {return None;}
    let msg=cb.get("message")?;
    let chat=msg.get("chat")?;
    if chat.get("id")?.as_i64()? != id || chat.get("type")?.as_str()? != "private" {return None;}
    let date=msg.get("date")?.as_u64()?;
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    // Callback identity is supplied by Telegram; old menu messages stay usable.
    // Still reject impossible future dates.
    if date>now.saturating_add(60) {return None;}
    let data=cb.get("data")?.as_str()?;
    if data.is_empty() || data.len()>64 {return None;}
    if data.starts_with("a:do:")||matches!(data,"a:run"|"a:cleanup"|"a:purge"){
        let changed=msg.get("edit_date").and_then(Value::as_u64).unwrap_or(date);
        if changed>now.saturating_add(60)||now.saturating_sub(changed)>600{return None;}
    }
    let cid=cb.get("id")?.as_str()?;
    if cid.is_empty() || cid.len()>128 {return None;}
    let mid=msg.get("message_id")?.as_i64()?;
    Some((id,data.to_owned(),cid.to_owned(),mid))
}
// Only finite known error classes reach logs. Never include a reqwest URL or Telegram body.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum BotFailure { Transport, InvalidResponse, Unauthorized, Conflict, RateLimit(u64), Other }
fn api_failure(status:u16,body:&Value)->BotFailure {
    match body["error_code"].as_u64().unwrap_or(status as u64) {
        401|403=>BotFailure::Unauthorized,
        409=>BotFailure::Conflict,
        429=>BotFailure::RateLimit(body["parameters"]["retry_after"].as_u64().unwrap_or(30).clamp(1,3600)),
        _=>BotFailure::Other,
    }
}
async fn bot_call(client:&Client,base:&str,method:&str,payload:Value)->Result<Value,BotFailure> {
    let mut response=client.post(format!("{base}/{method}")).json(&payload).send().await.map_err(|_|BotFailure::Transport)?;
    let status=response.status();
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|BotFailure::Transport)? {
        if bytes.len().saturating_add(chunk.len())>1024*1024{return Err(BotFailure::InvalidResponse);}
        bytes.extend_from_slice(&chunk);
    }
    let body:Value=serde_json::from_slice(&bytes).map_err(|_|if status.is_success(){BotFailure::InvalidResponse}else{api_failure(status.as_u16(),&Value::Null)})?;
    if !status.is_success() || body["ok"]!=true{return Err(api_failure(status.as_u16(),&body));}
    body.get("result").cloned().ok_or(BotFailure::InvalidResponse)
}
fn notice_payload(id:i64,title:&str,body:&str)->Value {
    // No parse_mode and no URL previews: handle operator text literally.
    json!({"chat_id":id,"text":format!("Velora · {title}\n\n{body}"),"protect_content":true,
        "link_preview_options":{"is_disabled":true}})
}
async fn notice_via<F, Fut>(id:i64,title:&str,body:&str,send:F)->crate::control_notice_delivery::Outcome
where F: FnOnce(Value)->Fut, Fut: std::future::Future<Output=Result<Value,BotFailure>> {
    use crate::control_notice_delivery::Outcome;
    if id<=0 { return Outcome::Rejected; }
    match send(notice_payload(id,title,body)).await {
        Ok(_)=>Outcome::Accepted,
        Err(BotFailure::RateLimit(delay))=>Outcome::Retry(delay),
        Err(BotFailure::Unauthorized)=>Outcome::Rejected,
        Err(_)=>Outcome::Unknown,
    }
}
pub(crate) async fn send_notice(client:&Client,id:i64,title:&str,body:&str)->crate::control_notice_delivery::Outcome {
    let Some(token)=bot_token() else { return crate::control_notice_delivery::Outcome::Rejected; };
    let base=format!("https://api.telegram.org/bot{token}");
    #[cfg(test)]
    let base=match std::env::var("VELORA_TEST_TELEGRAM_NOTICE_PORT"){
        Ok(port)=>format!("https://127.0.0.1:{}/bot{token}",port.parse::<u16>().unwrap()),
        Err(_)=>base,
    };
    notice_via(id,title,body,|payload|bot_call(client,&base,"sendMessage",payload)).await
}

fn retry_delay(err:BotFailure,backoff:u64)->u64 {
    match err {BotFailure::RateLimit(n)=>n.max(backoff),BotFailure::Conflict=>60.max(backoff),_=>backoff}
}
fn normalized_command(text:&str,username:&str)->Option<String> {
    let mut parts=text.splitn(2,char::is_whitespace);
    let command=parts.next()?;
    if !command.starts_with('/') {return Some(text.to_owned());}
    let command=if let Some((cmd,target))=command.split_once('@') {
        if !target.eq_ignore_ascii_case(username){return None;} cmd
    }else{command};
    let argument=parts.next();
    if command=="/start" {
        if let Some(invoice)=argument.and_then(|v|v.strip_prefix("pay_")) {
            if Uuid::parse_str(invoice).is_ok_and(|id|id.to_string()==invoice){
                return Some(format!("/pay {invoice}"));
            }
            return None;
        }
    }
    Some(match argument{Some(rest)=>format!("{command} {rest}"),None=>command.to_owned()})
}
pub(crate) fn spawn(app:App) {
    if std::env::var("VELORA_TELEGRAM_POLLING").ok().as_deref()==Some("0"){return;}
    let Some(token)=bot_token() else {return;};
    tokio::spawn(async move {
        let Ok(client)=Client::builder().no_proxy().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(40)).redirect(reqwest::redirect::Policy::none()).build() else {tracing::error!("Telegram client initialization failed");return;};
        let base=format!("https://api.telegram.org/bot{token}");
        let mut backoff=2u64;
        let username=loop {
            match bot_call(&client,&base,"getMe",json!({})).await {
                Ok(v) if v["is_bot"]==true && v["username"].as_str().is_some()=>break v["username"].as_str().unwrap_or_default().to_owned(),
                Err(BotFailure::Unauthorized)=>{tracing::error!("Telegram token rejected; worker stopped");return;}
                result=>{let error=result.err().unwrap_or(BotFailure::InvalidResponse);tracing::warn!(?error,"Telegram identity check failed");tokio::time::sleep(Duration::from_secs(retry_delay(error,backoff))).await;backoff=(backoff*2).min(60);}
            }
        };
        if (5..=32).contains(&username.len()) && username.bytes().all(|c|c.is_ascii_alphanumeric() || c==b'_'){
            let _=PUBLIC_BOT_NAME.set(username.clone());
        }
        match bot_call(&client,&base,"getWebhookInfo",json!({})).await {
            Ok(v) if v["url"].as_str()==Some("")=>{},
            Ok(_)=>{tracing::error!("Telegram webhook configured; polling disabled (webhook unchanged)");return;},
            Err(e)=>{tracing::warn!(?e,"Telegram webhook preflight unavailable; polling will report conflicts");}
        }
        tracing::info!("Telegram polling started");
        let mut offset=0i64;backoff=2;
        loop {
            let response=bot_call(&client,&base,"getUpdates",json!({"offset":offset,"timeout":25,"limit":20,"allowed_updates":["message","callback_query"]})).await;
            let updates=match response {
                Ok(v) if v.is_array()=>v,
                Err(BotFailure::Unauthorized)=>{tracing::error!("Telegram authorization rejected; worker stopped");return;},
                other=>{let error=other.err().unwrap_or(BotFailure::InvalidResponse);tracing::warn!(?error,"Telegram polling unavailable");tokio::time::sleep(Duration::from_secs(retry_delay(error,backoff))).await;backoff=(backoff*2).min(60);continue;}
            };
            backoff=2;
            if let Some(items)=updates.as_array(){for update in items {
                let Some(uid)=update["update_id"].as_i64().filter(|v|*v>=0) else {continue;};
                if uid<offset {continue;}
                offset=uid.saturating_add(1);
                if let Some((id,data,cid,mid))=callback_update(update) {
                    let _=bot_call(&client,&base,"answerCallbackQuery",json!({"callback_query_id":cid})).await;
                    let (answer,markup)=match data.as_str() {
                        "v:menu"=>("Velora — симуляция банка.\n\nВыберите действие кнопками ниже.".to_owned(),menu_markup(&app,id).await),
                        "v:balance"=>(reply(&app,id,"/balance").await.unwrap_or_else(|_|"Команда временно недоступна.".into()),menu_markup(&app,id).await),
                        "v:notifications"=>(reply(&app,id,"/notifications").await.unwrap_or_else(|_|"Команда временно недоступна.".into()),menu_markup(&app,id).await),
                        "v:help"=>(reply(&app,id,"/help").await.unwrap_or_else(|_|"Команда временно недоступна.".into()),menu_markup(&app,id).await),
                        _=>("Кнопка устарела. Откройте меню заново.".into(),menu_markup(&app,id).await),
                    };
                    let answer:String=answer.chars().take(4000).collect();
                    let edit=json!({"chat_id":id,"message_id":mid,"text":answer,"reply_markup":markup,"protect_content":std::env::var("TELEGRAM_PROTECT_CONTENT").is_ok_and(|v|v.eq_ignore_ascii_case("true")||v=="1")});
                    if bot_call(&client,&base,"editMessageText",edit).await.is_ok(){tracing::info!("Telegram panel updated");}
                    else {
                        let payload=json!({"chat_id":id,"text":answer,"protect_content":std::env::var("TELEGRAM_PROTECT_CONTENT").is_ok_and(|v|v.eq_ignore_ascii_case("true")||v=="1"),"reply_markup":markup});
                        match bot_call(&client,&base,"sendMessage",payload).await {
                            Ok(_)=>tracing::info!("Telegram reply delivered"),
                            Err(e)=>tracing::warn!(?e,"Telegram reply not confirmed (no ambiguous resend)"),
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(1100)).await;
                    continue;
                }
                let Some((id,text))=private_message(update) else {continue;};
                // Do not log user messages or command arguments (link codes, credentials).
                let command=match text.split_whitespace().next().unwrap_or(""){"/start"=>"start","/help"=>"help","/pay"=>"fast_pay","/balance"=>"balance","/accounts"=>"accounts","/notifications"=>"notifications","/link"=>"link","/unlink"=>"unlink",_=>"other"};
                tracing::info!(event="telegram_command",telegram_user_id=id,command,"Telegram private command");
                let Some(text)=normalized_command(text,&username) else {continue;};
                let answer=match reply(&app,id,&text).await {
                    Ok(answer)=>answer,
                    Err(e)=>{tracing::warn!(telegram_user_id=id,command,status=e.0.as_u16(),error=e.1,"Telegram command failed");"Команда временно недоступна. Попробуйте позже.".into()}
                };
                // Bound messages by characters; no incoming text or user IDs are logged here.
                let answer:String=answer.chars().take(4000).collect();
                let mut payload=json!({"chat_id":id,"text":answer,"protect_content":std::env::var("TELEGRAM_PROTECT_CONTENT").is_ok_and(|v|v.eq_ignore_ascii_case("true")||v=="1")});
                let key=text.split_whitespace().next().unwrap_or("");
                let markup=if matches!(key,"/start"|"/help"|"/id"){Some(menu_markup(&app,id).await)}else if key=="/app"{Some(app_markup(&app))}else if key=="/pay"{pay_command_markup(&app,&text).await}else{None};
                if let Some(markup)=markup{payload["reply_markup"]=markup;}
                match bot_call(&client,&base,"sendMessage",payload).await {
                    Ok(_)=>tracing::info!("Telegram reply delivered"),
                    Err(e)=>{tracing::warn!(?e,"Telegram reply not confirmed (no ambiguous resend)");if let BotFailure::RateLimit(n)=e{tokio::time::sleep(Duration::from_secs(n)).await;}}
                }
                tokio::time::sleep(Duration::from_millis(1100)).await;
            }}
        }
    });
}
#[cfg(test)]
mod tests {use super::*;#[test] fn rejects_groups_and_forged_sender(){let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();let mut v=json!({"message":{"chat":{"id":12,"type":"private"},"from":{"id":12,"is_bot":false},"date":now,"text":"/help"}});assert_eq!(private_message(&v),Some((12,"/help")));v["message"]["from"]["id"]=json!(13);assert!(private_message(&v).is_none());v["message"]["from"]["id"]=json!(12);v["message"]["chat"]["type"]=json!("group");assert!(private_message(&v).is_none());}
#[test] fn rejects_foreign_callbacks(){let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();let mut v=json!({"callback_query":{"id":"cb-1","from":{"id":12,"is_bot":false},"message":{"message_id":1,"chat":{"id":12,"type":"private"},"date":now},"data":"v:balance"}});assert!(callback_update(&v).is_some());v["callback_query"]["from"]["id"]=json!(13);assert!(callback_update(&v).is_none());v["callback_query"]["from"]["id"]=json!(12);v["callback_query"]["message"]["chat"]["type"]=json!("group");assert!(callback_update(&v).is_none());v["callback_query"]["message"]["chat"]["type"]=json!("private");v["callback_query"]["data"]=json!("x".repeat(65));assert!(callback_update(&v).is_none());}}

#[cfg(test)]
mod transport_tests {
    use super::*;
    #[test] fn bot_api_failure_classes(){
        assert_eq!(api_failure(401,&Value::Null),BotFailure::Unauthorized);
        assert_eq!(api_failure(409,&Value::Null),BotFailure::Conflict);
        assert_eq!(api_failure(429,&json!({"parameters":{"retry_after":120}})),BotFailure::RateLimit(120));
        assert_eq!(retry_delay(BotFailure::RateLimit(120),2),120);
        assert_eq!(retry_delay(BotFailure::Conflict,2),60);
    }
    #[test] fn invoice_start_payload_is_scoped_to_the_same_order(){
        let id=Uuid::new_v4();
        assert_eq!(normalized_command(&format!("/start pay_{id}"),"fixturebot"),Some(format!("/pay {id}")));
        assert!(normalized_command("/start pay_https://example.test/","fixturebot").is_none());
        assert!(normalized_command(&format!("/start pay_{id} extra"),"fixturebot").is_none());
    }
    #[test] fn scoped_commands(){
        assert_eq!(normalized_command("/help@VeloraBot","velorabot").as_deref(),Some("/help"));
        assert_eq!(normalized_command("/link@VeloraBot abc","velorabot").as_deref(),Some("/link abc"));
        assert!(normalized_command("/help@AnotherBot","velorabot").is_none());
    }

}


pub(crate) async fn status(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
let mut v=core::telegram::status(&app.db,&session_hash(&h)?).await?;v["enabled"]=json!(configured());Ok(Json(v))
}
pub(crate) async fn begin(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
if !configured(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"telegram_disabled"));}Ok(Json(core::telegram::begin(&app.db,&session_hash(&h)?).await?))
}
pub(crate) async fn confirm(State(app): State<App>, h: HeaderMap, Json(b): Json<Confirm>) -> Api<Json<Value>> {
if !configured(){return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE,"telegram_disabled"));}core::telegram::confirm(&app.db,&session_hash(&h)?,b.telegram_id.parse::<i64>().map_err(|_|bad("invalid_telegram_id"))?).await?;ok()
}
pub(crate) async fn unlink(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
core::telegram::unlink(&app.db,&session_hash(&h)?).await?;ok()
}

#[cfg(test)]
#[tokio::test]
async fn control_notice_test_never_calls_telegram_transport() {
    use crate::control_notice_delivery::Outcome;
    let accepted=notice_via(12345678,"Demo","<b>literal</b> https://example.test/",|input|async move{
        assert_eq!(input["chat_id"],12345678);
        assert!(input["text"].as_str().unwrap().contains("<b>literal</b>"));
        assert!(input.get("parse_mode").is_none());
        assert_eq!(input["link_preview_options"]["is_disabled"],true);
        Ok(json!({"message_id":1}))
    }).await;
    assert!(matches!(accepted,Outcome::Accepted));
    let limited=notice_via(12345678,"Demo","Message",|_|async{Err(BotFailure::RateLimit(90))}).await;
    assert!(matches!(limited,Outcome::Retry(90)));
    let uncertain=notice_via(12345678,"Demo","Message",|_|async{Err(BotFailure::Transport)}).await;
    assert!(matches!(uncertain,Outcome::Unknown));
}
