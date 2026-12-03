use super::*;
pub(crate) fn recovery_owner(id:i64)->bool {
    permitted_in(&std::env::var("TELEGRAM_OWNER_IDS").unwrap_or_default(),id)
}
pub(crate) fn permitted(id:i64)->bool {
    let raw=std::env::var("TELEGRAM_OWNER_IDS").unwrap_or_default();
    let admins=std::env::var("TELEGRAM_ADMIN_IDS").unwrap_or_default();
    permitted_in(&raw,id)||permitted_in(&admins,id)
}
pub(crate) async fn linked_permitted(app:&App,id:i64)->Api<bool>{
    if !permitted(id){return Ok(false);}
    let linked:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM telegram_links l JOIN users u ON u.id=l.user_id WHERE l.telegram_id=? AND u.deleted_at IS NULL AND u.email_verified=1)").bind(id).fetch_one(&app.db).await?;
    Ok(linked==1)
}
fn permitted_in(raw:&str,id:i64)->bool {
    // Fail closed on malformed configuration. A Telegram username is never an authority.
    let raw=raw.trim();
    let raw=raw.strip_prefix('"').and_then(|s|s.strip_suffix('"')).or_else(||raw.strip_prefix('\'').and_then(|s|s.strip_suffix('\''))).unwrap_or(raw);
    let ids:Option<Vec<i64>>=raw.split(|c:char|c==','||c.is_whitespace()).filter(|s|!s.is_empty()).map(|s|s.parse::<i64>().ok().filter(|v|*v>0)).collect();
    ids.is_some_and(|ids|ids.contains(&id))
}
fn btn(text:&str,data:&str)->Value{json!({"text":text,"callback_data":data})}
fn keyboard(rows:Vec<Vec<Value>>)->Value{json!({"inline_keyboard":rows})}
fn back()->Vec<Value>{vec![btn("← Назад","a:menu"),btn("Закрыть","a:close")]}
pub(crate) fn admin_url(app:&App)->Option<String>{mini::launch_url(app).map(|url|format!("{url}?view=admin"))}
fn menu(app:&App)->Value{let mut rows=vec![
    vec![btn("Статус","a:status"),btn("Пользователи","a:users")],
    vec![btn("Финансы","a:finance"),btn("Очередь","a:jobs")],
    vec![btn("Схема","a:schema"),btn("Действия","a:actions")],
    vec![btn("Журнал действий","a:audit")],
    vec![btn("Закрыть","a:close")],
];if let Some(url)=admin_url(app){rows.insert(0,vec![json!({"text":"Открыть админ-панель в Mini App","web_app":{"url":url}})]);}keyboard(rows)}
async fn metrics(app:&App)->Api<Value>{
    let raw:String=sqlx::query_scalar("SELECT json_object(
      'users',(SELECT count(*) FROM users WHERE deleted_at IS NULL),
      'deleted',(SELECT count(*) FROM users WHERE deleted_at IS NOT NULL AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=users.id)),
      'suspended',(SELECT count(*) FROM admin_suspensions a JOIN users u ON u.id=a.user_id WHERE u.deleted_at IS NULL),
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
    if !permitted(id){return Ok(("Нет административного доступа.".into(),keyboard(vec![])));}
    throttle(app,&format!("owner_panel:{id}"),60).await?;
    if section=="close" {return Ok(("Панель закрыта. Откройте меню кнопкой ниже.".into(),keyboard(vec![vec![btn("Открыть меню","v:menu")]])));}
    if section=="menu" {
        return Ok(("Velora · админ-панель\nВыберите раздел. Всё управление кнопками, текстовые команды не нужны.".into(),menu(app)));
    }
    if section=="actions" {
        let rows=vec![
            vec![btn("Запустить задачи","a:ask:run"),btn("Очистка","a:ask:cleanup")],
            vec![btn("Завершить удаление аккаунтов","a:ask:purge")],
                    back(),
        ];
        return Ok(("Действия\nФоновые задачи выполняются по одной серии. Очистка удаляет истёкшие сессии и старые служебные записи. Анонимизация удаляет только аккаунты, у которых истёк семидневный срок.".into(),keyboard(rows)));
    }
    if section=="site" {return Ok(("Вход по коду сайта отключён. Откройте Velora в Telegram.".into(),keyboard(vec![back()])));}
    if let Some(action)=section.strip_prefix("ask:"){
        let label=match action{"run"=>"Запустить фоновые задачи","cleanup"=>"Очистить истёкшие сессии","purge"=>"Анонимизировать просроченные удаления",_=>return Err(bad("invalid_action"))};
        return Ok((format!("{label}?"),keyboard(vec![vec![btn("Подтвердить",&format!("a:{action}"))],vec![btn("Отмена","a:actions")]])));
    }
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
    if section=="users"||section.starts_with("users:"){
        let page=if section=="users"{0}else{section[6..].parse::<u32>().map_err(|_|bad("invalid_action"))?};
        let d=admin::user_list(app,page,"",8).await?;
        let mut rows=Vec::new();
        if let Some(items)=d["items"].as_array(){for u in items{
            if let (Some(uid),Some(name))=(u["id"].as_str(),u["username"].as_str()){
                let status=if u["deleted"]==true{"Удалён"}else if u["suspended"]==true{"Заблокирован"}else if u["deletion_due_at"].is_string(){"Удаление"}else{"Активен"};
                rows.push(vec![btn(&format!("@{name} · {status}"),&format!("a:u:{uid}"))]);
            }
        }}
        let mut nav=Vec::new();if page>0{nav.push(btn("‹ Назад",&format!("a:users:{}",page-1)));}
        if (i64::from(page)+1)*8<d["total"].as_i64().unwrap_or(0){nav.push(btn("Далее ›",&format!("a:users:{}",page+1)));}
        if !nav.is_empty(){rows.push(nav);}rows.push(back());
        return Ok((format!("Пользователи · всего {}\nСтраница {}\nВыберите аккаунт.",d["total"],page+1),keyboard(rows)));
    }
    if let Some(uid)=section.strip_prefix("u:"){
        let u=admin::user_detail(app,uid).await?;
        let mut rows=Vec::new();
        if u["deleted"]!=true && !u["telegram"].as_i64().is_some_and(permitted){
            let (action,label)=if u["suspended"]==true{("unsuspend","Разблокировать")}else{("suspend","Заблокировать")};
            rows.push(vec![btn(label,&format!("a:confirm:{action}:{uid}"))]);
            for (action,label) in [("revoke_sessions","Завершить все сессии"),("revoke_mini","Завершить Mini App"),("revoke_keys","Отозвать API-ключи"),("revoke_all","Отозвать все доступы")]{
                rows.push(vec![btn(label,&format!("a:confirm:{action}:{uid}"))]);
            }
        }
        rows.push(vec![btn("‹ Пользователи","a:users"),btn("Меню","a:menu")]);
        return Ok((format!("@{}\nСтатус: {}\nEmail: {}\nTelegram ID: {}\nБаланс: {} VLR\nСессии: {}\nMini App: {}\nAPI-ключи: {}",
            u["username"].as_str().unwrap_or("—"),if u["deleted"]==true{"Удалён"}else if u["suspended"]==true{"Заблокирован"}else if u["deletion_due_at"].is_string(){"Ожидает удаления"}else{"Активен"},u["email"].as_str().unwrap_or("—"),u["telegram"],u["balance_minor"].as_str().and_then(|s|s.parse().ok()).map(fmt_minor).unwrap_or_else(||"—".into()),u["sessions"],u["mini_sessions"],u["api_keys"]),keyboard(rows)));
    }
    if let Some(rest)=section.strip_prefix("confirm:"){
        let (action,uid)=rest.split_once(':').ok_or_else(||bad("invalid_action"))?;
        if !matches!(action,"revoke_sessions"|"revoke_mini"|"revoke_keys"|"revoke_all"|"suspend"|"unsuspend"){return Err(bad("invalid_action"));}
        let u=admin::user_detail(app,uid).await?;
        let label=match action{"suspend"=>"Заблокировать аккаунт и отозвать доступы","unsuspend"=>"Разблокировать аккаунт","revoke_sessions"=>"Завершить сессии","revoke_mini"=>"Завершить Mini App","revoke_keys"=>"Отозвать API-ключи",_=>"Отозвать все доступы"};
        return Ok((format!("{label} для @{}?",u["username"].as_str().unwrap_or("—")),keyboard(vec![vec![btn("Подтвердить",&format!("a:do:{action}:{uid}"))],vec![btn("Отмена",&format!("a:u:{uid}"))]])));
    }
    if let Some(rest)=section.strip_prefix("do:"){
        let (action,uid)=rest.split_once(':').ok_or_else(||bad("invalid_action"))?;
        let v=admin::user_change(app,id,uid,action).await?;
        return Ok((format!("Выполнено.\nСессии: {}\nMini App: {}\nAPI-ключи: {}",v["sessions"],v["mini_sessions"],v["api_keys"]),keyboard(vec![vec![btn("К пользователю",&format!("a:u:{uid}"))],back()])));
    }
    if section=="audit"||section.starts_with("audit:"){
        let page=if section=="audit"{0}else{section[6..].parse::<u32>().map_err(|_|bad("invalid_action"))?};
        let d=admin::audit_list(app,page,6).await?;
        let mut lines=vec![format!("Журнал действий · {} записей",d["total"])];
        if let Some(items)=d["items"].as_array(){for e in items{
            lines.push(format!("{} · @{}\n{} · админ {}",match e["action"].as_str().unwrap_or("—"){"edit_user"=>"Изменение профиля","edit_bank"=>"Изменение банка","edit_staff"=>"Изменение сотрудника","edit_product"=>"Изменение продукта","edit_policy"=>"Изменение денежной политики","edit_license"=>"Изменение лицензии","balance"=>"Корректировка баланса","create_bank"=>"Создание банка","review_bank"=>"Решение по заявке","catalog"=>"Изменение продукта или тарифа","card"=>"Изменение статуса карты","role"=>"Изменение игровой роли","support"=>"Действие поддержки","suspend"=>"Блокировка","unsuspend"=>"Разблокировка","revoke_sessions"=>"Завершение сессий","revoke_mini"=>"Завершение Mini App","revoke_keys"=>"Отзыв ключей","revoke_all"=>"Отзыв всех доступов",_=>"Изменение"},e["username"].as_str().unwrap_or("—"),e["created_at"].as_str().unwrap_or("—"),e["actor"]));
        }}
        let mut rows=Vec::new();let mut nav=Vec::new();
        if page>0{nav.push(btn("‹ Назад",&format!("a:audit:{}",page-1)));}
        if (i64::from(page)+1)*6<d["total"].as_i64().unwrap_or(0){nav.push(btn("Далее ›",&format!("a:audit:{}",page+1)));}
        if !nav.is_empty(){rows.push(nav);}rows.push(back());
        return Ok((lines.join("\n\n"),keyboard(rows)));
    }
    if section=="finance" {
        let v=metrics(app).await?;
        let deposit=v["deposits"].as_str().and_then(|s|s.parse::<i128>().ok()).map(fmt_minor).unwrap_or_else(||"—".into());
        return Ok((format!("Финансы · симуляция\nДепозиты клиентов: {deposit} VLR\nЗаписи финансового журнала: {}\nСистемные события: {}\nКарты: {}\nКомпании: {}\nКоммерческие банки: {}",v["journals"],v["outbox"],v["cards"],v["companies"],v["banks"]),keyboard(vec![back()])));
    }
    if section=="jobs" {
        let v=core::maintenance::status(&app.db).await?;
        let mut lines=vec!["Фоновые операции".to_owned()];
        if let Some(items)=v["items"].as_array(){for x in items {lines.push(format!("{} · ошибок {} · следующий {}",x["name"].as_str().unwrap_or("?"),x["failures"],x["next_run_at"].as_str().unwrap_or("?")));}}
        lines.push(format!("Необработанные ошибки за 24 ч: {}\nСистемных событий: {}",v["dead_letters_24h"],v["stored_outbox_events"]));
        return Ok((lines.join("\n"),keyboard(vec![back()])));
    }
    if section=="schema" {
        let raw:String=sqlx::query_scalar("SELECT json_object('version',max(version),'count',count(*),'dirty',count(*) FILTER(WHERE NOT success)) FROM _sqlx_migrations").fetch_one(&app.db).await?;
        let Json(v)=json_text(&raw)?;
        return Ok((format!("Структура базы данных\nПоследняя миграция: {}\nПрименено: {}\nНеуспешных: {}\nВерсия приложения: {}",v["version"],v["count"],v["dirty"],env!("CARGO_PKG_VERSION")),keyboard(vec![back()])));
    }
    let v=metrics(app).await?;
    let deposit=v["deposits"].as_str().and_then(|s|s.parse::<i128>().ok()).map(fmt_minor).unwrap_or_else(||"—".into());
    let text=format!("Состояние платформы\nВерсия: {}\nАккаунты: {} · заблокированы: {} · ожидают удаления: {} · удалены: {}\nАктивные сессии: {}\nСчета: {}\nДепозиты: {deposit} VLR\nЗаписи финансового журнала: {}\nСистемные события: {}\nКарты: {} · компании: {} · банки: {}",
        env!("CARGO_PKG_VERSION"),v["users"],v["suspended"],v["pending"],v["deleted"],v["sessions"],v["accounts"],v["journals"],v["outbox"],v["cards"],v["companies"],v["banks"]);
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
#[cfg(test)] mod tests {use super::*;#[test] fn owner_allowlist(){assert!(permitted_in("12, 34",34));assert!(permitted_in("12 34, ",34));assert!(permitted_in("\"12, 34\"",34));assert!(permitted_in("'12345678901'",12345678901));assert!(!permitted_in("12, broken",12));assert!(!permitted_in("",12));assert!(!permitted_in("12",13));assert!(!permitted_in("-12",-12));}}
