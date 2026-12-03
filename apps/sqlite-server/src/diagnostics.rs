use super::*;
use axum::extract::MatchedPath;
use tracing::Instrument;

#[derive(Clone,Copy)]
pub(crate) struct ErrorCode(pub &'static str);
pub(crate) fn enabled(key:&str)->bool{
    !std::env::var(key).is_ok_and(|s|matches!(s.trim().to_ascii_lowercase().as_str(),"0"|"false"|"no"|"off"))
}
pub(crate) fn level()->tracing::Level{
    match std::env::var("VELORA_LOG_LEVEL").unwrap_or_default().to_ascii_lowercase().as_str(){
        "error"=>tracing::Level::ERROR,"warn"=>tracing::Level::WARN,_=>tracing::Level::INFO
    }
}
pub(crate) fn database_error(e:&sqlx::Error){
    let kind=match e{
        sqlx::Error::Database(_)=>"sqlite",sqlx::Error::PoolTimedOut=>"pool_timeout",sqlx::Error::PoolClosed=>"pool_closed",
        sqlx::Error::Io(_)=>"io",sqlx::Error::RowNotFound=>"row_not_found",_=>"driver"
    };
    let code=e.as_database_error().and_then(|d|d.code()).filter(|s|s.len()<=16&&s.bytes().all(|b|b.is_ascii_digit())).map(|s|s.into_owned()).unwrap_or_default();
    tracing::error!(event="database_error",kind,sqlite_code=%code,"Database operation failed (SQL and bound values omitted)");
}
async fn identity(app:&App,h:&HeaderMap)->Option<(String,String)>{
    let t=bearer(h).ok()?;
    let query=if t.len()==64&&t.bytes().all(|b|b.is_ascii_hexdigit()){
        "SELECT s.user_id,CASE WHEN EXISTS(SELECT 1 FROM mini_bank_sessions b WHERE b.token_hash=s.token_hash) THEN 'telegram_bank' ELSE 'web_bank' END FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL"
    }else if t.len()==70&&t.starts_with("vmini_")&&t[6..].bytes().all(|b|b.is_ascii_hexdigit()){
        "SELECT s.user_id,'telegram_mini' FROM mini_sessions s JOIN users u ON u.id=s.user_id JOIN telegram_links l ON l.user_id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL"
    }else{return None;};
    let hash=Sha256::digest(t.as_bytes()).to_vec();
    sqlx::query_as::<_,(String,String)>(query).bind(hash).fetch_optional(&app.db).await.ok().flatten()
}
pub(crate) async fn http(State(app):State<App>,req:Request,next:Next)->Response{
    let request_id=Uuid::new_v4().to_string();
    let start=std::time::Instant::now();
    // Router-owned template only: never raw URL, query, cookies, or parameters.
    let route=req.extensions().get::<MatchedPath>().map(|p|p.as_str()).unwrap_or("<unmatched>").to_owned();
    let method=req.method().clone();
    let quiet=route=="/healthz"||route.starts_with("/assets/");
    let log_http=enabled("VELORA_LOG_HTTP")&&!quiet;
    let who=if log_http{tokio::time::timeout(Duration::from_millis(500),identity(&app,req.headers())).await.ok().flatten()}else{None};
    let (user_id,channel)=who.unwrap_or_else(||("-".to_owned(),"anonymous_or_unknown".to_owned()));
    let span=tracing::info_span!("http",request_id=%request_id,route=%route,method=%method,user_id=%user_id,channel=%channel);
    let mut res=async move{
        if log_http{tracing::info!(event="request_start","HTTP request");}
        let res=next.run(req).await;
        let status=res.status();
        let code=res.extensions().get::<ErrorCode>().map(|e|e.0).unwrap_or("-");
        let elapsed_ms=start.elapsed().as_millis() as u64;
        if status.is_server_error(){tracing::error!(event="request_end",status=status.as_u16(),error=code,elapsed_ms,"HTTP server error");}
        else if status.is_client_error()&&!quiet{tracing::warn!(event="request_end",status=status.as_u16(),error=code,elapsed_ms,"HTTP request rejected");}
        else if log_http{tracing::info!(event="request_end",status=status.as_u16(),elapsed_ms,"HTTP response");}
        res
    }.instrument(span).await;
    if let Ok(v)=axum::http::HeaderValue::from_str(&request_id){res.headers_mut().insert("x-request-id",v);}
    res
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page{page:String}
pub(crate) async fn page(State(app):State<App>,h:HeaderMap,Json(b):Json<Page>)->Api<Json<Value>>{
    if !enabled("VELORA_LOG_NAVIGATION"){return ok();}
    const PAGES:&[&str]=&["overview","history","reports","planning","notifications","payments","templates","requests","checkout","atm","settlements","network","catalog","economy","fx","retail","shop","jobs","protection","details","cards","card-new","card-detail","bank-applications","business","banks","progression","management","monetary","regulator","distributions","investments","profile","telegram","sessions","api-keys","support","loyalty","account-deletion","mini-email","mini-otp","mini-home","mini-history","mini-cards","mini-notifications","mini-admin","merchant","pay","workspace"];
    if !PAGES.contains(&b.page.as_str()){return Err(bad("invalid_page"));}
    let (u,channel)=identity(&app,&h).await.ok_or_else(unauthorized)?;
    throttle(&app,&format!("diagnostics:page:{u}"),120).await?;
    tracing::info!(event="page_view",user_id=%u,channel=%channel,page=%b.page,"Authenticated page navigation");
    ok()
}
