//! Scoped Velora Pay device client. Only fictional VLR; no real card reader APIs.
use reqwest::{Client, Url};
use serde_json::{Value,json};
use std::time::Duration;
use uuid::Uuid;

pub struct TerminalClient { base:Url, client:Client, key:String }
impl TerminalClient {
    pub fn new(origin:&str,key:String)->Result<Self,&'static str>{
        let base=Url::parse(origin).map_err(|_|"invalid origin")?;
        let loopback=matches!(base.host_str(),Some("localhost"|"127.0.0.1"|"[::1]"));
        if !(base.scheme()=="https"||base.scheme()=="http"&&loopback)||base.host_str().is_none()||!base.username().is_empty()||base.password().is_some()||base.path()!="/"||base.query().is_some()||base.fragment().is_some(){return Err("HTTPS origin required (HTTP loopback only)");}
        if !key.strip_prefix("vpos_").is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())){return Err("invalid device key");}
        let client=Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"client initialization failed")?;
        Ok(Self{base,client,key})
    }
    async fn request(&self,path:&str,body:Option<Value>,idem:Option<Uuid>)->Result<Value,String>{
        let url=self.base.join(path).map_err(|_|"invalid path")?;
        let mut req=if let Some(b)=body{self.client.post(url).json(&b)}else{self.client.get(url)};
        req=req.bearer_auth(&self.key);if let Some(k)=idem{req=req.header("Idempotency-Key",k.to_string());}
        let r=req.send().await.map_err(|_|"connection failed; check payment history before retrying")?;
        let status=r.status();let value:Value=r.json().await.map_err(|_|"invalid response")?;
        if !status.is_success(){return Err(format!("HTTP {}: {}",status.as_u16(),value["error"].as_str().unwrap_or("unknown_error")));}Ok(value)
    }
    pub async fn info(&self)->Result<Value,String>{self.request("/api/v1/device/info",None,None).await}
    pub async fn payments(&self)->Result<Value,String>{self.request("/api/v1/device/payments",None,None).await}
    pub async fn create(&self,key:Uuid,amount_minor:&str,description:&str)->Result<Value,String>{
        if velora_money::parse_amount(amount_minor).is_none()||description.trim().is_empty()||description.chars().count()>120{return Err("invalid payment".into());}
        self.request("/api/v1/device/payments",Some(json!({"amount_minor":amount_minor,"description":description.trim()})),Some(key)).await
    }
    pub async fn detail(&self,id:Uuid)->Result<Value,String>{self.request(&format!("/api/v1/device/payments/{id}"),None,None).await}
    pub async fn capture(&self,id:Uuid)->Result<Value,String>{self.request(&format!("/api/v1/device/payments/{id}/capture"),Some(json!({})),None).await}
    pub async fn cancel(&self,id:Uuid)->Result<Value,String>{self.request(&format!("/api/v1/device/payments/{id}/cancel"),Some(json!({})),None).await}
}
#[cfg(test)]mod tests{use super::*;#[test]fn validates_origin_and_key(){let k=format!("vpos_{}","a".repeat(64));assert!(TerminalClient::new("https://example.invalid",k.clone()).is_ok());assert!(TerminalClient::new("http://127.0.0.1:8080",k.clone()).is_ok());for u in ["http://example.invalid","https://x.invalid/api","https://user:pass@x.invalid","https://x.invalid?token=1"]{assert!(TerminalClient::new(u,k.clone()).is_err());}assert!(TerminalClient::new("https://example.invalid","bad".into()).is_err());}}
