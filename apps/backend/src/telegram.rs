use super::*;
use reqwest::Client;

pub(crate) fn configured() -> bool { bot_token().is_some() }
pub(crate) fn bot_token() -> Option<String> {
    let s=std::env::var("TELEGRAM_BOT_TOKEN").ok()?;
    let (a,b)=s.split_once(':')?;
    if a.is_empty() || !a.bytes().all(|c|c.is_ascii_digit()) || b.len()<20 || b.len()>100 || !b.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_')) {return None;}
    Some(s)
}
pub(crate) async fn status(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    let mut v:Value=sqlx::query_scalar("SELECT telegram_status($1)").bind(u).fetch_one(&app.db).await?;
    v["enabled"]=json!(configured()); Ok(Json(v))
}
pub(crate) async fn begin(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    if !configured(){return Err(conflict("telegram_disabled"));}
    throttle(&app,&format!("telegram:begin:{u}"),3).await?;
    let token=format!("{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple());
    let v:Value=sqlx::query_scalar("SELECT telegram_begin($1,$2)").bind(u).bind(hash_token(&token)).fetch_one(&app.db).await?;
    let _=engagement::result(v)?;
    Ok(Json(json!({"command":format!("/link {token}"),"expires_in":300})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirm { telegram_id:String }
pub(crate) async fn confirm(State(app): State<App>, h: HeaderMap, Json(b): Json<Confirm>) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    if !configured(){return Err(conflict("telegram_disabled"));}
    throttle(&app,&format!("telegram:confirm:{u}"),5).await?;
    let t=b.telegram_id.parse::<i64>().ok().filter(|v|*v>0).ok_or_else(||bad("invalid_telegram_id"))?;
    engagement::result(sqlx::query_scalar("SELECT telegram_confirm($1,$2)").bind(u).bind(t).fetch_one(&app.db).await?)
}
pub(crate) async fn unlink(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let u=actor(&app,&h).await?;
    engagement::result(sqlx::query_scalar("SELECT telegram_unlink($1)").bind(u).fetch_one(&app.db).await?)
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
async fn reply(app:&App,id:i64,text:&str) -> Api<String> {
    let mut words=text.split_whitespace(); let cmd=words.next().unwrap_or("");
    if matches!(cmd,"/owner"|"/owner_status"|"/owner_schema"|"/owner_jobs") { return owner::console(app,id,cmd).await; }
    if cmd=="/start" || cmd=="/help" {
        return Ok("Velora — симуляция банка.\n\nОстатки, операции и уведомления — на кнопках ниже.\nТолько вымышленные деньги, никаких реальных счетов.\n\nНикогда не отправляйте пароли и настоящие реквизиты.".into());
    }
    if cmd=="/app" {
        return Ok(if mini::launch_url(app).is_some(){"Откройте Mini App кнопкой ниже. Сначала привяжите Telegram и включите доступ в профиле веб-банка. Только чтение, без переводов.".into()}else{"Mini App не настроен сервером.".into()});
    }
    if cmd=="/link" {
        throttle(app,&format!("telegram:link:{id}"),5).await?;
        let t=words.next().filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()));
        if let Some(t)=t.filter(|_|words.next().is_none()) {
            let ok:bool=sqlx::query_scalar("SELECT telegram_claim($1,$2)").bind(hash_token(t)).bind(id).fetch_one(&app.db).await?;
            if ok {return Ok(format!("Подтвердите привязку в веб-банке. Ваш Telegram ID: {id}. Код больше никому не отправляйте."));}
        }
        return Ok("Код недействителен, уже использован или истёк. Создайте новый в веб-банке.".into());
    }
    if cmd=="/balance" || cmd=="/notifications" {
        throttle(app,&format!("telegram:read:{id}"),20).await?;
        let v:Option<Value>=sqlx::query_scalar("SELECT telegram_summary($1)").bind(id).fetch_one(&app.db).await?;
        let Some(v)=v else {return Ok("Сначала привяжите Telegram в профиле веб-банка.".into());};
        if cmd=="/notifications" {return Ok(format!("Непрочитанные уведомления: {}. Подробности в веб-банке.",v["unread"].as_i64().unwrap_or(0)));}
        let mut lines=vec!["SIMULATION · НЕ НАСТОЯЩИЕ ДЕНЬГИ".to_owned(),"Доступные остатки по валютам:".into()];
        if let Some(a)=v["accounts"].as_array(){for x in a {if let (Some(c),Some(n))=(x["currency"].as_str(),x["amount_minor"].as_str().and_then(|s|s.parse::<i128>().ok())){lines.push(format!("{}: {}{}.{:02}",c.trim_start_matches("SIM:"),if n<0{"−"}else{""},n.unsigned_abs()/100,n.unsigned_abs()%100));}}}
        return Ok(lines.join("\n"));
    }
    Ok("Velora — симуляция банка.\n\n/balance — остатки\n/notifications — непрочитанные уведомления\n/link — привязка кодом из веб-банка\n/app — Mini App (если включён)\n/help — помощь\n\nНикогда не отправляйте пароли и настоящие реквизиты.".into())
}
fn menu_markup(app:&App,id:i64)->Value {
    let mut rows=vec![
        json!([{"text":"Баланс","callback_data":"v:balance"},{"text":"Уведомления","callback_data":"v:notifications"}]),
        json!([{"text":"Помощь","callback_data":"v:help"}]),
    ];
    if let Some(url)=mini::launch_url(app){rows.push(json!([{"text":"Открыть Velora","web_app":{"url":url}}]));}
    if owner::permitted(id){rows.push(json!([{"text":"Админ-панель","callback_data":"a:menu"}]));}
    json!({"inline_keyboard":rows})
}
fn app_markup(app:&App)->Value {
    match mini::launch_url(app){Some(url)=>json!({"inline_keyboard":[[{"text":"Открыть Velora","web_app":{"url":url}}]]}),None=>json!({"inline_keyboard":[]})}
}
fn callback_update(update:&Value)->Option<(i64,String,String)> {
    let cb=update.get("callback_query")?;
    let from=cb.get("from")?;
    let id=from.get("id")?.as_i64()?;
    if id<=0 || from.get("is_bot")?.as_bool()? {return None;}
    let msg=cb.get("message")?;
    let chat=msg.get("chat")?;
    if chat.get("id")?.as_i64()? != id || chat.get("type")?.as_str()? != "private" {return None;}
    let date=msg.get("date")?.as_u64()?;
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if date>now.saturating_add(60) || now.saturating_sub(date)>600 {return None;}
    let data=cb.get("data")?.as_str()?;
    if data.is_empty() || data.len()>64 {return None;}
    let cid=cb.get("id")?.as_str()?;
    if cid.is_empty() || cid.len()>128 {return None;}
    Some((id,data.to_owned(),cid.to_owned()))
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
    Some(match parts.next(){Some(rest)=>format!("{command} {rest}"),None=>command.to_owned()})
}
pub(crate) fn spawn(app:App) {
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
                let Some((id,text))=private_message(update) else {continue;};
                if let Some((id,data,cid))=callback_update(update) {
                    let _=bot_call(&client,&base,"answerCallbackQuery",json!({"callback_query_id":cid})).await;
                    let (answer,markup)=match data.as_str() {
                        "v:balance"=>(reply(&app,id,"/balance").await.unwrap_or_else(|_|"Команда временно недоступна.".into()),menu_markup(&app,id)),
                        "v:notifications"=>(reply(&app,id,"/notifications").await.unwrap_or_else(|_|"Команда временно недоступна.".into()),menu_markup(&app,id)),
                        "v:help"=>(reply(&app,id,"/help").await.unwrap_or_else(|_|"Команда временно недоступна.".into()),menu_markup(&app,id)),
                        "a:menu"=>(owner::console(&app,id,"/owner").await.unwrap_or_else(|_|"Команда недоступна.".into()),menu_markup(&app,id)),
                        "a:status"=>(owner::console(&app,id,"/owner_status").await.unwrap_or_else(|_|"Команда недоступна.".into()),menu_markup(&app,id)),
                        "a:jobs"=>(owner::console(&app,id,"/owner_jobs").await.unwrap_or_else(|_|"Команда недоступна.".into()),menu_markup(&app,id)),
                        "a:schema"=>(owner::console(&app,id,"/owner_schema").await.unwrap_or_else(|_|"Команда недоступна.".into()),menu_markup(&app,id)),
                        _=>("Кнопка устарела. Откройте /start.".into(),menu_markup(&app,id)),
                    };
                    let answer:String=answer.chars().take(4000).collect();
                    let payload=json!({"chat_id":id,"text":answer,"protect_content":true,"reply_markup":markup});
                    match bot_call(&client,&base,"sendMessage",payload).await {
                        Ok(_)=>tracing::info!("Telegram reply delivered"),
                        Err(e)=>tracing::warn!(?e,"Telegram reply not confirmed (no ambiguous resend)"),
                    }
                    tokio::time::sleep(Duration::from_millis(1100)).await;
                    continue;
                }
                let Some(text)=normalized_command(text,&username) else {continue;};
                let answer=match reply(&app,id,&text).await {
                    Ok(answer)=>answer,
                    Err(e)=>{tracing::warn!(status=e.0.as_u16(),"Telegram command failed");"Команда временно недоступна. Попробуйте позже.".into()}
                };
                // Bound messages by characters; no incoming text or user IDs are logged here.
                let answer:String=answer.chars().take(4000).collect();
                let mut payload=json!({"chat_id":id,"text":answer,"protect_content":true});
                let key=text.split_whitespace().next().unwrap_or("");
                let markup=if matches!(key,"/start"|"/help"){Some(menu_markup(&app,id))}else if key=="/app"{Some(app_markup(&app))}else if key.starts_with("/owner"){Some(menu_markup(&app,id))}else{None};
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
mod tests {use super::*;#[test] fn rejects_groups_and_forged_sender(){let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();let mut v=json!({"message":{"chat":{"id":12,"type":"private"},"from":{"id":12,"is_bot":false},"date":now,"text":"/help"}});assert_eq!(private_message(&v),Some((12,"/help")));v["message"]["from"]["id"]=json!(13);assert!(private_message(&v).is_none());v["message"]["from"]["id"]=json!(12);v["message"]["chat"]["type"]=json!("group");assert!(private_message(&v).is_none());}}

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
    #[test] fn scoped_commands(){
        assert_eq!(normalized_command("/help@VeloraBot","velorabot").as_deref(),Some("/help"));
        assert_eq!(normalized_command("/link@VeloraBot abc","velorabot").as_deref(),Some("/link abc"));
        assert!(normalized_command("/help@AnotherBot","velorabot").is_none());
    }
}
