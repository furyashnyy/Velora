use super::*;
use axum::extract::{Path as RoutePath, Query};
use serde_json::Map;

use crate::control_access::{self, AuditEvent, ControlActor};
use crate::{control_adjustments, control_finance_api, control_invites, control_ops, control_registry, control_risk};

pub(crate) struct Mutation {
    pub(crate) response: Value,
    pub(crate) from_state: Option<String>,
    pub(crate) to_state: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResourceQuery {
    #[serde(default)]
    q: String,
    page: Option<u32>,
    #[serde(default)]
    sort: String,
    #[serde(default)]
    status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchQuery {
    q: String,
}

pub(crate) fn path_is_control(path: &str) -> bool {
    path == "/control"
        || path.starts_with("/control/")
        || path == "/mini/control" || path.starts_with("/mini/control/")
        || matches!(path, "/assets/control-center.css" | "/assets/control-center.js" | "/assets/control-mini-entry.js")
        || path == "/api/v1/control"
        || path.starts_with("/api/v1/control/")
}

pub(crate) fn bank_authority(app: &App) -> Option<&str> {
    app.bank_host.as_deref().or_else(|| app.hosts.first().map(String::as_str))
}

pub(crate) fn mini_launch_url(app:&App) -> Option<String> {
    app.mfa_key.as_ref()?;
    let url=url::Url::parse(&crate::mini::launch_url(app)?).ok()?;
    let host=url.host_str()?;
    let authority=match url.port(){Some(port)=>format!("{host}:{port}"),None=>host.to_owned()};
    (bank_authority(app)==Some(authority.as_str())).then_some(())?;
    Some(url.join("/mini/control").ok()?.to_string())
}

pub(crate) async fn page(State(app):State<App>, h:HeaderMap) -> Api<Html<String>> {
    if !crate::control_mini_access::page_allowed(&app, &h).await { return Err(not_found()); }
    Ok(Html(include_str!("../../web/control-center.html").replace(
        r#"<script src="/assets/control-center.js" defer></script>"#,
        concat!(r#"<script src="https://telegram.org/js/telegram-web-app.js" defer></script>"#,
                r#"<script src="/assets/mini-storage.js" defer></script>"#,
                r#"<script src="/assets/control-mini-entry.js" defer></script>"#),
    )))
}

pub(crate) async fn mini_entry_js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/control-mini-entry.js"))
}

pub(crate) async fn css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../web/control-center.css"))
}

pub(crate) async fn js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/control-center.js"))
}

fn not_found() -> ApiError { ApiError(StatusCode::NOT_FOUND, "not_found") }
fn forbidden() -> ApiError { ApiError(StatusCode::FORBIDDEN, "forbidden") }

fn slug(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64
        && value.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128
        && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':' | b'.' | b'/'))
        && !id.split('/').any(|p| p.is_empty() || p == "." || p == "..")
}

const OPEN_AUTHORIZATIONS: &str = "SELECT COUNT(*) FROM payment_intents
    WHERE status='authorized' AND COALESCE(hold_expires_at,expires_at)>unixepoch()";

fn label(value: &Value) -> &str { value.as_str().unwrap_or_default() }

fn sections() -> Vec<Value> {
    let mut result = control_registry::sections();
    result.extend(control_ops::sections());
    result.extend(control_access::sections());
    result.extend(control_risk::sections());
    result.extend(crate::control_subscriptions::sections());
    result.extend(control_finance_api::sections());
    result.extend(control_adjustments::sections());
    result.extend(crate::control_expenses::sections());
    result.extend(control_invites::sections());
    result.extend(crate::control_developer_usage::sections());
    result.extend(crate::control_developer_approvals::sections());
    result
}

fn section_read_allowed(actor: &ControlActor, section: &str) -> bool {
    (!matches!(section, "backups" | "scenarios" | "notice-campaigns") || actor.role == "owner") && actor.allows(&format!("{section}.read"))
}

fn descriptor(actor: &ControlActor, section: &str) -> Api<Value> {
    if !slug(section) || !section_read_allowed(actor, section) {
        return Err(not_found());
    }
    let mut entry = sections().into_iter()
        .find(|value| label(&value["id"]) == section)
        .ok_or_else(not_found)?;
    section_controls(actor, section, &mut entry);
    Ok(entry)
}

fn bulk_options(section: &str) -> &'static [(&'static str,&'static str)] {
    match section {
        "users" => &[("revoke-sessions","Завершить сессии выбранных пользователей")],
        "cards" => &[("block","Заблокировать выбранные карты"),("unblock","Разблокировать выбранные карты")],
        "scheduled-payouts" => &[("payout","Выплатить одинаковую сумму выбранным мерчантам")],
        _ => &[],
    }
}

fn section_controls(actor: &ControlActor, section: &str, item: &mut Value) {
    redact_actions(actor, section, item);
    let allowed: Vec<Value> = bulk_options(section).iter().filter_map(|(id,label)| {
        actor.allows(&format!("{section}.{id}")).then(|| {
            if *id == "payout" {
                json!({"id":id,"label":label,"fields":[{"key":"amount_minor",
                    "label":"Сумма на одного мерчанта, в мин. ед.","type":"text","required":true}]})
            } else { json!({"id":id,"label":label}) }
        })
    }).collect();
    if !allowed.is_empty() { item["bulk_actions"] = json!(allowed); }
}

fn redact_actions(actor: &ControlActor, section: &str, item: &mut Value) {
    if let Some(actions) = item.get_mut("actions").and_then(Value::as_array_mut) {
        actions.retain(|action| {
            let id = label(&action["id"]);
            slug(id) && actor.allows(&format!("{section}.{id}"))
        });
    }
}

fn bounded_query(q: &str) -> Api<&str> {
    let q = q.trim();
    if q.chars().count() > 100 || q.chars().any(char::is_control) { return Err(bad("invalid_query")); }
    Ok(q)
}

fn check_sort<'a>(entry: &Value, request: &'a str) -> Api<&'a str> {
    if request.is_empty() { return Ok(request); }
    let column = request.strip_prefix('-').unwrap_or(request);
    if !slug(column)
        || !entry["columns"].as_array().is_some_and(|columns| columns.iter().any(|c| c["key"] == column)) {
        return Err(bad("invalid_sort"));
    }
    Ok(request)
}

async fn records(db: &SqlitePool, section: &str, q: &str, page: u32, sort: &str) -> Api<Value> {
    if let Some(value) = control_registry::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = control_ops::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = control_access::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = control_risk::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = crate::control_subscriptions::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = control_finance_api::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = control_adjustments::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = crate::control_expenses::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = control_invites::list(db, section, q, page, sort).await? { return Ok(value); }
    if let Some(value) = crate::control_developer_usage::list(db, section, q, page, sort).await? { return Ok(value); }
    crate::control_developer_approvals::list(db, section, q, page, sort).await?.ok_or_else(not_found)
}

async fn dashboard_attention(db: &SqlitePool, actor: &ControlActor) -> Api<Vec<Value>> {
    let mut queue = Vec::new();
    if actor.allows("incidents.read") {
        let entries: Vec<(String,String,String,i64)> = sqlx::query_as(
            "SELECT id,title,severity,created_at FROM control_incidents
             WHERE state IN ('open','investigating') AND severity IN ('critical','major')
             ORDER BY severity='critical' DESC,created_at DESC,id LIMIT 3"
        ).fetch_all(db).await?;
        queue.extend(entries.into_iter().map(|(id,label,status,created_at)|
            json!({"section":"incidents","id":id,"label":label,"status":status,"created_at":created_at})));
    }
    if actor.allows("reconciliation.read") {
        let entries: Vec<(String,String)> = sqlx::query_as(
            "SELECT id,kind FROM control_reconciliation ORDER BY id LIMIT 2"
        ).fetch_all(db).await?;
        queue.extend(entries.into_iter().map(|(id,kind)|
            json!({"section":"reconciliation","id":id,"label":match kind.as_str(){
              "bank_reserve"=>"Расхождение резервов банка", "payment_hold"=>"Расхождение по удержанию",
              "rolling_reserve"=>"Расхождение резерва мерчанта", _=>"Операция требует сверки"
            },"status":"mismatch","created_at":null})));
    }
    if actor.allows("scheduled-payouts.read") {
        let entries: Vec<(String,String,i64)> = sqlx::query_as(
            "SELECT id,merchant,next_run_at FROM control_payout_schedule_overview WHERE enabled=1
             AND next_run_at<unixepoch()-120 ORDER BY next_run_at,id LIMIT 2"
        ).fetch_all(db).await?;
        queue.extend(entries.into_iter().map(|(id,merchant,created_at)|
            json!({"section":"scheduled-payouts","id":id,"label":format!("Задержка выплаты: {merchant}"),
              "status":"overdue","created_at":created_at})));
    }
    queue.truncate(6);
    Ok(queue)
}

pub(crate) async fn bootstrap(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    let actor = control_access::actor(&app, &h).await?;
    let mut accessible: Vec<_> = sections().into_iter().filter(|section| {
        let id = label(&section["id"]);
        slug(id) && section_read_allowed(&actor,id)
    }).collect();
    for section in &mut accessible {
        let id = label(&section["id"]).to_owned();
        section_controls(&actor, &id, section);
    }
    let mut overview = Vec::new();
    if actor.allows("users.read") {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL").fetch_one(&app.db).await?;
        overview.push(json!({"label":"Пользователи","value":count}));
    }
    if actor.allows("merchants.read") {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM merchants").fetch_one(&app.db).await?;
        overview.push(json!({"label":"Мерчанты","value":count}));
    }
    if actor.allows("processing.read") {
        let count: i64 = sqlx::query_scalar(OPEN_AUTHORIZATIONS)
            .fetch_one(&app.db).await?;
        overview.push(json!({"label":"Открытые авторизации","value":count}));
    }
    if actor.allows("reports.read") {
        let rows: Vec<(String,String,String)> = sqlx::query_as(
            "SELECT a.currency,CAST(SUM(v.captured_amount) AS TEXT),CAST(SUM(v.fee_minor) AS TEXT)
             FROM payment_actions e JOIN payment_actuals v ON v.id=e.payment_id
             JOIN payment_context p ON p.id=e.payment_id JOIN accounts a ON a.id=p.merchant_account
             WHERE e.action='captured' AND e.created_at>=unixepoch()-86400 GROUP BY a.currency ORDER BY a.currency"
        ).fetch_all(&app.db).await?;
        for (currency,gross,fees) in rows {
            overview.push(json!({"label":"Списания за 24 часа","value":gross,"currency":currency,
              "unit":"minor","hint":"До учёта возвратов"}));
            overview.push(json!({"label":"Комиссии списаний за 24 часа","value":fees,"currency":currency,
              "unit":"minor","hint":"Начисленные комиссии до учёта возвратов"}));
        }
    }
    let attention = dashboard_attention(&app.db, &actor).await?;
    let units: Vec<(String, i64)> = sqlx::query_as("SELECT code,decimals FROM currencies ORDER BY code").fetch_all(&app.db).await?;
    let currency_units: std::collections::BTreeMap<_,_> = units.into_iter().collect();
    Ok(Json(json!({"actor":{"label":actor.label,"role":actor.role},"csrf":actor.csrf(),
        "sections": accessible, "overview":overview, "attention":attention, "currency_units":currency_units, "expires_at":actor.expires_at})))
}

pub(crate) async fn list(
    State(app): State<App>, h: HeaderMap, RoutePath(section): RoutePath<String>, Query(input): Query<ResourceQuery>,
) -> Api<Json<Value>> {
    let actor = control_access::actor(&app, &h).await?;
    let entry = descriptor(&actor, &section)?;
    let q = bounded_query(&input.q)?;
    let p = input.page.unwrap_or(1);
    if !(1..=100_000).contains(&p) { return Err(bad("invalid_page")); }
    let sort = check_sort(&entry, &input.sort)?;
    if !input.status.is_empty() {
        if !control_finance_api::valid_status(&section, &input.status) { return Err(bad("invalid_filter")); }
        return Ok(Json(control_finance_api::list_filtered(&app.db,&section,q,p,sort,&input.status).await?.ok_or_else(not_found)?));
    }
    Ok(Json(records(&app.db, &section, q, p, sort).await?))
}

pub(crate) async fn export_reports(State(app):State<App>, h:HeaderMap) -> Api<Response> {
    let actor = control_access::actor(&app, &h).await?;
    descriptor(&actor, "reports")?;
    throttle(&app, &format!("control-export:{}",actor.user_id), 12).await?;
    control_ops::export_reports(&app.db).await
}

pub(crate) async fn search(State(app): State<App>, h: HeaderMap, Query(input): Query<SearchQuery>) -> Api<Json<Value>> {
    let actor = control_access::actor(&app, &h).await?;
    let query = bounded_query(&input.q)?;
    if query.chars().count() < 2 { return Err(bad("invalid_query")); }
    throttle(&app, &format!("control-search:{}", actor.user_id), 24).await?;
    let mut groups = Vec::new();
    for entry in sections() {
        let section = label(&entry["id"]);
        if !slug(section) || !section_read_allowed(&actor,section) { continue; }
        let result = records(&app.db, section, query, 1, "").await?;
        let rows: Vec<&Value> = result["rows"].as_array().into_iter().flatten().take(3).collect();
        if !rows.is_empty() {
            if groups.len() >= 10 {
                return Ok(Json(json!({"groups": groups, "truncated": true})));
            }
            groups.push(json!({"section":section,"label":entry["label"],"columns":entry["columns"],"rows":rows,
                "total":result["total"]}));
        }
    }
    Ok(Json(json!({"groups":groups,"truncated":false})))
}

pub(crate) async fn detail(
    State(app): State<App>, h: HeaderMap, RoutePath((section, id)): RoutePath<(String, String)>,
) -> Api<Json<Value>> {
    let actor = control_access::actor(&app, &h).await?;
    descriptor(&actor, &section)?;
    if !valid_id(&id) || id == "new" { return Err(not_found()); }
    let mut result = if let Some(value) = control_registry::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = control_ops::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = control_access::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = control_risk::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = crate::control_subscriptions::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = control_finance_api::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = control_adjustments::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = crate::control_expenses::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = control_invites::detail(&app.db, &section, &id).await? { value }
        else if let Some(value) = crate::control_developer_usage::detail(&app.db, &section, &id).await? { value }
        else { crate::control_developer_approvals::detail(&app.db, &section, &id).await?.ok_or_else(not_found)? };
    redact_actions(&actor, &section, &mut result);
    if section == "admins" && id == actor.user_id { result["actions"] = json!([]); }
    if matches!(section.as_str(), "financial-operations" | "platform-expenses") && result["record"]["proposer"] == actor.user_id {
        if let Some(actions) = result["actions"].as_array_mut() {
            actions.retain(|a| !matches!(a["id"].as_str(),Some("approve" | "reject")));
        }
    }
    Ok(Json(result))
}

fn action_body(value: Value) -> Api<(String, Value, Vec<u8>)> {
    let Value::Object(mut fields) = value else { return Err(bad("invalid_action")); };
    let reason_value = fields.remove("reason").ok_or_else(||bad("reason_required"))?;
    let reason = reason_value.as_str().unwrap_or_default().trim();
    if !(4..=300).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err(bad("invalid_reason"));
    }
    if fields.len() > 20 || fields.keys().any(|key| !slug(key))
        || fields.values().any(|v| !matches!(v, Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Null)) {
        return Err(bad("invalid_action"));
    }
    let mut canonical = Map::new();
    let mut sorted: Vec<_> = fields.iter().collect();
    sorted.sort_by(|(a,_),(b,_)| a.cmp(b));
    for (key, value) in sorted { canonical.insert(key.clone(), value.clone()); }
    canonical.insert("reason".to_owned(), json!(reason));
    let bytes = serde_json::to_vec(&canonical).map_err(|_| bad("invalid_action"))?;
    fields.insert("reason".to_owned(), json!(reason));
    Ok((reason.to_owned(), Value::Object(fields), Sha256::digest(bytes).to_vec()))
}

async fn dispatch(
    tx: &mut Transaction<'_, Sqlite>, actor: &ControlActor, section: &str, id: &str, action: &str, body: &Value, key: Uuid,
) -> Api<Mutation> {
    if let Some(r) = control_registry::mutate(tx, actor, section, id, action, body).await? { return Ok(r); }
    if let Some(r) = control_ops::mutate(tx, actor, section, id, action, body).await? { return Ok(r); }
    if let Some(r) = control_access::mutate(tx, actor, section, id, action, body).await? { return Ok(r); }
    if let Some(r) = control_risk::mutate(tx, actor, section, id, action, body).await? { return Ok(r); }
    if let Some(r) = crate::control_subscriptions::mutate(tx, actor, section, id, action, body, key).await? { return Ok(r); }
    if let Some(r) = control_finance_api::mutate(tx, actor, section, id, action, body, key).await? { return Ok(r); }
    if let Some(r) = control_adjustments::mutate(tx, actor, section, id, action, body).await? { return Ok(r); }
    if let Some(r) = crate::control_expenses::mutate(tx, actor, section, id, action, body).await? { return Ok(r); }
    if let Some(r) = control_invites::mutate(tx, actor, section, id, action, body).await? { return Ok(r); }
    crate::control_developer_approvals::mutate(tx, actor, section, id, action, body).await?.ok_or_else(not_found)
}

fn receipt_projection(response: &Value) -> Value {
    // Operations are explicitly re-read through RBAC; immutable receipts retain
    // only identifiers and scalar result metadata, never records or secrets.
    const ALLOWED: &[&str] = &["id","status","version","enabled","amount_minor","basis_points","hold_seconds",
        "sessions_terminated","replayed","updated","count","decision_id","dispute_id","payment_id","expires_at"];
    let mut result = Map::new();
    result.insert("ok".to_owned(),json!(true));
    for field in ALLOWED {
        if let Some(value) = response.get(field).filter(|v| matches!(v,Value::Bool(_) | Value::Number(_) | Value::String(_))) {
            if let Some(s) = value.as_str() {
                if !valid_id(s) { continue; }
            }
            result.insert(field.to_string(),value.clone());
        }
    }
    Value::Object(result)
}

pub(crate) async fn act(
    State(app): State<App>, h: HeaderMap,
    RoutePath((section, id, action)): RoutePath<(String, String, String)>, Json(input): Json<Value>,
) -> Api<Json<Value>> {
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
    if bank_authority(&app) != Some(host.as_str()) || !h.contains_key(header::ORIGIN) || !browser::same_origin(&h, &host) {
        return Err(forbidden());
    }
    if !valid_id(&id) || id==":batch" || !slug(&section) || !slug(&action) { return Err(not_found()); }
    let actor = control_access::actor(&app, &h).await?;
    let desc = descriptor(&actor, &section)?;
    let permission = format!("{section}.{action}");
    if !actor.allows(&permission) { return Err(forbidden()); }
    if id == "new" && !desc["actions"].as_array().is_some_and(|options|
        options.iter().any(|a| label(&a["id"]) == action)) {
        return Err(not_found());
    }
    let key = idem(&h)?;
    let idem = key.to_string();
    let (reason, body, fingerprint) = action_body(input)?;
    throttle(&app, &format!("control-write:{}", actor.user_id), 30).await?;
    let mut tx = app.db.begin_with("BEGIN IMMEDIATE").await?;
    let current = control_access::require_mutation(&app, &mut tx, &h, &permission).await?;
    if current.user_id != actor.user_id || !section_read_allowed(&current,&section) { return Err(forbidden()); }

    let existing: Option<(String, String, String, Vec<u8>, String)> = sqlx::query_as(
        "SELECT section,resource_id,action,request_hash,response_json FROM control_operation_receipts WHERE actor_id=? AND idem=?"
    ).bind(&current.user_id).bind(&idem).fetch_optional(&mut *tx).await?;
    if let Some((old_section, old_id, old_action, old_fingerprint, response)) = existing {
        if old_section != section || old_id != id || old_action != action || old_fingerprint != fingerprint {
            return Err(conflict("idempotency_conflict"));
        }
        tx.commit().await?;
        return json_text(&response);
    }

    let result = dispatch(&mut tx, &current, &section, &id, &action, &body, key).await?;
    let response = receipt_projection(&result.response);
    let audit_id = if id == "new" { label(&response["id"]) } else { id.as_str() };
    if !valid_id(audit_id) || audit_id == "new" {
        return Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"invalid_action_result"));
    }
    control_access::append_audit(&mut tx, &current, AuditEvent {
        action: &permission, target_kind: &section, target_id: audit_id, reason: &reason,
        from_state: result.from_state.as_deref(), to_state: result.to_state.as_deref(),
    }).await?;
    sqlx::query("INSERT INTO control_operation_receipts(actor_id,idem,section,resource_id,action,request_hash,response_json) VALUES(?,?,?,?,?,?,?)")
        .bind(&current.user_id).bind(&idem).bind(&section).bind(&id).bind(&action)
        .bind(fingerprint).bind(response.to_string()).execute(&mut *tx).await?;
    tx.commit().await?;
    tracing::info!(event="control_action_committed", actor=%current.user_id, %section, %action, resource_id=%audit_id);
    Ok(Json(response))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BulkRequest {
    ids: Vec<Uuid>,
    reason: String,
    amount_minor: Option<String>,
}

pub(crate) async fn bulk(
    State(app): State<App>, h:HeaderMap, RoutePath((section,action)):RoutePath<(String,String)>,
    Json(input):Json<BulkRequest>,
) -> Api<Json<Value>> {
    let host = h.get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
    if bank_authority(&app) != Some(host.as_str()) || !h.contains_key(header::ORIGIN) || !browser::same_origin(&h,&host) {
        return Err(forbidden());
    }
    let actor = control_access::actor(&app, &h).await?;
    descriptor(&actor, &section)?;
    if !bulk_options(&section).iter().any(|(id,_)|*id==action) { return Err(not_found()); }
    let permission = format!("{section}.{action}");
    if !actor.allows(&permission) { return Err(forbidden()); }

    let mut ids = input.ids;
    if !(1..=25).contains(&ids.len()) || ids.iter().any(Uuid::is_nil) { return Err(bad("invalid_bulk_ids")); }
    ids.sort_unstable();
    if ids.windows(2).any(|p|p[0]==p[1]) { return Err(bad("invalid_bulk_ids")); }
    let payout = section=="scheduled-payouts" && action=="payout";
    let amount = match (payout,input.amount_minor.as_deref()) {
        (true,Some(s)) if s.bytes().all(|b|b.is_ascii_digit()) => Some(s.parse::<i64>().ok()
            .filter(|n|(1..=1_000_000_000_000).contains(n)).ok_or_else(||bad("invalid_amount"))?),
        (false,None) => None,
        _ => return Err(bad("invalid_bulk_action_fields")),
    };
    let (reason,body,_) = action_body(json!({"reason":input.reason}))?;
    let payload = json!({"ids":ids,"reason":reason,"amount_minor":amount.map(|n|n.to_string())});
    let fingerprint = Sha256::digest(serde_json::to_vec(&payload).map_err(|_|bad("invalid_action"))?).to_vec();
    let key=idem(&h)?;
    let idem=key.to_string();
    throttle(&app,&format!("control-bulk:{}",actor.user_id),8).await?;

    let mut tx=app.db.begin_with("BEGIN IMMEDIATE").await?;
    let current=control_access::require_mutation(&app,&mut tx,&h,&permission).await?;
    if current.user_id!=actor.user_id || !section_read_allowed(&current,&section) { return Err(forbidden()); }
    let existing: Option<(String,String,String,Vec<u8>,String)> = sqlx::query_as(
        "SELECT section,resource_id,action,request_hash,response_json FROM control_operation_receipts WHERE actor_id=? AND idem=?"
    ).bind(&current.user_id).bind(&idem).fetch_optional(&mut *tx).await?;
    if let Some((old_section,old_id,old_action,old_hash,response))=existing {
        if old_section!=section || old_id!=":batch" || old_action!=action || old_hash!=fingerprint {
            return Err(conflict("idempotency_conflict"));
        }
        tx.commit().await?;
        return json_text(&response);
    }

    let response = if let Some(amount) = amount {
        let mut rows = Vec::with_capacity(ids.len());
        for id in &ids {
            let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM control_payout_schedules WHERE merchant_id=?)")
                .bind(id.to_string()).fetch_one(&mut *tx).await?;
            if !exists { return Err(conflict("bulk_payout_schedule_missing")); }
            rows.push(core::control_finance::PayoutRow {merchant:*id,amount_minor:amount});
        }
        let result=core::control_finance::bulk_payout_in_tx(&mut tx,&current.user_id,&rows,key,&reason).await?;
        let outcomes=result["payouts"].as_array().ok_or(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"invalid_action_result"))?;
        if outcomes.len()!=ids.len() { return Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR,"invalid_action_result")); }
        let mut payout_ids=Vec::with_capacity(ids.len());
        for outcome in outcomes {
            let id=Uuid::parse_str(label(&outcome["id"])).map_err(|_|ApiError(StatusCode::INTERNAL_SERVER_ERROR,"invalid_action_result"))?;
            control_access::append_audit(&mut tx,&current,AuditEvent {
                action:&permission,target_kind:"payouts",target_id:&id.to_string(),reason:&reason,
                from_state:None,to_state:Some("completed"),
            }).await?;
            payout_ids.push(id);
        }
        json!({"ok":true,"updated":ids.len(),"ids":ids,"amount_minor":amount.to_string(),"payout_ids":payout_ids})
    } else {
        for id in &ids {
            let id=id.to_string();
            let state=dispatch(&mut tx,&current,&section,&id,&action,&body,key).await?;
            control_access::append_audit(&mut tx,&current,AuditEvent {
                action:&permission,target_kind:&section,target_id:&id,reason:&reason,
                from_state:state.from_state.as_deref(),to_state:state.to_state.as_deref(),
            }).await?;
        }
        json!({"ok":true,"updated":ids.len(),"ids":ids})
    };
    sqlx::query("INSERT INTO control_operation_receipts(actor_id,idem,section,resource_id,action,request_hash,response_json) VALUES(?,?,?,?,?,?,?)")
        .bind(&current.user_id).bind(&idem).bind(&section).bind(":batch").bind(&action)
        .bind(fingerprint).bind(response.to_string()).execute(&mut *tx).await?;
    tx.commit().await?;
    tracing::info!(event="control_bulk_committed",actor=%current.user_id,%section,%action,items=ids.len());
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_path_is_not_merchant_or_legacy_admin() {
        for p in ["/control", "/control/x", "/assets/control-center.js", "/api/v1/control/search"] {
            assert!(path_is_control(p));
        }
        for p in ["/controlling", "/api/v1/mini/admin", "/api/v1/pay", "/assets/control-center.json"] {
            assert!(!path_is_control(p));
        }
    }
    #[tokio::test]
    async fn kpi_uses_the_authorization_deadline() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        // A CTE supplies controlled timestamps while executing the exact production query.
        let fixture=format!("WITH payment_intents(status,expires_at,hold_expires_at) AS (VALUES
            ('authorized',unixepoch()-1,unixepoch()+90),
            ('authorized',unixepoch()+90,unixepoch()-1),
            ('authorized',unixepoch()+90,NULL),
            ('pending',unixepoch()+90,NULL)) {OPEN_AUTHORIZATIONS}");
        let count:i64=sqlx::query_scalar(&fixture).fetch_one(&pool).await.unwrap();
        assert_eq!(count,2);
    }
    #[test]
    fn controlled_identifiers_and_canonical_mutation_retry() {
        assert!(slug("central-banks"));
        assert!(!slug("central.banks"));
        assert!(valid_id("SIM:VLR"));
        assert!(valid_id("SIM:VLR/SIM:ELN"));
        assert!(!valid_id("abc/../def"));
        let (r, _, f) = action_body(json!({"reason":"   safe reason   ","b":5,"a":true})).unwrap();
        assert_eq!(r,"safe reason");
        assert_eq!(f,action_body(json!({"a":true,"reason":"safe reason","b":5})).unwrap().2);
        assert_ne!(f,action_body(json!({"a":true,"reason":"safe reason","b":6})).unwrap().2);
        assert!(action_body(json!({"reason":"no"})).is_err());
        assert!(action_body(json!({"reason":"a reason","bad":{"nested":true}})).is_err());
    }
}
