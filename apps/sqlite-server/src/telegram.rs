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
#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel { Home, Balance, Activity, Help }

impl Panel {
    fn callback(data: &str) -> Self {
        match data {
            "v:balance" => Self::Balance,
            "v:notifications" => Self::Activity, // already-sent menus remain usable
            "v:help" => Self::Help,
            _ => Self::Home,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Home => "Velora",
            Self::Balance => "Баланс",
            Self::Activity => "Уведомления",
            Self::Help => "Как пользоваться Velora",
        }
    }
}

fn action(text: &str, data: &str) -> Value {
    json!({"text":text,"callback_data":data})
}

fn open_app(text: &str, url: &str, primary: bool) -> Value {
    let mut button = json!({"text":text,"web_app":{"url":url}});
    if primary { button["style"] = json!("primary"); }
    button
}

fn panel_keyboard(panel: Panel, bank: Option<&str>, qr: Option<&str>, admin: Option<&str>) -> Value {
    let mut rows = Vec::new();
    if let Some(url) = bank { rows.push(vec![open_app("Открыть банк", url, true)]); }
    match panel {
        Panel::Home => {
            if let Some(url) = qr { rows.push(vec![open_app("Сканировать QR · Fast Pay", url, false)]); }
            rows.push(vec![action("Баланс", "v:balance"), action("Уведомления", "v:notifications")]);
            rows.push(vec![action("Как это работает", "v:help")]);
            if let Some(url) = admin { rows.push(vec![open_app("Админ-панель", url, false)]); }
        }
        Panel::Balance => rows.push(vec![action("‹ В меню", "v:menu"), action("Обновить", "v:balance")]),
        Panel::Activity => rows.push(vec![action("‹ В меню", "v:menu"), action("Обновить", "v:notifications")]),
        Panel::Help => rows.push(vec![action("‹ В меню", "v:menu")]),
    }
    json!({"inline_keyboard":rows})
}

async fn bank_panel(app: &App, id: i64, panel: Panel) -> (String, Value) {
    let bank = mini::launch_url(app);
    let qr = if panel == Panel::Home { mini::fast_pay_url(app).await } else { None };
    let admin = if panel == Panel::Home && control_center::mini_launch_url(app).is_some()
        && control_mini_access::eligible_telegram(app, id).await {
        bank.as_ref().map(|url| format!("{url}?view=control"))
    } else { None };
    let destination = if panel == Panel::Activity {
        bank.as_ref().map(|url| format!("{url}?view=notifications"))
    } else { bank };
    let mut keyboard = panel_keyboard(panel, destination.as_deref(), qr.as_deref(), admin.as_deref());
    if panel == Panel::Activity && destination.is_some() {
        keyboard["inline_keyboard"][0][0]["text"] = json!("Открыть уведомления");
    }
    let body = match panel {
        Panel::Home if destination.is_none() =>
            "Банк в Telegram пока недоступен. Остатки и уведомления привязанного аккаунта можно посмотреть ниже.\n\nТолько виртуальные средства.".to_owned(),
        Panel::Home =>
            "Счета, карты и переводы в Telegram. Для оплаты открой QR-сканер Fast Pay.\n\nТолько виртуальные средства.".to_owned(),
        Panel::Help =>
            "Вход: открой банк и подтверди почту. Уже есть аккаунт? Привяжи Telegram в веб-банке: Профиль → Telegram.\n\nОплата: открой сканер Fast Pay, наведи камеру на QR и проверь продавца и сумму.\n\nНе отправляй в чат пароли и банковские реквизиты.".to_owned(),
        Panel::Activity | Panel::Balance => match core::telegram::summary(&app.db, id).await {
            Ok(Some(summary)) if panel == Panel::Activity => {
                let unread = summary["unread"].as_u64().unwrap_or(0);
                if unread == 0 { "Новых уведомлений нет.".to_owned() }
                else { format!("Непрочитанных: {unread}.\n\nПодробности доступны в банке.") }
            }
            Ok(Some(summary)) => balance_text(&summary),
            Ok(None) => "Для просмотра привяжи Telegram в веб-банке: Профиль → Telegram.".to_owned(),
            Err(core::Error::RateLimited) => "Слишком много обновлений. Попробуй немного позже.".to_owned(),
            Err(_) => "Не удалось загрузить данные. Попробуй ещё раз.".to_owned(),
        },
    };
    (format!("{}\n\n{body}", panel.title()), keyboard)
}

fn balance_text(summary: &Value) -> String {
    let mut entries = summary["accounts"].as_array().into_iter().flatten().filter_map(|row| {
        let code = row["currency"].as_str()?.trim_start_matches("SIM:");
        if code.is_empty() || code.len() > 12 || !code.bytes().all(|c| c.is_ascii_uppercase()) {
            return None;
        }
        let amount = row["amount_minor"].as_str()?.parse::<i128>().ok()?;
        let magnitude = amount.unsigned_abs();
        let whole = (magnitude / 100).to_string();
        let grouped: Vec<&str> = whole.as_bytes().rchunks(3)
            .map(|s| std::str::from_utf8(s).expect("decimal digits")).collect();
        let whole = grouped.iter().rev().copied().collect::<Vec<_>>().join("\u{00a0}");
        Some(format!("{code}   {}{whole},{:02}", if amount < 0 {"−"} else {""}, magnitude % 100))
    });
    let rows: Vec<_> = entries.by_ref().take(8).collect();
    if rows.is_empty() { return "На счетах пока нет остатков.".to_owned(); }
    let tail = if entries.next().is_some() { "\n\nОстальные валюты смотри в банке." } else { "" };
    format!("{}\n\nВиртуальные средства.{tail}", rows.join("\n"))
}

fn commands() -> Value {
    json!([
        {"command":"menu","description":"Главное меню Velora"},
        {"command":"app","description":"Открыть банк"},
        {"command":"pay","description":"Сканировать QR Fast Pay"},
        {"command":"balance","description":"Посмотреть баланс"},
        {"command":"notifications","description":"Непрочитанные уведомления"},
        {"command":"help","description":"Помощь с входом и оплатой"}
    ])
}

fn panel_payload(id: i64, answer: &str, markup: Option<Value>) -> Value {
    let title_len = answer.lines().next().unwrap_or("").encode_utf16().count();
    let mut payload = json!({"chat_id":id,"text":answer,
        "entities": [{"type":"bold","offset":0,"length":title_len}],
        "link_preview_options":{"is_disabled":true}});
    if let Some(markup) = markup { payload["reply_markup"] = markup; }
    payload
}

fn protect_messages(payload: &mut Value) {
    payload["protect_content"] = json!(std::env::var("TELEGRAM_PROTECT_CONTENT")
        .is_ok_and(|v| v.eq_ignore_ascii_case("true") || v == "1"));
}

async fn reply(app: &App, id: i64, text: &str) -> Api<(String, Option<Value>)> {
    let mut words = text.split_whitespace();
    let command = words.next().unwrap_or("");
    let panel = match command {
        "/start" | "/menu" => Some(Panel::Home),
        "/help" => Some(Panel::Help),
        "/balance" | "/accounts" => Some(Panel::Balance),
        "/notifications" => Some(Panel::Activity),
        _ => None,
    };
    if let Some(panel) = panel {
        let (body, markup) = bank_panel(app, id, panel).await;
        return Ok((body, Some(markup)));
    }
    let back = json!({"inline_keyboard":[[action("‹ В меню","v:menu")]]});
    match command {
        "/app" => {
            let Some(url) = mini::launch_url(app) else {
                return Ok(("Velora\n\nMini App пока недоступен.".into(), Some(back)));
            };
            Ok(("Velora\n\nСчета, карты и переводы в Mini App.".into(),
                Some(json!({"inline_keyboard":[[open_app("Открыть банк",&url,true)],[action("‹ В меню","v:menu")]]}))))
        }
        "/pay" => {
            let invoice = words.next().is_some();
            let Some(mut markup) = pay_command_markup(app,text).await else {
                return Ok(("Velora Fast Pay\n\nНе удалось открыть сканер или счёт. Проверь ссылку либо вернись в меню.".into(), Some(back)));
            };
            if let Some(rows) = markup["inline_keyboard"].as_array_mut() {
                rows.push(json!([action("‹ В меню","v:menu")]));
            }
            let copy = if invoice { "Проверь продавца и сумму перед подтверждением." }
                else { "Наведи камеру на QR и проверь продавца и сумму. Только виртуальные средства." };
            Ok((format!("Velora Fast Pay\n\n{copy}"), Some(markup)))
        }
        "/link" => {
            let token = words.next().filter(|s| s.len()==64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .filter(|_|words.next().is_none());
            if let Some(token) = token {
                if core::telegram::claim(&app.db,id,token).await? {
                    return Ok(("Подтверди привязку Telegram\n\nВернись в веб-банк и подтверди привязку в профиле.".into(), Some(back)));
                }
            }
            Ok(("Привязка Telegram\n\nКод недействителен или истёк. Создай новый в веб-банке: Профиль → Telegram.".into(), Some(back)))
        }
        _ => {
            let (body, markup) = bank_panel(app, id, Panel::Home).await;
            Ok((body, Some(markup)))
        }
    }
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
enum BotFailure { Transport, InvalidResponse, Unauthorized, Conflict, RateLimit(u64), NotModified, EditUnavailable, Other }
fn api_failure(status:u16,body:&Value)->BotFailure {
    match body["error_code"].as_u64().unwrap_or(status as u64) {
        400 if body["description"].as_str().is_some_and(|s| s.starts_with("Bad Request: message is not modified"))=>BotFailure::NotModified,
        400 if matches!(body["description"].as_str(),Some("Bad Request: message to edit not found"|"Bad Request: message can't be edited"))=>BotFailure::EditUnavailable,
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
        // Publish the command list and the single native shortcut on deployment.
        // Old BotFather defaults no longer advertise removed commands.
        for (scope, language) in [("default", ""), ("all_private_chats", ""), ("all_private_chats", "ru")] {
            let result = bot_call(&client,&base,"setMyCommands",json!({
                "scope":{"type":scope},"language_code":language,"commands":commands()
            })).await;
            if let Err(error) = result { tracing::warn!(?error,"Telegram command list could not be updated"); }
        }
        if let Some(url) = mini::launch_url(&app) {
            let result = bot_call(&client,&base,"setChatMenuButton",json!({
                "menu_button":{"type":"web_app","text":"Открыть Velora","web_app":{"url":url}}
            })).await;
            if let Err(error) = result { tracing::warn!(?error,"Telegram menu shortcut could not be updated"); }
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
                    let (answer, markup) = bank_panel(&app, id, Panel::callback(&data)).await;
                    let mut edit = panel_payload(id, &answer, Some(markup.clone()));
                    edit["message_id"] = json!(mid);
                    match bot_call(&client, &base, "editMessageText", edit).await {
                        Ok(_) | Err(BotFailure::NotModified) => {}
                        Err(BotFailure::EditUnavailable) => {
                            let mut payload = panel_payload(id, &answer, Some(markup));
                            protect_messages(&mut payload);
                            if let Err(error) = bot_call(&client, &base, "sendMessage", payload).await {
                                tracing::warn!(?error, "Telegram replacement panel not confirmed");
                            }
                        }
                        Err(error) => tracing::warn!(?error, "Telegram panel update not confirmed"),
                    }
                    tokio::time::sleep(Duration::from_millis(1100)).await;
                    continue;
                }
                let Some((id,text))=private_message(update) else {continue;};
                // Do not log user messages or command arguments (link codes, credentials).
                let command=match text.split_whitespace().next().unwrap_or(""){"/start"=>"start","/menu"=>"menu","/help"=>"help","/pay"=>"fast_pay","/balance"=>"balance","/accounts"=>"accounts","/notifications"=>"notifications","/link"=>"link","/unlink"=>"unlink",_=>"other"};
                tracing::info!(event="telegram_command",command,"Telegram private command");
                let Some(text)=normalized_command(text,&username) else {continue;};
                let (answer, markup) = match reply(&app, id, &text).await {
                    Ok(answer) => answer,
                    Err(e) => {
                        tracing::warn!(command,status=e.0.as_u16(),error=e.1,"Telegram command failed");
                        ("Velora\n\nДействие временно недоступно. Попробуй позже.".into(),None)
                    }
                };
                let mut payload = panel_payload(id, &answer, markup);
                protect_messages(&mut payload);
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
    #[test]
    fn native_menu_prioritizes_bank_and_keeps_admin_out_of_public_menu() {
        let bank = "https://bank.example.test/mini";
        let pay = "https://bank.example.test/mini?view=fast-pay";
        let admin = "https://bank.example.test/mini?view=control";
        let home = panel_keyboard(Panel::Home, Some(bank), Some(pay), None);
        let rows = home["inline_keyboard"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0][0]["style"], "primary");
        assert_eq!(rows[0][0]["web_app"]["url"], bank);
        assert_eq!(rows[1][0]["web_app"]["url"], pay);
        assert!(!home.to_string().contains("view=control"));
        let staff = panel_keyboard(Panel::Home, Some(bank), Some(pay), Some(admin));
        assert_eq!(staff["inline_keyboard"][4][0]["web_app"]["url"], admin);
        let balance = panel_keyboard(Panel::Balance, Some(bank), Some(pay), Some(admin));
        assert_eq!(balance["inline_keyboard"][1][0]["callback_data"], "v:menu");
        assert_eq!(balance["inline_keyboard"][1][1]["callback_data"], "v:balance");
        assert!(!balance.to_string().contains("view=control"));
        assert!(!commands().as_array().unwrap().iter().any(|entry| entry["command"] == "id"));
        assert!(Panel::callback("v:notifications") == Panel::Activity);
    }

    #[tokio::test]
    async fn retired_id_command_only_opens_the_public_menu() {
        let path = std::env::temp_dir().join(format!("velora-bot-menu-{}", Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        let db = core::open(&path.join("menu.sqlite3")).await.unwrap();
        let app = App {
            db: db.clone(),
            hosts: std::sync::Arc::new(vec!["bank.example.test".to_owned()]),
            bank_host: Some("bank.example.test".to_owned()),
            landing_host: None,
            services: Default::default(),
            mfa_key: None,
            password_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        };
        let (old_text, old_buttons) = reply(&app, 314159265, "/id").await.unwrap();
        let (menu_text, menu_buttons) = reply(&app, 314159265, "/menu").await.unwrap();
        assert_eq!((old_text, old_buttons), (menu_text, menu_buttons));
        let (activity, _) = reply(&app, 314159265, "/notifications").await.unwrap();
        assert!(activity.starts_with("Уведомления

Для просмотра привяжи Telegram"));
        drop(app);
        db.close().await;
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn balances_and_heads_are_literal_and_bounded() {
        let accounts = vec![json!({"currency":"SIM:VLR","amount_minor":"-123456789"}); 10];
        let copy = balance_text(&json!({"accounts":accounts}));
        assert_eq!(copy.matches("VLR").count(), 8);
        assert!(copy.contains("−1 234 567,89") && copy.contains("Остальные валюты"));
        let payload = panel_payload(123, "🙂 <b>

буквально", None);
        assert_eq!(payload["entities"][0]["length"], 6);
        assert!(payload.get("parse_mode").is_none());
        assert_eq!(api_failure(400, &json!({"description":"Bad Request: message is not modified: same text"})), BotFailure::NotModified);
        assert_eq!(api_failure(400, &json!({"description":"Bad Request: message to edit not found"})), BotFailure::EditUnavailable);
        assert_eq!(api_failure(400, &Value::Null), BotFailure::Other);
    }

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
