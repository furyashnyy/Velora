use super::*;
pub(crate) fn permitted(id:i64)->bool {
    let raw=std::env::var("TELEGRAM_OWNER_IDS").unwrap_or_default();
    permitted_in(&raw,id)
}
fn permitted_in(raw:&str,id:i64)->bool {
    // Fail closed on malformed configuration. A Telegram username is never an authority.
    let ids:Option<Vec<i64>>=raw.split(',').map(|s|s.trim().parse::<i64>().ok().filter(|v|*v>0)).collect();
    ids.is_some_and(|ids|ids.contains(&id))
}
fn btn(text:&str,data:&str)->Value{json!({"text":text,"callback_data":data})}
fn keyboard(rows:Vec<Vec<Value>>)->Value{json!({"inline_keyboard":rows})}
fn back()->Vec<Value>{vec![btn("← Назад","a:menu"),btn("Закрыть","a:close")]}
fn menu()->Value{keyboard(vec![
    vec![btn("Статус","a:status"),btn("Пользователи","a:users")],
    vec![btn("Финансы","a:finance"),btn("Очередь","a:jobs")],
    vec![btn("Схема","a:schema"),btn("Действия","a:actions")],
    vec![btn("Код для сайта","a:site")],
    vec![btn("Закрыть","a:close")],
])}
async fn site_code(app:&App,id:i64)->Api<String>{
    let code=Uuid::new_v4().simple().to_string()[..8].to_uppercase();
    sqlx::query("DELETE FROM owner_codes WHERE expires_at<=unixepoch()").execute(&app.db).await?;
    sqlx::query("INSERT INTO owner_codes(code_hash,telegram_id,expires_at) VALUES(?,?,unixepoch()+600)").bind(Sha256::digest(code.as_bytes()).to_vec()).bind(id).execute(&app.db).await?;
    tracing::info!(telegram_owner_id=id,action="owner_site_code","owner web console code");
    Ok(format!("Код для сайта: {code}\nДействует 10 минут. Откройте /admin и введите его.\nКод одноразовый, никому его не передавайте."))
}
async fn metrics(app:&App)->Api<Value>{
    let raw:String=sqlx::query_scalar("SELECT json_object(
      'users',(SELECT count(*) FROM users WHERE deleted_at IS NULL),
      'deleted',(SELECT count(*) FROM users WHERE deleted_at IS NOT NULL),
      'pending',(SELECT count(*) FROM users WHERE deletion_due_at IS NOT NULL AND deleted_at IS NULL),
      'sessions',(SELECT count(*) FROM sessions WHERE expires_at>unixepoch()),
      'accounts',(SELECT count(*) FROM accounts),
      'deposits',(SELECT CAST(COALESCE(sum(balance),0) AS TEXT) FROM account_balances WHERE kind='deposit' AND currency='SIM:VLR'),
      'journals',(SELECT count(*) FROM journal),
      'outbox',(SELECT count(*) FROM outbox),
      'cards',(SELECT count(*) FROM virtual_cards),
      'companies',(SELECT count(*) FROM companies),
      'banks',(SELECT count(*) FROM institutions WHERE kind='commercial_bank'))").fetch_one(&app.db).await?;
    Ok(json_text(&raw)?.0)
}
/// All owner screens are rendered from this single function; the bot routes
/// inline callbacks here so the console never needs text commands.
pub(crate) async fn panel(app:&App,id:i64,section:&str)->Api<(String,Value)>{
    if !permitted(id){return Ok(("Доступно только владельцу платформы.".into(),keyboard(vec![])));}
    throttle(app,&format!("owner_panel:{id}"),20).await?;
    if section=="close" {return Ok(("Панель закрыта. Откройте меню кнопкой ниже.".into(),keyboard(vec![vec![btn("Открыть меню","v:menu")]])));}
    if section=="menu" {
        return Ok(("Velora · админ-панель\nВыберите раздел. Всё управление кнопками, текстовые команды не нужны.".into(),menu()));
    }
    if section=="actions" {
        let rows=vec![
            vec![btn("Запустить задачи","a:run"),btn("Очистка","a:cleanup")],
            vec![btn("Просроченные удаления","a:purge")],
            vec![btn("Код для сайта","a:site")],
            back(),
        ];
        return Ok(("Действия\nФоновые задачи выполняются по одной серии. Очистка удаляет истёкшие сессии и старые служебные записи. Анонимизация удаляет только аккаунты, у которых истёк семидневный срок.".into(),keyboard(rows)));
    }
    if section=="site" {return Ok((site_code(app,id).await?,keyboard(vec![back()])));}
    if section=="run" {
        let mut ran=0;
        for _ in 0..5 {match core::maintenance::run_due(&app.db).await?{Some(_)=>ran+=1,None=>break}}
        tracing::info!(telegram_owner_id=id,action="owner_run_jobs",count=ran,"owner action");
        return Ok((format!("Задачи выполнены: {ran}.\nЕсли очередь пуста — 0."),keyboard(vec![back()])));
    }
    if section=="cleanup" {
        let(s,e,a)=core::security::cleanup(&app.db).await?;core::auth::cleanup(&app.db).await?;
        tracing::info!(telegram_owner_id=id,action="owner_cleanup","owner action");
        return Ok((format!("Очистка завершена.\nСессии: {s}\nСобытия: {e}\nПопытки входа: {a}"),keyboard(vec![back()])));
    }
    if section=="purge" {
        let n=core::account::purge_due(&app.db).await?;
        tracing::info!(telegram_owner_id=id,action="owner_purge",count=n,"owner action");
        return Ok((format!("Анонимизировано аккаунтов: {n}."),keyboard(vec![back()])));
    }
    if section=="users" {
        let rows:Vec<(String,Option<String>,String,Option<i64>,Option<i64>,Option<String>)>=sqlx::query_as("SELECT username,email,strftime('%d.%m.%Y',created_at,'unixepoch'),deletion_due_at,deleted_at,strftime('%d.%m.%Y',COALESCE(deleted_at,deletion_due_at,created_at),'unixepoch') FROM users ORDER BY created_at DESC,id DESC LIMIT 10").fetch_all(&app.db).await?;
        let mut lines=vec!["Пользователи · последние 10".to_owned()];
        for (u,email,created,due,deleted,when) in rows {
            let status=if deleted.is_some(){"удалён"}else if due.is_some(){"заморожен"}else{"активен"};
            let _=created;
            let mail=email.unwrap_or_else(||"—".to_string());
            let when=when.unwrap_or_else(||"—".to_string());
            lines.push(format!("@{u} · {mail}\n{status} · {when}"));
        }
        if lines.len()==1{lines.push("Пока нет аккаунтов.".into());}
        return Ok((lines.join("\n"),keyboard(vec![back()])));
    }
    if section=="finance" {
        let v=metrics(app).await?;
        let deposit=v["deposits"].as_str().and_then(|s|s.parse::<i128>().ok()).map(fmt_minor).unwrap_or_else(||"—".into());
        return Ok((format!("Финансы · симуляция\nДепозиты клиентов: {deposit} VLR\nЗаписи журнала: {}\nСобытия outbox: {}\nКарты: {}\nКомпании: {}\nКоммерческие банки: {}",v["journals"],v["outbox"],v["cards"],v["companies"],v["banks"]),keyboard(vec![back()])));
    }
    if section=="jobs" {
        let v=core::maintenance::status(&app.db).await?;
        let mut lines=vec!["Фоновые операции".to_owned()];
        if let Some(items)=v["items"].as_array(){for x in items {lines.push(format!("{} · ошибок {} · следующий {}",x["name"].as_str().unwrap_or("?"),x["failures"],x["next_run_at"].as_str().unwrap_or("?")));}}
        lines.push(format!("Dead-letter за 24 ч: {}\nСобытий в outbox: {}",v["dead_letters_24h"],v["stored_outbox_events"]));
        return Ok((lines.join("\n"),keyboard(vec![back()])));
    }
    if section=="schema" {
        let raw:String=sqlx::query_scalar("SELECT json_object('version',max(version),'count',count(*),'dirty',count(*) FILTER(WHERE NOT success)) FROM _sqlx_migrations").fetch_one(&app.db).await?;
        let Json(v)=json_text(&raw)?;
        return Ok((format!("Схема БД\nПоследняя миграция: {}\nПрименено: {}\nНеуспешных: {}\nВерсия приложения: {}",v["version"],v["count"],v["dirty"],env!("CARGO_PKG_VERSION")),keyboard(vec![back()])));
    }
    let v=metrics(app).await?;
    let deposit=v["deposits"].as_str().and_then(|s|s.parse::<i128>().ok()).map(fmt_minor).unwrap_or_else(||"—".into());
    let text=format!("Состояние платформы\nВерсия: {}\nАккаунты: {} · заморожены: {} · удалены: {}\nАктивные сессии: {}\nСчета: {}\nДепозиты: {deposit} VLR\nЗаписи журнала: {}\nСобытия outbox: {}\nКарты: {} · компании: {} · банки: {}",
        env!("CARGO_PKG_VERSION"),v["users"],v["pending"],v["deleted"],v["sessions"],v["accounts"],v["journals"],v["outbox"],v["cards"],v["companies"],v["banks"]);
    Ok((text,keyboard(vec![
        vec![btn("Обновить","a:status"),btn("Действия","a:actions")],
        back(),
    ])))
}
fn fmt_minor(n:i128)->String{let sign=if n<0{"−"}else{""};let a=n.unsigned_abs();format!("{sign}{}.{:02}",a/100,a%100)}
/// Legacy command entry point kept for compatibility; renders the same panel.
pub(crate) async fn console(app:&App,id:i64,cmd:&str)->Api<String>{
    if !permitted(id){return Ok("Команда недоступна.".into());}
    let section=match cmd{"/owner_schema"=>"schema","/owner_jobs"=>"jobs",_=>"menu"};
    Ok(panel(app,id,section).await?.0)
}
#[cfg(test)] mod tests {use super::*;#[test] fn owner_allowlist(){assert!(permitted_in("12, 34",34));assert!(!permitted_in("12, broken",12));assert!(!permitted_in("",12));assert!(!permitted_in("12",13));assert!(!permitted_in("-12",-12));}}
