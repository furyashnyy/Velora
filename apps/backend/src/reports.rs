//! Personal ledger movements, not accrual accounting or investment performance.
use super::*;
use axum::extract::Query;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filters {
    days: Option<i32>,
    currency: Option<String>,
    account: Option<Uuid>,
    direction: Option<String>,
    event: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}
impl Filters {
    fn validate(&self) -> Api<()> {
        if !(1..=366).contains(&self.days.unwrap_or(30)) || !(1..=100).contains(&self.limit.unwrap_or(25)) ||
            self.currency.as_ref().is_some_and(|s| s.len()!=7 || !s.starts_with("SIM:") || !s[4..].bytes().all(|b|b.is_ascii_uppercase())) ||
            self.direction.as_deref().is_some_and(|s| !matches!(s,"in"|"out")) ||
            self.event.as_ref().is_some_and(|s| s.is_empty() || s.len()>64 || !s.bytes().all(|b| b.is_ascii_lowercase() || b==b'_')) {
            return Err(bad("invalid_report_filter"));
        }
        Ok(())
    }
    fn anchor(&self) -> Api<(Option<Uuid>,Option<Uuid>)> {
        match &self.cursor {
            None=>Ok((None,None)),
            Some(s)=>{
                let (j,a)=s.split_once(':').ok_or_else(||bad("invalid_report_cursor"))?;
                Ok((Some(Uuid::parse_str(j).map_err(|_|bad("invalid_report_cursor"))?),Some(Uuid::parse_str(a).map_err(|_|bad("invalid_report_cursor"))?)))
            }
        }
    }
}
// All paths use the same predicates; the cursor is an owned posting, never a foreign timestamp lookup.
const FILTER: &str = " FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id
 WHERE a.owner_id=$1 AND j.created_at>=now()-make_interval(days=>$2)
 AND ($3::text IS NULL OR j.currency=$3) AND ($4::uuid IS NULL OR a.id=$4)
 AND ($5::text IS NULL OR ($5='in' AND p.amount>0) OR ($5='out' AND p.amount<0))
 AND ($6::text IS NULL OR j.event_type=$6)";
async fn owned(app:&App,u:Uuid,f:&Filters)->Api<()> {
    f.validate()?;
    if let Some(id)=f.account {
        let allowed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=$1 AND owner_id=$2)").bind(id).bind(u).fetch_one(&app.db).await?;
        if !allowed { return Err(ApiError(StatusCode::NOT_FOUND,"account_not_found")); }
    }
    Ok(())
}
async fn rows(app:&App,u:Uuid,f:&Filters,limit:i64)->Api<Vec<Value>> {
    let (j,a)=f.anchor()?;
    if let (Some(j),Some(a))=(j,a) {
        let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM postings p JOIN accounts a ON a.id=p.account_id WHERE p.journal_id=$1 AND p.account_id=$2 AND a.owner_id=$3)").bind(j).bind(a).bind(u).fetch_one(&app.db).await?;
        if !exists {return Err(bad("invalid_report_cursor"));}
    }
    let sql=format!("SELECT j.id,a.id AS account_id,a.book,j.event_type,j.currency,p.amount,to_char(j.created_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') AS time_utc{FILTER} AND ($7::uuid IS NULL OR (j.created_at,j.id,a.id)<(SELECT j2.created_at,j2.id,p2.account_id FROM journal j2 JOIN postings p2 ON p2.journal_id=j2.id JOIN accounts a2 ON a2.id=p2.account_id WHERE j2.id=$7 AND p2.account_id=$8 AND a2.owner_id=$1)) ORDER BY j.created_at DESC,j.id DESC,a.id DESC LIMIT $9");
    let rows=sqlx::query(&sql).bind(u).bind(f.days.unwrap_or(30)).bind(&f.currency).bind(f.account).bind(&f.direction).bind(&f.event).bind(j).bind(a).bind(limit).fetch_all(&app.db).await?;
    Ok(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"account_id":r.get::<Uuid,_>("account_id"),"bank":r.get::<String,_>("book"),"type":r.get::<String,_>("event_type"),"currency":r.get::<String,_>("currency"),"amount_minor":r.get::<i64,_>("amount").to_string(),"created_at":r.get::<String,_>("time_utc")})).collect())
}
pub(crate) async fn history(State(app):State<App>,h:HeaderMap,Query(f):Query<Filters>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("reports:{u}"),60).await?; owned(&app,u,&f).await?;
    let limit=f.limit.unwrap_or(25); let mut items=rows(&app,u,&f,limit+1).await?;
    let more=items.len()>limit as usize; items.truncate(limit as usize);
    let next=if more {items.last().and_then(|v|Some(format!("{}:{}",v["id"].as_str()?,v["account_id"].as_str()?)))}else{None};
    Ok(Json(json!({"items":items,"next_cursor":next,"simulation":true})))
}
pub(crate) async fn summary(State(app):State<App>,h:HeaderMap,Query(f):Query<Filters>)->Api<Json<Value>> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("reports:{u}"),60).await?; owned(&app,u,&f).await?;
    if f.cursor.is_some(){return Err(bad("invalid_report_cursor"));}
    // Numeric sums remain exact even beyond bigint; UTC dates, distinct currencies, one MVCC snapshot.
    let sql=format!("WITH m AS (SELECT j.currency,j.event_type,(j.created_at AT TIME ZONE 'UTC')::date AS day,p.amount{FILTER}),
     groups AS (SELECT currency,event_type,day,grouping(event_type) AS ge,grouping(day) AS gd,count(*) AS count,
     COALESCE(sum(amount) FILTER(WHERE amount>0),0)::text AS credit_minor,
     COALESCE(-sum(amount::numeric) FILTER(WHERE amount<0),0)::text AS debit_minor,
     sum(amount)::text AS net_minor FROM m GROUP BY GROUPING SETS ((currency),(currency,event_type),(currency,day)))
     SELECT jsonb_build_object('totals',COALESCE((SELECT jsonb_agg(to_jsonb(g)-'event_type'-'day'-'ge'-'gd' ORDER BY currency) FROM groups g WHERE ge=1 AND gd=1),'[]'::jsonb),
     'categories',COALESCE((SELECT jsonb_agg(to_jsonb(g)-'day'-'ge'-'gd' ORDER BY currency,event_type) FROM groups g WHERE ge=0),'[]'::jsonb),
     'daily',COALESCE((SELECT jsonb_agg(to_jsonb(g)-'event_type'-'ge'-'gd' ORDER BY day,currency) FROM groups g WHERE gd=0),'[]'::jsonb),'simulation',true,'days',$2)");
    let v:Value=sqlx::query_scalar(&sql).bind(u).bind(f.days.unwrap_or(30)).bind(&f.currency).bind(f.account).bind(&f.direction).bind(&f.event).fetch_one(&app.db).await?;
    Ok(Json(v))
}
// CSV uses only constrained server fields; neutralize unexpected spreadsheet formula prefixes.
fn csv_cell(s:&str)->String {
    let value=if s.starts_with(|c:char| matches!(c,'='|'+'|'@'|'\t'|'\r'|'\n')) || (s.starts_with('-') && !s[1..].bytes().all(|b|b.is_ascii_digit())) {format!("'{s}")}else{s.to_owned()};
    format!("\"{}\"",value.replace('"',"\"\""))
}
pub(crate) async fn export(State(app):State<App>,h:HeaderMap,Query(f):Query<Filters>)->Api<Response> {
    let u=actor(&app,&h).await?; throttle(&app,&format!("statement:{u}"),10).await?; owned(&app,u,&f).await?;
    if f.cursor.is_some(){return Err(bad("invalid_report_cursor"));}
    let items=rows(&app,u,&f,1001).await?;
    // Never silently truncate a filtered statement. Shorten the range/account/filter instead.
    if items.len()>1000{return Err(conflict("report_too_large"));}
    let mut csv=String::from("simulation,journal_id,account_id,bank,event_type,currency,amount_minor,time_utc\r\n");
    for item in &items {
        let fields=["id","account_id","bank","type","currency","amount_minor","created_at"].map(|k|csv_cell(item[k].as_str().unwrap_or_default()));
        csv.push_str("NOT REAL MONEY,");csv.push_str(&fields.join(","));csv.push_str("\r\n");
    }
    Ok(([(header::CONTENT_TYPE,"text/csv; charset=utf-8"),(header::CONTENT_DISPOSITION,"attachment; filename=velora-filtered-statement.csv"),(header::CACHE_CONTROL,"no-store")],csv).into_response())
}
pub(crate) async fn js()->impl IntoResponse { ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../../web/reports.js")) }
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn filters_and_cursor(){assert!(Filters::default().validate().is_ok());assert!(Filters{days:Some(367),..Default::default()}.validate().is_err());assert!(Filters{currency:Some("USD".into()),..Default::default()}.validate().is_err());assert!(Filters{cursor:Some("invalid".into()),..Default::default()}.anchor().is_err());}
    #[test] fn spreadsheet_cells(){assert_eq!(csv_cell("=1+1"),"\"'=1+1\"");assert_eq!(csv_cell("-100"),"\"-100\"");assert_eq!(csv_cell("a\"b"),"\"a\"\"b\"");}
}
