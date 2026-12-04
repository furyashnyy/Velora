use super::*;
use crate::{control_access::ControlActor, control_center::Mutation};
use crate::core::control_finance;

struct Resource {
    id: &'static str,
    label: &'static str,
    group: &'static str,
    columns: &'static [(&'static str, &'static str)],
    // Every SQL fragment is a compile-time constant. No request values enter SQL text.
    select: &'static str,
    order: &'static str,
}

const PROCESSING: Resource = Resource {
    id:"processing", label:"Карточный процессинг", group:"payments",
    columns:&[("id","Платёж"),("merchant","Мерчант"),("status","Статус"),("amount_minor","Сумма, мин. ед."),("created_at","Создан")],
    select:"SELECT p.id, json_object('id',p.id,'merchant',p.merchant,'terminal',p.terminal,'status',p.status,
      'amount_minor',CAST(p.amount AS TEXT),'currency','SIM:VLR','created_at',p.created_at,'changed_at',p.changed_at,
      'expires_at',p.expires_at,'hold_expires_at',p.hold_expires_at,'description',p.description) AS record FROM payment_context p",
    order:"created_at",
};
const TRANSACTIONS: Resource = Resource {
    id:"transactions", label:"Транзакции", group:"payments",
    columns:&[("id","Транзакция"),("operation","Операция"),("institution","Участник"),("currency","Валюта"),
        ("amount_minor","Сумма, мин. ед."),("created_at","Время")],
    select:"SELECT j.id, json_object('id',j.id,'operation',j.event_type,'institution',j.book,'currency',j.currency,
       'correlation',j.correlation,'initiator',j.actor,'amount_minor',CAST(-p.amount AS TEXT),'created_at',j.created_at) AS record
       FROM journal j JOIN postings p ON p.journal_id=j.id AND p.amount<0",
    order:"created_at",
};
const CLEARING: Resource = Resource {
    id:"clearing", label:"Межбанковские расчёты", group:"payments",
    columns:&[("id","Расчёт"),("operation","Операция"),("status","Статус"),("currency","Валюта"),("created_at","Время")],
    select:"SELECT b.id, json_object('id',b.id,'operation',b.event_type,'status','settled',
      'currency',json_extract(b.pairs,'$[0].currency'),'source_book',json_extract(b.pairs,'$[0].book'),
      'destination_book',json_extract(b.pairs,'$[#-1].book'),'leg_count',json_array_length(b.pairs),
      'created_at',b.created_at) AS record FROM settlement_batches b
      WHERE b.event_type='rtgs' OR EXISTS (
        SELECT 1 FROM json_each(b.pairs) e WHERE json_extract(e.value,'$.book')<>json_extract(b.pairs,'$[0].book')
      )",
    order:"created_at",
};
const RECEIPTS: Resource = Resource {
    id:"receipts", label:"Платёжные квитанции", group:"payments",
    columns:&[("id","Квитанция"),("payment_id","Платёж"),("merchant","Мерчант"),("status","Операция"),("created_at","Время")],
    select:"SELECT e.id, json_object('id',e.id,'payment_id',e.payment_id,'merchant',p.merchant,
      'status',e.action,'currency','SIM:VLR','operation_reference',e.journal_id,'created_at',e.created_at) AS record
      FROM payment_events e JOIN payment_context p ON p.id=e.payment_id WHERE e.action='captured'
      UNION ALL SELECT id,json_object('id',id,'payment_id',payment_id,'merchant',merchant,
      'status',kind,'currency',currency,'amount_minor',amount_minor,'created_at',created_at) AS record
      FROM control_refund_overview WHERE status='completed' ",
    order:"created_at",
};
const PAYOUTS: Resource = Resource {
    id:"payouts", label:"Выплаты мерчантам", group:"payments",
    columns:&[("id","Выплата"),("merchant","Мерчант"),("amount_minor","Сумма, мин. ед."),("status","Статус"),("created_at","Время")],
    select:"SELECT id,json_object('id',id,'merchant_id',merchant_id,'merchant',merchant,'actor',actor,'currency',currency,
       'amount_minor',CAST(amount_minor AS TEXT),'created_at',created_at,'status',status,'reason',reason) AS record FROM control_payout_overview",
    order:"created_at",
};
const RESERVE: Resource = Resource {
    id:"rolling-reserve", label:"Резерв мерчанта", group:"payments",
    columns:&[("id","Платёж"),("merchant","Мерчант"),("amount_minor","Сумма, мин. ед."),("status","Статус"),("release_at","Высвобождение")],
    select:"SELECT id,json_object('id',id,'merchant_id',merchant_id,'merchant',merchant,'currency',currency,
       'amount_minor',CAST(amount_minor AS TEXT),'basis_points',basis_points,'held_at',held_at,'release_at',release_at,
       'released_at',released_at,'status',status) AS record FROM control_reserve_overview",
    order:"release_at",
};
const RECONCILIATION: Resource = Resource {
    id:"reconciliation", label:"Финансовые сверки", group:"economy",
    columns:&[("id","Расхождение"),("kind","Сверка"),("currency","Валюта"),("expected_minor","Ожидаемо, мин. ед."),("observed_minor","Факт, мин. ед.")],
    select:"SELECT id,json_object('id',id,'kind',kind,'subject_id',subject_id,'currency',currency,
      'expected_minor',CAST(expected_minor AS TEXT),'observed_minor',CAST(observed_minor AS TEXT)) AS record FROM control_reconciliation",
    order:"id",
};
const REFUNDS: Resource = Resource {
    id:"refunds", label:"Возвраты", group:"payments",
    columns:&[("id","Возврат"),("payment_id","Платёж"),("merchant","Мерчант"),("kind","Тип"),
        ("amount_minor","Сумма, мин. ед."),("status","Статус"),("created_at","Время")],
    select:"SELECT id,json_object('id',id,'payment_id',payment_id,'merchant',merchant,'kind',kind,'currency',currency,
      'amount_minor',amount_minor,'fee_minor',fee_minor,'reserve_draw_minor',reserve_draw_minor,'initiator',actor,
      'reason',reason,'created_at',created_at,'status',status) AS record FROM control_refund_overview",
    order:"created_at",
};
const DISPUTES: Resource = Resource {
    id:"disputes", label:"Споры", group:"payments",
    columns:&[("id","Спор"),("payment_id","Платёж"),("merchant","Мерчант"),
       ("amount_minor","Сумма, мин. ед."),("status","Статус"),("opened_at","Открыт")],
    select:"SELECT id,json_object('id',id,'payment_id',payment_id,'merchant',merchant,'buyer_id',buyer_id,'currency',currency,
      'amount_minor',amount_minor,'opened_by',opened_by,'opened_at',opened_at,'reason',reason,'status',status,
      'decided_at',decided_at,'decided_by',decided_by,'decision_reason',decision_reason,'evidence_count',evidence_count) AS record
      FROM control_dispute_overview",
    order:"opened_at",
};
const SCHEDULED_PAYOUTS: Resource = Resource {
    id:"scheduled-payouts", label:"Графики выплат", group:"payments",
    columns:&[("id","Мерчант"),("merchant","Организация"),("enabled","Включён"),("next_run_at","Следующая выплата"),("last_status","Последний результат")],
    select:"SELECT id,json_object('id',id,'merchant',merchant,'enabled',json(CASE enabled WHEN 1 THEN 'true' ELSE 'false' END),
      'interval_seconds',interval_seconds,'minimum_minor',minimum_minor,'maximum_minor',maximum_minor,'retained_minor',retained_minor,
      'next_run_at',next_run_at,'changed_at',changed_at,'version',version,'last_status',last_status) AS record
      FROM control_payout_schedule_overview",
    order:"next_run_at",
};
const AUTO_CAPTURE: Resource = Resource {
    id:"auto-capture", label:"Режим списания", group:"payments",
    columns:&[("id","Мерчант"),("merchant","Организация"),("mode","Новые платежи"),("changed_at","Изменено")],
    select:"SELECT m.id,json_object('id',m.id,'merchant',c.name,'mode',CASE WHEN p.enabled=1 THEN 'automatic' ELSE 'manual' END,
      'changed_at',p.changed_at) AS record FROM merchants m JOIN companies c ON c.id=m.company_id
      LEFT JOIN control_auto_capture_policies p ON p.merchant_id=m.id",
    order:"changed_at",
};
const RESOURCES: &[Resource] = &[
    PROCESSING,TRANSACTIONS,CLEARING,RECEIPTS,PAYOUTS,RESERVE,RECONCILIATION,REFUNDS,DISPUTES,SCHEDULED_PAYOUTS,AUTO_CAPTURE
];

fn payment_fields() -> Value {
    json!([
        {"key":"merchant_id","label":"Идентификатор мерчанта","type":"text","required":true},
        {"key":"amount_minor","label":"Сумма в минимальных единицах","type":"text","required":true}
    ])
}

fn reserve_fields() -> Value {
    json!([
        {"key":"merchant_id","label":"Идентификатор мерчанта","type":"text","required":true},
        {"key":"basis_points","label":"Доля резерва (базисные пункты)","type":"number","required":true},
        {"key":"hold_seconds","label":"Срок хранения (секунды)","type":"number","required":true}
    ])
}

fn return_fields() -> Value {
    json!([
        {"key":"payment_id","label":"Идентификатор платежа","type":"text","required":true},
        {"key":"amount_minor","label":"Сумма в минимальных единицах","type":"text","required":true}
    ])
}

fn schedule_action(new: bool) -> Value {
    let mut fields = vec![
        json!({"key":"enabled","label":"Включить график","type":"checkbox"}),
        json!({"key":"interval_seconds","label":"Интервал (секунды, 3600–2678400)","type":"integer","required":true}),
        json!({"key":"minimum_minor","label":"Минимальная выплата (в мин. ед.)","type":"text","required":true}),
        json!({"key":"maximum_minor","label":"Максимальная выплата (в мин. ед.)","type":"text","required":true}),
        json!({"key":"retained_minor","label":"Неснижаемый остаток (в мин. ед.)","type":"text","required":true}),
    ];
    if new {
        fields.insert(0,json!({"key":"merchant_id","label":"Идентификатор мерчанта","type":"text","required":true}));
    } else {
        fields.push(json!({"key":"version","label":"Версия из карточки графика","type":"integer","required":true}));
    }
    json!({"id":"configure","label":if new {"Создать график"} else {"Изменить график"},"fields":fields})
}

fn statuses(section:&str) -> &'static [(&'static str,&'static str)] {
    match section {
        "processing" => &[("pending","Ожидает"),("authorized","Авторизован"),("captured","Списан"),
          ("cancelled","Отменён"),("expired","Истёк"),("refunded","Возвращён")],
        "refunds" | "payouts" => &[("completed","Проведён"),("mismatch","Требует сверки")],
        "disputes" => &[("open","Открыт"),("upheld","Удовлетворён"),("rejected","Отклонён")],
        "rolling-reserve" => &[("held","Удержан"),("due","Ожидает освобождения"),("released","Освобождён")],
        "receipts" => &[("captured","Списание"),("refund","Возврат"),("chargeback","Возврат по спору")],
        _ => &[],
    }
}

pub(crate) fn valid_status(section:&str,status:&str)->bool {
    statuses(section).iter().any(|(key,_)|*key==status)
}

pub(crate) fn sections() -> Vec<Value> {
    RESOURCES.iter().map(|r| {
        let actions = match r.id {
            "payouts" => json!([{"id":"create","label":"Провести выплату","fields":payment_fields()}]),
            "rolling-reserve" => json!([{"id":"configure","label":"Настроить резерв мерчанта","fields":reserve_fields()}]),
            "scheduled-payouts" => json!([schedule_action(true)]),
            "refunds" => json!([{"id":"create","label":"Провести возврат","fields":return_fields()}]),
            "disputes" => json!([{"id":"open","label":"Открыть спор","fields":return_fields()}]),
            _ => json!([]),
        };
        let mut section=json!({"id":r.id,"label":r.label,"group":r.group,"actions":actions,
            "columns":r.columns.iter().map(|(key,label)|json!({"key":key,"label":label})).collect::<Vec<_>>()});
        let options:Vec<_>=statuses(r.id).iter().map(|(value,label)|json!({"value":value,"label":label})).collect();
        if !options.is_empty() { section["filters"]=json!([{"key":"status","label":"Статус","options":options}]); }
        section
    }).collect()
}

fn get(section: &str) -> Option<&'static Resource> { RESOURCES.iter().find(|r| r.id==section) }

fn decode(record: &str) -> Result<Value, sqlx::Error> {
    serde_json::from_str(record).map_err(|error| sqlx::Error::Decode(Box::new(error)))
}

fn order(r: &Resource, sort: &str) -> String {
    let (requested, direction) = match sort.strip_prefix('-') {
        Some(key) => (key,"DESC"),
        None => (sort,"ASC"),
    };
    let (key,direction) = r.columns.iter().map(|(key,_)|*key).find(|key|*key==requested)
        .map_or((r.order, "DESC"),|key|(key,direction));
    if key == "id" { return format!("id {direction}"); }
    let expression = format!("json_extract(record,'$.{key}')");
    let expression = if key.ends_with("_minor") { format!("CAST({expression} AS INTEGER)") } else { expression };
    format!("{expression} {direction},id ASC")
}

pub(crate) async fn list(db:&SqlitePool, section:&str,q:&str,page:u32,sort:&str)
    -> Result<Option<Value>,sqlx::Error> {
    list_filtered(db,section,q,page,sort,"").await
}

pub(crate) async fn list_filtered(db:&SqlitePool, section:&str,q:&str,page:u32,sort:&str,status:&str)
    -> Result<Option<Value>,sqlx::Error> {
    let Some(r) = get(section) else { return Ok(None); };
    let filter = " WHERE (?='' OR json_extract(record,'$.status')=?) AND (?='' OR instr(lower(record),lower(?))>0)";
    let mut tx = db.begin().await?;
    let count = format!("SELECT count(*) FROM ({}){filter}",r.select);
    let total: i64 = sqlx::query_scalar(&count).bind(status).bind(status).bind(q).bind(q).fetch_one(&mut *tx).await?;
    let query = format!("SELECT record FROM ({}){filter} ORDER BY {} LIMIT 25 OFFSET ?",r.select,order(r,sort));
    let rows: Vec<String> = sqlx::query_scalar(&query).bind(status).bind(status).bind(q).bind(q).bind(i64::from(page.saturating_sub(1))*25)
        .fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let rows = rows.iter().map(|record|decode(record)).collect::<Result<Vec<_>,_>>()?;
    Ok(Some(json!({"rows":rows,"total":total,"page":page,"page_size":25})))
}

pub(crate) async fn detail(db:&SqlitePool,section:&str,id:&str)->Result<Option<Value>,sqlx::Error> {
    let Some(r)=get(section) else {return Ok(None);};
    let raw: Option<String> = sqlx::query_scalar(&format!("SELECT record FROM ({}) WHERE id=?",r.select))
        .bind(id).fetch_optional(db).await?;
    let Some(raw)=raw else {return Ok(None);};
    let mut record=decode(&raw)?;
    if section == "processing" {
        let events: Vec<String> = sqlx::query_scalar(
            "SELECT json_object('status',action,'created_at',created_at,'operation_reference',journal_id) FROM payment_events WHERE payment_id=? ORDER BY created_at,id")
            .bind(id).fetch_all(db).await?;
        record["events"]=json!(events.iter().map(|raw|decode(raw)).collect::<Result<Vec<_>,_>>()?);
    }
    let mut actions = json!([]);
    if section == "disputes" {
        let evidence: Vec<String> = sqlx::query_scalar(
            "SELECT json_object('id',id,'initiator',actor,'evidence',evidence,'created_at',created_at)
             FROM control_dispute_evidence WHERE dispute_id=? ORDER BY created_at,id LIMIT 100")
             .bind(id).fetch_all(db).await?;
        record["evidence"]=json!(evidence.iter().map(|raw|decode(raw)).collect::<Result<Vec<_>,_>>()?);
        if record["status"] == "open" {
            actions = json!([
                {"id":"evidence","label":"Добавить доказательство","fields":[{"key":"evidence","label":"Описание доказательства","type":"text","required":true}]},
                {"id":"uphold","label":"Удовлетворить и вернуть средства"},
                {"id":"reject","label":"Отклонить спор"}
            ]);
        }
    }
    if section == "scheduled-payouts" {
        actions = json!([schedule_action(false)]);
    }
    if section == "auto-capture" {
        actions = if record["mode"] == "automatic" {
            json!([{"id":"manual","label":"Проводить списание вручную"}])
        } else {
            json!([{"id":"automatic","label":"Автоматически списывать фиксированные платежи"}])
        };
    }
    Ok(Some(json!({"record":record,"actions":actions})))
}

fn amount_arg(body: &Value) -> Api<i64> {
    string(body,"amount_minor")?.parse::<i64>().ok().filter(|n|*n>0).ok_or_else(||bad("invalid_amount"))
}

fn number_arg(body: &Value, key:&str) -> Api<i64> {
    let value=&body[key];
    value.as_i64().or_else(||value.as_str().and_then(|s|s.parse::<i64>().ok())).ok_or_else(||bad("invalid_action"))
}

pub(crate) async fn mutate(tx:&mut Transaction<'_,Sqlite>,actor:&ControlActor,section:&str,id:&str,action:&str,body:&Value,key:Uuid)
    -> Api<Option<Mutation>> {
    let (response,to_state) = match (section,id,action) {
        ("payouts","new","create") => {
            let merchant = uuid_field(body,"merchant_id")?;
            let result = control_finance::payout_in_tx(tx,&actor.user_id,merchant,amount_arg(body)?,key,string(body,"reason")?).await?;
            (result,Some("completed".to_owned()))
        },
        ("rolling-reserve","new","configure") => {
            let merchant = uuid_field(body,"merchant_id")?;
            let mut result = control_finance::reserve_policy_in_tx(tx,&actor.user_id,merchant,number_arg(body,"basis_points")?,
                number_arg(body,"hold_seconds")?,string(body,"reason")?).await?;
            result["id"] = json!(merchant);
            (result,None)
        }
        ("scheduled-payouts",record_id,"configure") => {
            let new = record_id == "new";
            let merchant = if new { uuid_field(body,"merchant_id")? } else {
                Uuid::parse_str(record_id).map_err(|_|bad("invalid_action"))?
            };
            let settings = control_finance::PayoutSchedule {
                enabled: body["enabled"].as_bool().ok_or_else(||bad("invalid_action"))?,
                interval_seconds: number_arg(body,"interval_seconds")?,
                minimum_minor: number_arg(body,"minimum_minor")?,
                maximum_minor: number_arg(body,"maximum_minor")?,
                retained_minor: number_arg(body,"retained_minor")?,
                version: if new { 0 } else { number_arg(body,"version")? },
            };
            let status = if settings.enabled { "scheduled" } else { "paused" };
            let result = control_finance::payout_schedule_in_tx(tx,&actor.user_id,merchant,settings,string(body,"reason")?).await?;
            (result,Some(status.to_owned()))
        },
        ("auto-capture",record_id,mode @ ("manual"|"automatic")) => {
            let merchant = Uuid::parse_str(record_id).map_err(|_|bad("invalid_action"))?;
            let result = control_finance::auto_capture_policy_in_tx(tx,&actor.user_id,merchant,mode=="automatic",string(body,"reason")?).await?;
            (result,Some(mode.to_owned()))
        },
        ("refunds","new","create") => {
            let payment = uuid_field(body,"payment_id")?;
            let result = control_finance::refund_in_tx(tx,&actor.user_id,payment,amount_arg(body)?,key,string(body,"reason")?).await?;
            (result,Some("completed".to_owned()))
        },
        ("disputes","new","open") => {
            let payment = uuid_field(body,"payment_id")?;
            let result = control_finance::open_dispute_in_tx(tx,&actor.user_id,payment,amount_arg(body)?,string(body,"reason")?).await?;
            (result,Some("open".to_owned()))
        },
        ("disputes",record_id,"evidence") => {
            let dispute = Uuid::parse_str(record_id).map_err(|_|bad("invalid_action"))?;
            let result = control_finance::add_dispute_evidence_in_tx(tx,&actor.user_id,dispute,string(body,"evidence")?).await?;
            (result,None)
        },
        ("disputes",record_id,outcome @ ("uphold"|"reject")) => {
            let dispute = Uuid::parse_str(record_id).map_err(|_|bad("invalid_action"))?;
            let decision = if outcome=="uphold" {"upheld"} else {"rejected"};
            let result = control_finance::decide_dispute_in_tx(tx,&actor.user_id,dispute,decision,string(body,"reason")?).await?;
            (result,Some(decision.to_owned()))
        },
        _ => return Ok(None),
    };
    Ok(Some(Mutation {response,from_state:None,to_state}))
}
