use super::*;
use axum::http::HeaderValue;
pub(crate) const SESSION:&str="__Host-velora_session";
pub(crate) fn cookie<'a>(h:&'a HeaderMap,name:&str)->Option<&'a str>{
    h.get_all(header::COOKIE).iter().filter_map(|v|v.to_str().ok()).flat_map(|v|v.split(';')).filter_map(|s|s.trim().split_once('=')).find_map(|(k,v)|if k==name{Some(v)}else{None})
}
pub(crate) fn session_cookie(h:&HeaderMap)->Option<&str>{
    cookie(h,SESSION).filter(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_hexdigit()))
}
pub(crate) fn same_origin(h:&HeaderMap,host:&str)->bool{
    let origin=h.get(header::ORIGIN).and_then(|v|v.to_str().ok());
    if let Some(o)=origin{
        return o==format!("https://{host}") || ((host=="localhost"||host.starts_with("localhost:")||host=="127.0.0.1"||host.starts_with("127.0.0.1:"))&&o==format!("http://{host}"));
    }
    h.get("sec-fetch-site").and_then(|v|v.to_str().ok())==Some("same-origin")
}
pub(crate) fn set_cookie(h:&mut HeaderMap,name:&str,value:&str,age:i64){
    if let Ok(v)=HeaderValue::from_str(&format!("{name}={value}; Path=/; Max-Age={age}; Secure; HttpOnly; SameSite=Lax")){h.append(header::SET_COOKIE,v);}
}
pub(crate) async fn adopt(State(app):State<App>,h:HeaderMap)->Api<Response>{
    let token=h.get(header::AUTHORIZATION).and_then(|v|v.to_str().ok()).and_then(|v|v.strip_prefix("Bearer ")).filter(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_hexdigit())).ok_or_else(unauthorized)?;
    let hash=Sha256::digest(token.as_bytes()).to_vec();
    let remaining:Option<i64>=sqlx::query_scalar("SELECT s.expires_at-unixepoch() FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at>unixepoch() AND u.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM mini_bank_sessions b WHERE b.token_hash=s.token_hash)").bind(&hash).fetch_optional(&app.db).await?;
    let remaining=remaining.ok_or_else(unauthorized)?;
    let mut res=Json(json!({"ok":true,"expires_in":remaining})).into_response();
    set_cookie(res.headers_mut(),SESSION,token,remaining);
    Ok(res)
}
pub(crate) async fn logout(State(app):State<App>,h:HeaderMap)->Api<Response>{
    let mut res=if let Some(token)=session_cookie(&h){
        match core::logout(&app.db,&Sha256::digest(token.as_bytes()).to_vec()).await{Ok(_)=>Json(json!({"ok":true})).into_response(),Err(e)=>ApiError::from(e).into_response()}
    }else{Json(json!({"ok":true})).into_response()};
    set_cookie(res.headers_mut(),SESSION,"",0);
    Ok(res)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn cookie_validation_and_origin(){
        let mut h=HeaderMap::new();let t="a".repeat(64);
        h.insert(header::COOKIE,HeaderValue::from_str(&format!("other=x; {SESSION}={t}")).unwrap());
        assert_eq!(session_cookie(&h),Some(t.as_str()));
        h.insert(header::ORIGIN,HeaderValue::from_static("https://bank.example.test"));
        assert!(same_origin(&h,"bank.example.test"));
        assert!(!same_origin(&h,"other.example.test"));
        h.insert(header::ORIGIN,HeaderValue::from_static("null"));
        assert!(!same_origin(&h,"bank.example.test"));
        h.insert(header::COOKIE,HeaderValue::from_static("__Host-velora_session=invalid"));
        assert!(session_cookie(&h).is_none());
    }
    #[test]fn cookie_flags(){
        let mut h=HeaderMap::new();set_cookie(&mut h,SESSION,&"a".repeat(64),900);
        let value=h.get(header::SET_COOKIE).unwrap().to_str().unwrap();
        for flag in ["Path=/","Max-Age=900","Secure","HttpOnly","SameSite=Lax"]{assert!(value.contains(flag));}
        set_cookie(&mut h,SESSION,"",0);
        assert!(h.get_all(header::SET_COOKIE).iter().last().unwrap().to_str().unwrap().contains("Max-Age=0"));
    }
}
