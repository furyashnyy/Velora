use super::*;
use axum::extract::MatchedPath;
use tracing::Instrument;

// Fixed process-local aggregates only: no URL, route, method, IP, user, or
// request data is retained. The lock protects only arithmetic, with no I/O or await.
use std::{sync::{Mutex,OnceLock},time::Instant};
const LATENCY_BUCKETS:[u64;13]=[100,500,1000,2500,5000,10000,25000,50000,100000,250000,500000,1_000_000,5_000_000];
#[derive(Clone,Default)]
struct HttpMetrics{
    completed:u64,
    client_errors:u64,
    server_errors:u64,
    sum_micros:u128,
    max_micros:u64,
    latency:[u64;LATENCY_BUCKETS.len()+1]
}
impl HttpMetrics{
    fn record(&mut self,status:StatusCode,elapsed:Duration){
        self.completed=self.completed.saturating_add(1);
        if status.is_client_error(){self.client_errors=self.client_errors.saturating_add(1);}
        if status.is_server_error(){self.server_errors=self.server_errors.saturating_add(1);}
        let micros=u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        self.sum_micros=self.sum_micros.saturating_add(u128::from(micros));
        self.max_micros=self.max_micros.max(micros);
        let b=LATENCY_BUCKETS.partition_point(|upper| *upper<micros);
        self.latency[b]=self.latency[b].saturating_add(1);
    }
    fn average(&self)->Option<u64>{
        self.sum_micros.checked_div(u128::from(self.completed))
            .map(|mean|u64::try_from(mean).unwrap_or(u64::MAX))
    }
    fn p95_upper(&self)->Option<u64>{
        if self.completed==0{return None;}
        let target=(u128::from(self.completed)*95).div_ceil(100);
        let mut acc=0u128;
        for (i,n) in self.latency.into_iter().enumerate(){
            acc+=u128::from(n);
            if acc>=target{
                return Some(LATENCY_BUCKETS.get(i).copied().unwrap_or(self.max_micros).min(self.max_micros));
            }
        }
        None
    }
}
static START:OnceLock<Instant>=OnceLock::new();
static HTTP:Mutex<HttpMetrics>=Mutex::new(HttpMetrics{completed:0,client_errors:0,server_errors:0,sum_micros:0,max_micros:0,latency:[0;LATENCY_BUCKETS.len()+1]});
pub(crate) fn init_process_metrics(){ START.get_or_init(Instant::now); }
fn record_http(status:StatusCode,elapsed:Duration){
    HTTP.lock().unwrap_or_else(std::sync::PoisonError::into_inner).record(status,elapsed);
}
pub(crate) fn process_metrics()->Value{
    let uptime=START.get_or_init(Instant::now).elapsed().as_secs();
    let m=HTTP.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let readings=[
        ("uptime","Аптайм процесса",Some(uptime),"с","Время с запуска процесса Velora."),
        ("completed","Ответы HTTP",Some(m.completed),"ответов","Ответы, завершённые этим процессом; включая запросы к healthz и статике."),
        ("client-errors","Ответы 4xx",Some(m.client_errors),"ответов","Клиентские ошибки с начала работы процесса."),
        ("server-errors","Ответы 5xx",Some(m.server_errors),"ответов","Серверные ошибки с начала работы процесса."),
        ("latency-average","Средняя задержка HTTP",m.average(),"мкс","Среднее время от входа в HTTP middleware до готовности заголовков ответа; без передачи тела клиенту."),
        ("latency-p95-upper","Верхняя граница p95",m.p95_upper(),"мкс","Примерная верхняя граница времени для 95% завершённых ответов, рассчитанная по фиксированным интервалам."),
        ("latency-max","Макс. задержка HTTP",m.average().map(|_|m.max_micros),"мкс","Максимальное наблюдавшееся время до заголовков ответа."),
    ];
    json!(readings.into_iter().map(|(id,label,value,unit,description)|json!({
        "id":format!("process:{id}"),"label":label,"value":value.map(|n|n.to_string()),"unit":unit,"description":description
    })).collect::<Vec<_>>())
}

#[cfg(test)]
mod metrics_tests {
    use super::*;
    #[test]
    fn metrics_count_and_measure_completed_responses_without_request_fields() {
        let mut m=HttpMetrics::default();
        assert_eq!(m.average(),None);
        assert_eq!(m.p95_upper(),None);
        for _ in 0..18 {m.record(StatusCode::OK,Duration::from_micros(110));}
        m.record(StatusCode::BAD_REQUEST,Duration::from_micros(701));
        m.record(StatusCode::INTERNAL_SERVER_ERROR,Duration::from_micros(2013));
        assert_eq!((m.completed,m.client_errors,m.server_errors),(20,1,1));
        assert_eq!(m.average(),Some(234));
        assert_eq!(m.p95_upper(),Some(1000));
        assert_eq!(m.max_micros,2013);

        init_process_metrics();
        record_http(StatusCode::UNAUTHORIZED,Duration::from_micros(17));
        let snapshot=process_metrics();
        let rows=snapshot.as_array().unwrap();
        assert_eq!(rows.len(),7);
        let client=rows.iter().find(|row|row["id"]=="process:client-errors").unwrap();
        assert!(client["value"].as_str().unwrap().parse::<i64>().unwrap()>=1);
        for row in rows{
            assert_eq!(row.as_object().unwrap().len(),5);
            assert!(row.get("route").is_none() && row.get("request_id").is_none() && row.get("user_id").is_none());
        }
    }
}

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
    init_process_metrics();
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
        let elapsed=start.elapsed();
        record_http(status,elapsed);
        let elapsed_ms=elapsed.as_millis() as u64;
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
    const PAGES:&[&str]=&["overview","history","reports","planning","notifications","payments","templates","requests","checkout","atm","settlements","network","catalog","economy","fx","retail","shop","jobs","protection","details","cards","card-new","card-detail","bank-applications","business","banks","progression","management","monetary","regulator","distributions","investments","profile","telegram","sessions","api-keys","support","loyalty","account-deletion","mini-email","mini-otp","mini-home","mini-history","mini-cards","mini-notifications","merchant","pay","workspace"];
    if !PAGES.contains(&b.page.as_str()){return Err(bad("invalid_page"));}
    let (u,channel)=identity(&app,&h).await.ok_or_else(unauthorized)?;
    throttle(&app,&format!("diagnostics:page:{u}"),120).await?;
    tracing::info!(event="page_view",user_id=%u,channel=%channel,page=%b.page,"Authenticated page navigation");
    ok()
}
