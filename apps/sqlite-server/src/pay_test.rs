//! Public, isolated integration sandbox. These sessions never touch the ledger.
use super::*;
use axum::extract::Path;
const APPROVED:&str="VELORA-TEST-0001";
const DECLINED:&str="VELORA-TEST-0002";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Create { amount_minor:String, description:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirm { test_card:String }
#[derive(sqlx::FromRow)]
struct Session { id:String, amount_minor:i64, description:String, status:String, expired:i64 }
const SELECT:&str="SELECT id,amount_minor,description,status,expires_at<=unixepoch() AS expired FROM pay_test_sessions WHERE id=?";
fn project(app:&App,s:Session)->Value{
 let status=if s.status=="pending"&&s.expired!=0{"expired"}else{&s.status};
 let path=format!("/pay/test/{}",s.id);
 json!({"id":s.id,"amount_minor":s.amount_minor.to_string(),"currency":"SIM:VLR","description":s.description,"status":status,"test_mode":true,"checkout_path":path,"checkout_url":service_hosts::pay_url(app,&path)})
}
pub(crate) async fn create(State(app):State<App>,h:HeaderMap,Json(b):Json<Create>)->Api<Json<Value>>{
 throttle(&app,"pay_test_create",120).await?;
 let k=idem(&h)?.to_string();let n=amount(&b.amount_minor)?;
 let description=b.description.trim();
 if !(1..=120).contains(&description.chars().count())||description.chars().any(char::is_control)||!(1..=1_000_000_000_000).contains(&n){return Err(bad("invalid_action"));}
 let mut tx=app.db.begin().await?;
 sqlx::query("DELETE FROM pay_test_sessions WHERE expires_at<unixepoch()-86400").execute(&mut *tx).await?;
 let id=Uuid::new_v4().to_string();
 sqlx::query("INSERT INTO pay_test_sessions(id,idem,amount_minor,description) VALUES(?,?,?,?) ON CONFLICT(idem) DO NOTHING").bind(&id).bind(&k).bind(n).bind(description).execute(&mut *tx).await?;
 let row:Session=sqlx::query_as("SELECT id,amount_minor,description,status,expires_at<=unixepoch() AS expired FROM pay_test_sessions WHERE idem=?").bind(k).fetch_one(&mut *tx).await?;
 if row.amount_minor!=n||row.description!=description{return Err(conflict("idempotency_conflict"));}
 tx.commit().await?;Ok(Json(project(&app,row)))
}
pub(crate) async fn detail(State(app):State<App>,Path(id):Path<Uuid>)->Api<Json<Value>>{
 throttle(&app,"pay_test_read",600).await?;
 let row:Session=sqlx::query_as(SELECT).bind(id.to_string()).fetch_optional(&app.db).await?.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 Ok(Json(project(&app,row)))
}
pub(crate) async fn confirm(State(app):State<App>,Path(id):Path<Uuid>,Json(b):Json<Confirm>)->Api<Json<Value>>{
 throttle(&app,"pay_test_confirm",120).await?;
 let next=match b.test_card.as_str(){APPROVED=>"captured",DECLINED=>"declined",_=>return Err(bad("invalid_test_card"))};
 let id=id.to_string();let mut tx=app.db.begin().await?;
 sqlx::query("UPDATE pay_test_sessions SET status=? WHERE id=? AND status='pending' AND expires_at>unixepoch()").bind(next).bind(&id).execute(&mut *tx).await?;
 let row:Session=sqlx::query_as(SELECT).bind(&id).fetch_optional(&mut *tx).await?.ok_or(ApiError(StatusCode::NOT_FOUND,"not_found"))?;
 tx.commit().await?;Ok(Json(project(&app,row)))
}
