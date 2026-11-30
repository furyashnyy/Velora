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
pub(crate) async fn console(app:&App,id:i64,cmd:&str)->Api<String>{
    if !permitted(id){return Ok("Команда недоступна.".into());}
    throttle(app,&format!("owner_status:{id}"),6).await?;
    if cmd=="/owner" {return Ok("Velora · Owner Console (только чтение)\n/owner_status — состояние платформы\n/owner_jobs — фоновые операции\n/owner_schema — состояние миграций\nФинансовые и системные изменения пока отключены.".into());}
    if cmd=="/owner_schema" {
        let raw:String=sqlx::query_scalar("SELECT json_object('version',max(version),'count',count(*),'dirty',count(*) FILTER(WHERE NOT success)) FROM _sqlx_migrations").fetch_one(&app.db).await?;let Json(v)=json_text(&raw)?;
        tracing::info!(telegram_owner_id=id,action="owner_schema","owner read-only command");
        return Ok(format!("SIMULATION · Схема БД\nПоследняя миграция: {}\nПрименено: {}\nНеуспешных: {}\nВерсия приложения: {}",v["version"],v["count"],v["dirty"],env!("CARGO_PKG_VERSION")));
    }
    if cmd=="/owner_jobs" {
        let v=core::maintenance::status(&app.db).await?;
        let mut lines=vec!["SIMULATION · Фоновые DB-операции".to_owned()];
        if let Some(items)=v["items"].as_array(){for x in items {lines.push(format!("{}: ошибок подряд {}, след. запуск {}",x["name"].as_str().unwrap_or("?"),x["failures"],x["next_run_at"].as_str().unwrap_or("?")));}}
        lines.push(format!("Dead-letter за 24 ч: {}\nСобытий в outbox: {} (хранение, не доставка)",v["dead_letters_24h"],v["stored_outbox_events"]));
        tracing::info!(telegram_owner_id=id,action="owner_jobs","owner read-only command");
        return Ok(lines.join("\n"));
    }
    if cmd!="/owner_status" {return Ok("Команда недоступна.".into());}
    let raw:String=sqlx::query_scalar("SELECT json_object('users',(SELECT count(*) FROM users),'sessions',(SELECT count(*) FROM sessions WHERE expires_at>unixepoch()),'institutions',(SELECT count(*) FROM institutions),'journals',(SELECT count(*) FROM journal))").fetch_one(&app.db).await?;let Json(v)=json_text(&raw)?;
    tracing::info!(telegram_owner_id=id,action="owner_status","owner read-only command");
    Ok(format!("SIMULATION · Velora {}\nБаза данных: доступна\nАккаунты: {}\nАктивные сессии: {}\nУчреждения: {}\nЗаписи журнала: {}",env!("CARGO_PKG_VERSION"),v["users"],v["sessions"],v["institutions"],v["journals"]))
}
#[cfg(test)] mod tests {use super::*;#[test] fn owner_allowlist(){assert!(permitted_in("12, 34",34));assert!(!permitted_in("12, broken",12));assert!(!permitted_in("",12));assert!(!permitted_in("12",13));assert!(!permitted_in("-12",-12));}}
