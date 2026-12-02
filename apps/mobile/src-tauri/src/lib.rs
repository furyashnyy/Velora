use reqwest::{Client,Url};
use serde_json::{Value,json};
use tauri::State;
use tokio::sync::Mutex;
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone)]
struct TransferDraft { options:Vec<Uuid>, selected:Option<Uuid>, key:Uuid, attempted:bool }
struct Bank { origin:Option<Url>, client:Client, session:Mutex<Option<String>>, draft:Mutex<Option<TransferDraft>> }
impl Bank {
    async fn request(&self,route:&str,token:Option<&str>,body:Option<Value>)->Result<Value,String>{
        self.request_key(route,token,body,None).await
    }
    async fn request_key(&self,route:&str,token:Option<&str>,body:Option<Value>,key:Option<Uuid>)->Result<Value,String>{
        let base=self.origin.as_ref().ok_or("Сборка не настроена: VELORA_MOBILE_ORIGIN")?;
        let url=base.join(route).map_err(|_|"Некорректный адрес")?;
        let mut r=if let Some(b)=body{self.client.post(url).json(&b)}else{self.client.get(url)};
        if let Some(t)=token{r=r.bearer_auth(t);}
        if let Some(k)=key{r=r.header("Idempotency-Key",k.to_string());}
        let response=r.send().await.map_err(|_|"Нет связи с сервером")?;
        let status=response.status();let data:Value=response.json().await.map_err(|_|"Некорректный ответ сервера")?;
        if !status.is_success(){return Err(data["error"].as_str().unwrap_or("Ошибка сервера").into());}Ok(data)
    }
}
fn configured_origin()->Option<Url>{let u=Url::parse(option_env!("VELORA_MOBILE_ORIGIN")?).ok()?;if u.scheme()!="https"||u.host_str().is_none()||!u.username().is_empty()||u.password().is_some()||u.path()!="/"||u.query().is_some()||u.fragment().is_some(){return None;}Some(u)}
#[tauri::command]
async fn login(bank:State<'_,Bank>,username:String,password:String,code:Option<String>)->Result<(),String>{
    let mut session=bank.session.lock().await;
    if session.is_some(){return Err("Сначала завершите текущую сессию".into());}
    let result=bank.request("/api/v1/auth/login",None,Some(json!({"username":username,"password":password,"code":code}))).await?;
    let token=result["token"].as_str().filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())).ok_or("Некорректный токен")?;
    *bank.draft.lock().await=None;*session=Some(token.into());Ok(())
}
#[tauri::command]
async fn snapshot(bank:State<'_,Bank>)->Result<Value,String>{
    let mut session=bank.session.lock().await;
    let t=session.as_deref().ok_or("unauthorized")?;
    let result=async{let me=bank.request("/api/v1/me",Some(t),None).await?;let history=bank.request("/api/v1/history",Some(t),None).await?;Ok::<_,String>(json!({"me":me,"history":history}))}.await;
    if result.as_ref().err().is_some_and(|e|e=="unauthorized"){*session=None;}
    result
}
// Explicit routes only: never permit a webview-supplied arbitrary URL or token.
#[tauri::command]
async fn personal_view(bank:State<'_,Bank>,view:String,days:Option<u32>)->Result<Value,String>{
    let mut session=bank.session.lock().await;
    let t=session.as_deref().ok_or("unauthorized")?;
    let route=match view.as_str(){
        "reports"=>format!("/api/v1/reports/summary?days={}",match days.unwrap_or(30){7=>7,30=>30,90=>90,_=>return Err("invalid_period".into())}),
                "notifications"=>"/api/v1/notifications".into(),
        "cards"=>"/api/v1/cards".into(),
        "contacts"|"budgets"=>"/api/v1/planning".into(),
        "templates"|"watchlist"=>"/api/v1/workspace".into(),
        "markets"=>"/api/v1/fx/markets".into(),
        "orders"=>"/api/v1/fx/orders".into(),
        "requests"=>"/api/v1/extensions".into(),
        "sessions"=>"/api/v1/security/sessions".into(),
        "history"=>"/api/v1/reports/history?days=90&limit=100".into(),
        _=>return Err("invalid_view".into()),
    };
    let result=bank.request(&route,Some(t),None).await;
    if result.as_ref().err().is_some_and(|e|e=="unauthorized"){*session=None;}
    result
}
#[tauri::command]
async fn logout(bank:State<'_,Bank>)->Result<(),String>{let mut session=bank.session.lock().await;*bank.draft.lock().await=None;if let Some(t)=session.take(){bank.request("/api/v1/auth/logout",Some(&t),Some(json!({}))).await?;}Ok(())}
// All routes are fixed; no arbitrary URL, raw token, or generic HTTP bridge is exposed.
#[tauri::command]
async fn personal_action(bank:State<'_,Bank>,action:String,reference:Option<String>,version:Option<i64>)->Result<Value,String>{
    let mut session=bank.session.lock().await;
    let t=session.as_deref().ok_or("unauthorized")?;
    let (route,body)=match action.as_str(){
      "notification_read"=>{
        if reference.as_ref().is_some_and(|s|s.is_empty()||s.len()>100){return Err("invalid_notification".into());}
        ("/api/v1/notifications/read".into(),json!({"event_id":reference}))
      },
      "watch_add"|"watch_remove"=>{
        let m=reference.as_deref().filter(|s|!s.is_empty()&&s.len()<=32&&s.bytes().all(|c|c.is_ascii_uppercase()||c.is_ascii_digit()||c==b'-')).ok_or("invalid_market")?;
        (format!("/api/v1/workspace/{action}"),json!({"market":m}))
      },
      "freeze_card"|"unfreeze_card"=>{
        let id=Uuid::parse_str(reference.as_deref().ok_or("invalid_card")?).map_err(|_|"invalid_card")?;
        let v=version.filter(|n|*n>0).ok_or("invalid_card")?;
        (format!("/api/v1/cards/{id}/status"),json!({"status":if action=="freeze_card"{"frozen"}else{"active"},"version":v}))
      },
      "revoke_session"=>{
        let id=Uuid::parse_str(reference.as_deref().ok_or("invalid_session")?).map_err(|_|"invalid_session")?;
        (format!("/api/v1/security/sessions/{id}/revoke"),json!({}))
      },
      _=>return Err("invalid_action".into()),
    };
    let result=bank.request(&route,Some(t),Some(body)).await;
    if result.as_ref().err().is_some_and(|e|e=="unauthorized"){*session=None;}
    result
}
#[tauri::command]
async fn market_book(bank:State<'_,Bank>,market:String)->Result<Value,String>{
    if market.is_empty()||market.len()>32||!market.bytes().all(|c|c.is_ascii_uppercase()||c.is_ascii_digit()||c==b'-'){return Err("invalid_market".into());}
    let mut session=bank.session.lock().await;let t=session.as_deref().ok_or("unauthorized")?;
    let result=bank.request(&format!("/api/v1/fx/markets/{market}"),Some(t),None).await;
    if result.as_ref().err().is_some_and(|e|e=="unauthorized"){*session=None;}result
}
#[tauri::command]
async fn receipt(bank:State<'_,Bank>,journal:String,account:String)->Result<Value,String>{
    let j=Uuid::parse_str(&journal).map_err(|_|"invalid_receipt")?;let a=Uuid::parse_str(&account).map_err(|_|"invalid_receipt")?;
    let mut session=bank.session.lock().await;let t=session.as_deref().ok_or("unauthorized")?;
    let result=bank.request(&format!("/api/v1/receipts/{j}/{a}"),Some(t),None).await;
    if result.as_ref().err().is_some_and(|e|e=="unauthorized"){*session=None;}result
}
fn canonical_amount(amount:&str)->Option<String>{
    if amount.is_empty()||amount.len()>13||!amount.bytes().all(|b|b.is_ascii_digit()){return None;}
    let n=amount.parse::<u64>().ok()?;(1..=1_000_000_000_000).contains(&n).then(||n.to_string())
}
#[tauri::command]
async fn prepare_transfer(bank:State<'_,Bank>,source:String,recipient:String,amount_minor:String)->Result<Value,String>{
    let mut session=bank.session.lock().await;let t=session.as_deref().ok_or("unauthorized")?;
    let mut draft=bank.draft.lock().await;
    if draft.is_some(){return Err("draft_exists".into());}
    let src=Uuid::parse_str(&source).map_err(|_|"invalid_account")?;
    let number: String=recipient.chars().filter(|c|!matches!(c,' '|'-')).collect();
    if number.len()!=17||!number.starts_with('0')||!number.bytes().all(|b|b.is_ascii_digit()){return Err("recipient_unavailable".into());}
    let amount=canonical_amount(&amount_minor).ok_or("invalid_amount")?;
    let result=bank.request("/api/v1/transfers/quote",Some(t),Some(json!({"from_id":src.to_string(),"card_number":number,"amount_minor":amount}))).await;
    let r=match result{Ok(r)=>r,Err(e)=>{if e=="unauthorized"{*session=None;}return Err(e);}};
    let options=r["options"].as_array().ok_or("recipient_unavailable")?.iter()
        .map(|x|x["quote_id"].as_str().and_then(|id|Uuid::parse_str(id).ok()).ok_or("recipient_unavailable"))
        .collect::<Result<Vec<_>,_>>()?;
    if options.is_empty(){return Err("recipient_unavailable".into());}
    *draft=Some(TransferDraft{options,selected:None,key:Uuid::new_v4(),attempted:false});
    Ok(r)
}
#[tauri::command]
async fn confirm_transfer(bank:State<'_,Bank>,quote_id:String)->Result<Value,String>{
    let choice=Uuid::parse_str(&quote_id).map_err(|_|"recipient_unavailable")?;
    let mut session=bank.session.lock().await;let t=session.as_deref().ok_or("unauthorized")?;
    let mut draft=bank.draft.lock().await;let d=draft.as_mut().ok_or("draft_missing")?;
    if !d.options.contains(&choice)|| (d.attempted&&d.selected!=Some(choice)){return Err("recipient_unavailable".into());}
    let prior_attempt=d.attempted;d.selected=Some(choice);d.attempted=true;
    let result=bank.request_key("/api/v1/transfers",Some(t),Some(json!({"quote_id":choice.to_string()})),Some(d.key)).await;
    match result {
      Ok(v) if v["status"]=="settled"&&v["id"].as_str().is_some_and(|s|Uuid::parse_str(s).is_ok())=>{*draft=None;Ok(v)},
      Ok(_)=>Err("transfer_result_unknown".into()),
      Err(e)=>{if e=="unauthorized"{*session=None;} // Retain attempted draft until a confirmed result or explicit logout.
        if !prior_attempt && matches!(e.as_str(),"insufficient_funds"|"insufficient_bank_reserves"|"recipient_unavailable"|"account_not_found"|"license_unavailable"|"invalid_amount"|"same_account"){if let Some(d)=draft.as_mut(){d.attempted=false;}} Err(e)}
    }
}
#[tauri::command]
async fn cancel_transfer(bank:State<'_,Bank>)->Result<(),String>{
    let session=bank.session.lock().await;if session.is_none(){return Err("unauthorized".into());}
    let mut draft=bank.draft.lock().await;if draft.as_ref().is_some_and(|d|d.attempted){return Err("transfer_result_unknown".into());}*draft=None;Ok(())
}
#[cfg(test)]
mod tests{use super::*;#[test]fn amount_bounds(){for s in ["0","-1","1.0","1e3","1000000000001",""]{assert!(canonical_amount(s).is_none());}assert_eq!(canonical_amount("0001").as_deref(),Some("1"));assert_eq!(canonical_amount("1000000000000").as_deref(),Some("1000000000000"));}}
#[tauri::command]
fn configured(bank:State<'_,Bank>)->bool{bank.origin.is_some()}
#[cfg_attr(mobile,tauri::mobile_entry_point)]
pub fn run(){
    let client=Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().expect("HTTP client initialization");
    tauri::Builder::default().manage(Bank{origin:configured_origin(),client,session:Mutex::new(None),draft:Mutex::new(None)}).invoke_handler(tauri::generate_handler![login,snapshot,logout,configured,personal_view,personal_action,personal_metadata,history_page,market_book,prepare_transfer,confirm_transfer,cancel_transfer,receipt]).run(tauri::generate_context!()).expect("Velora mobile runtime");
}

// Metadata only: these commands cannot move or reserve funds.
#[tauri::command]
async fn personal_metadata(bank:State<'_,Bank>,action:String,reference:Option<String>,label:Option<String>,recipient:Option<String>,amount_minor:Option<String>,currency:Option<String>,event_type:Option<String>)->Result<Value,String>{
    let mut session=bank.session.lock().await;let t=session.as_deref().ok_or("unauthorized")?;
    let reference=reference.as_deref().map(Uuid::parse_str).transpose().map_err(|_|"invalid_reference")?;
    let label=label.map(|s|s.trim().to_owned());
    if label.as_ref().is_some_and(|s|s.is_empty()||s.chars().count()>48||s.chars().any(char::is_control)){return Err("invalid_label".into());}
    let amount=amount_minor.as_deref().map(|s|canonical_amount(s).ok_or("invalid_amount")).transpose()?;
    let recipient=recipient.as_deref().map(Uuid::parse_str).transpose().map_err(|_|"invalid_reference")?;
    let (route,body)=match action.as_str(){
      "contact_set" if reference.is_some()&&label.is_some()&&recipient.is_none()&&amount.is_none()&&currency.is_none()&&event_type.is_none()=> ("/api/v1/planning/contact_set",json!({"reference":reference.map(|x|x.to_string()),"label":label})),
      "template_set" if label.is_some()&&recipient.is_some()&&amount.is_some()&&currency.is_none()&&event_type.is_none()=> ("/api/v1/workspace/template_set",json!({"reference":reference.map(|x|x.to_string()),"label":label,"recipient":recipient.map(|x|x.to_string()),"amount_minor":amount})),
      "budget_set" if label.is_some()&&recipient.is_none()&&amount.is_some()&&currency.as_ref().is_some_and(|s|s.len()==7&&s.starts_with("SIM:")&&s.as_bytes()[4..].iter().all(|b|b.is_ascii_uppercase()))&&event_type.as_deref().is_some_and(|s|matches!(s,"shop_purchase"|"transfer"|"rtgs"|"money_request"|"insurance_premium"|"loan_interest"))=> ("/api/v1/planning/budget_set",json!({"reference":reference.map(|x|x.to_string()),"label":label,"currency":currency,"event_type":event_type,"limit_minor":amount})),
      "contact_delete"|"template_delete"|"budget_delete" if reference.is_some()&&label.is_none()&&recipient.is_none()&&amount.is_none()&&currency.is_none()&&event_type.is_none()=> (match action.as_str(){"contact_delete"=>"/api/v1/planning/contact_delete","template_delete"=>"/api/v1/workspace/template_delete",_=>"/api/v1/planning/budget_delete"},json!({"reference":reference.map(|x|x.to_string())})),
      _=>return Err("invalid_action".into()),
    };
    let result=bank.request(route,Some(t),Some(body)).await;
    if result.as_ref().err().is_some_and(|e|e=="unauthorized"){*session=None;}result
}
#[tauri::command]
async fn history_page(bank:State<'_,Bank>,cursor:String)->Result<Value,String>{
    let (j,a)=cursor.split_once(':').ok_or("invalid_report_cursor")?;
    let j=Uuid::parse_str(j).map_err(|_|"invalid_report_cursor")?;let a=Uuid::parse_str(a).map_err(|_|"invalid_report_cursor")?;
    let mut session=bank.session.lock().await;let t=session.as_deref().ok_or("unauthorized")?;
    let result=bank.request(&format!("/api/v1/reports/history?days=90&limit=100&cursor={j}%3A{a}"),Some(t),None).await;
    if result.as_ref().err().is_some_and(|e|e=="unauthorized"){*session=None;}result
}
