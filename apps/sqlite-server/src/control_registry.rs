use crate::{bad, conflict, control_access::ControlActor, control_center::Mutation, Api, ApiError};
use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

const PAGE_SIZE: i64 = 25;

struct Registry {
    id: &'static str,
    label: &'static str,
    group: &'static str,
    columns: &'static [(&'static str, &'static str)],
    rows: &'static str,
}

const REGISTRIES: &[Registry] = &[
    Registry {
        id:"users", label:"Пользователи", group:"Участники",
        columns:&[("name","Логин"),("status","Состояние"),("created_at","Создан")],
        rows:"SELECT u.id,u.username AS name,
            CASE WHEN u.deleted_at IS NOT NULL THEN 'deleted' WHEN u.deletion_due_at IS NOT NULL THEN 'pending_deletion'
            WHEN s.user_id IS NOT NULL THEN 'suspended' ELSE 'active' END AS status,
            u.created_at, CAST(u.created_at AS INTEGER) AS order_value, '' AS extra,
            json_object('id',u.id,'name',u.username,'status',CASE WHEN u.deleted_at IS NOT NULL THEN 'deleted'
            WHEN u.deletion_due_at IS NOT NULL THEN 'pending_deletion' WHEN s.user_id IS NOT NULL THEN 'suspended' ELSE 'active' END,
            'created_at',datetime(u.created_at,'unixepoch')) AS record
            FROM users u LEFT JOIN admin_suspensions s ON s.user_id=u.id",
    },
    Registry {
        id:"banks", label:"Банки", group:"Участники",
        columns:&[("name","Наименование"),("currency","Валюта"),("status","Лицензия на вклады"),("clients","Клиенты")],
        rows:"SELECT i.id,i.name,CASE WHEN b.bank_id IS NOT NULL THEN 'liquidated' ELSE COALESCE(l.status,'unlicensed') END AS status,
            0 AS order_value,i.currency AS extra,
            json_object('id',i.id, 'name',i.name,'currency',i.currency,'status',CASE WHEN b.bank_id IS NOT NULL THEN 'liquidated' ELSE COALESCE(l.status,'unlicensed') END,
            'clients',(SELECT count(DISTINCT a.owner_id) FROM accounts a WHERE a.book=i.id AND a.kind='deposit')) AS record
            FROM institutions i LEFT JOIN institution_licenses l ON l.institution_id=i.id AND l.kind='deposit'
            LEFT JOIN control_liquidated_banks b ON b.bank_id=i.id WHERE i.kind='commercial_bank' ",
    },
    Registry {
        id:"bank-liquidations",label:"Ликвидация банков",group:"Участники",
        columns:&[("name","Банк"),("state","Решение"),("actor","Инициатор"),("created_at","Подача")],
        rows:"SELECT r.id,i.name,CASE d.decision WHEN 'approve' THEN 'liquidated' WHEN 'reject' THEN 'rejected' ELSE 'pending' END AS status,
          r.created_at AS order_value,u.username AS extra,
          json_object('id',r.id,'name',i.name,'bank_id',i.id,'actor',u.username,
          'status',CASE d.decision WHEN 'approve' THEN 'liquidated' WHEN 'reject' THEN 'rejected' ELSE 'pending' END,
          'state',CASE d.decision WHEN 'approve' THEN 'liquidated' WHEN 'reject' THEN 'rejected' ELSE 'pending' END,
          'created_at',datetime(r.created_at,'unixepoch')) AS record
          FROM control_bank_liquidation_requests r JOIN institutions i ON i.id=r.bank_id JOIN users u ON u.id=r.requester
          LEFT JOIN control_bank_liquidation_decisions d ON d.request_id=r.id",
    },
    Registry {
        id:"bank-applications",label:"Лицензирование банков",group:"Участники",
        columns:&[("name","Заявитель / банк"),("founder","Учредитель"),("capital_minor","Капитал, мин. ед."),("status","Статус"),("created_at","Подача")],
        rows:"SELECT a.id,a.name,a.status,a.created_at AS order_value,u.username AS extra,
         json_object('id',a.id,'name',a.name,'founder',u.username,'status',a.status,
         'capital_minor',CAST(a.capital AS TEXT),'created_at',datetime(a.created_at,'unixepoch')) AS record
         FROM bank_applications a JOIN users u ON u.id=a.founder",
    },
    Registry {
        id:"currency-charter-requests",label:"Регистрация валют",group:"Экономика",
        columns:&[("name","Название валюты"),("code","Код"),("bank_name","Эмитент"),("status","Статус"),("created_at","Подача")],
        rows:"SELECT r.id,r.currency_name AS name,COALESCE(d.decision,'pending') AS status,r.created_at AS order_value,
          r.code||' '||r.bank_name AS extra,json_object('id',r.id,'name',r.currency_name,'code',r.code,'bank_name',r.bank_name,
          'status',COALESCE(d.decision,'pending'),'created_at',datetime(r.created_at,'unixepoch')) AS record
          FROM control_currency_requests r LEFT JOIN control_currency_decisions d ON d.request_id=r.id",
    },
    Registry {
        id:"central-banks", label:"Центральные банки", group:"Участники",
        columns:&[("name","Наименование"),("currency","Валюта"),("key_bps","Ключевая ставка, б.п."),("monetary_base_minor","Монетарная база, мин. ед.")],
        rows:"SELECT i.id,i.name,'active' AS status,p.updated_at AS order_value,i.currency AS extra,
            json_object('id',i.id,'name',i.name,'currency',i.currency,'version',p.version,'key_bps',p.key_bps,
            'monetary_base_minor',CAST(COALESCE((SELECT sum(balance) FROM account_balances WHERE book=i.id
              AND currency=i.currency AND kind='reserve_liability'),0) AS TEXT)) AS record
            FROM institutions i JOIN cb_policy p ON p.cb=i.id WHERE i.kind='central_bank'",
    },
    Registry {
        id:"central-bank-proposals", label:"Решения центральных банков", group:"Экономика",
        columns:&[("name","Тип решения"),("central_bank","Центробанк"),("amount_minor","Сумма, мин. ед."),("status","Состояние"),("created_at","Создано")],
        rows:"SELECT p.id,p.kind AS name,COALESCE(d.decision,'pending') AS status,p.created_at AS order_value,p.cb AS extra,
            json_object('id',p.id,'name',p.kind,'central_bank',p.cb,'amount_minor',CAST(p.amount AS TEXT),
            'status',COALESCE(d.decision,'pending'),'created_at',datetime(p.created_at,'unixepoch')) AS record
            FROM cb_proposals p LEFT JOIN cb_decisions d ON d.proposal=p.id",
    },
    Registry {
        id:"currencies", label:"Валюты", group:"Участники",
        columns:&[("name","Валюта"),("code","Код"),("decimals","Точность"),("demand_minor","На депозитах, мин. ед.")],
        rows:"SELECT c.code AS id,c.name,'registered' AS status,0 AS order_value,c.code AS extra,
            json_object('id',c.code,'name',c.name,'code',c.code,'decimals',c.decimals,
            'demand_minor',CAST(COALESCE((SELECT SUM(balance) FROM account_balances a WHERE a.currency=c.code AND a.kind='deposit'),0) AS TEXT)) AS record FROM currencies c",
    },
    Registry {
        id:"fx", label:"Валютная биржа", group:"Экономика",
        columns:&[("name","Пара"),("status","Рынок"),("bid_minor","Покупка, мин. ед."),("ask_minor","Продажа, мин. ед."),("spread_minor","Спред, мин. ед.")],
        rows:"SELECT m.id,m.base||' / '||m.quote AS name,CASE m.active WHEN 1 THEN 'active' ELSE 'paused' END AS status,
            0 AS order_value,m.base||' '||m.quote AS extra,
            json_object('id',m.id,'name',m.base||' / '||m.quote,'status',CASE m.active WHEN 1 THEN 'active' ELSE 'paused' END,
            'bid_minor',CAST(book.bid AS TEXT),'ask_minor',CAST(book.ask AS TEXT),'spread_minor',CAST(book.ask-book.bid AS TEXT)) AS record
            FROM fx_markets m LEFT JOIN (SELECT market,MAX(CASE side WHEN 'buy' THEN price END) bid,
            MIN(CASE side WHEN 'sell' THEN price END) ask FROM fx_orders WHERE status='open' GROUP BY market) book ON book.market=m.id",
    },
    Registry {
        id:"cards", label:"Карты", group:"Платежи",
        columns:&[("name","Карта"),("holder","Держатель"),("issuer","Эмитент"),("currency","Валюта"),("status","Состояние"),("expires_at","Действует до")],
        rows:"SELECT c.id,COALESCE('•••• '||substr(v.number,-4),'VelCard') AS name,
            CASE WHEN c.status='closed' THEN 'closed' WHEN c.expires_at<=unixepoch() THEN 'expired'
              WHEN l.card_id IS NOT NULL THEN 'blocked' ELSE c.status END AS status,
            c.created_at AS order_value,u.username||' '||a.book||' '||c.currency AS extra,
            json_object('id',c.id,'name',COALESCE('•••• '||substr(v.number,-4),'VelCard'),'holder',u.username,
            'issuer',a.book,'currency',c.currency,'network',c.network,'status',CASE WHEN c.status='closed' THEN 'closed'
            WHEN c.expires_at<=unixepoch() THEN 'expired' WHEN l.card_id IS NOT NULL THEN 'blocked' ELSE c.status END,
            'expires_at',datetime(c.expires_at,'unixepoch')) AS record
            FROM virtual_cards c JOIN accounts a ON a.id=c.account_id JOIN users u ON u.id=c.owner_id
            LEFT JOIN virtual_card_numbers v ON v.card_id=c.id LEFT JOIN admin_card_locks l ON l.card_id=c.id",
    },
    Registry {
        id:"fast-pay", label:"Velora Fast Pay", group:"Платежи",
        columns:&[("name","Продавец"),("terminal","Терминал"),("amount_minor","Авторизация, мин. ед."),("returned_minor","Возвращено, мин. ед."),("status","Статус"),("created_at","Создан")],
        rows:"SELECT p.id,p.merchant AS name,CASE WHEN r.fully_refunded THEN 'refunded' ELSE p.status END AS status,p.created_at AS order_value,p.terminal AS extra,
            json_object('id',p.id,'name',p.merchant,'terminal',p.terminal,'currency','SIM:VLR','amount_minor',CAST(p.amount AS TEXT),
             'captured_minor',CAST(x.captured_amount AS TEXT),'returned_minor',CAST(r.returned_minor AS TEXT),
               'status',CASE WHEN r.fully_refunded THEN 'refunded' ELSE p.status END,
            'created_at',datetime(p.created_at,'unixepoch')) AS record FROM payment_context p
            JOIN payment_actuals x ON x.id=p.id JOIN control_payment_return_display r ON r.id=p.id WHERE x.payment_method='fast_pay'",
    },
];

fn registry(id: &str) -> Option<&'static Registry> {
    REGISTRIES.iter().find(|r| r.id == id)
}

pub(crate) fn sections() -> Vec<Value> {
    REGISTRIES.iter().map(|r| {
        let mut v=json!({"id":r.id,"label":r.label,"group":r.group,"columns":
             r.columns.iter().map(|(key,label)|json!({"key":key,"label":label})).collect::<Vec<_>>()});
        if r.id=="currencies" {
            v["actions"]=json!([action("request-charter","Запросить регистрацию валюты",vec![
                field("code","Три латинские буквы"),field("name","Название валюты"),
                field("bank_name","Название центрального банка"),
                field("proposer","Логин инициатора операций ЦБ"),field("reviewer","Логин проверяющего ЦБ"),
                field("daily_issue_cap_minor","Суточный предел эмиссии, мин. ед.")])]);
        }
        if r.id=="cards" {
            v["actions"]=json!([action("issue","Выпустить виртуальную карту",vec![
                field("deposit_id","UUID действующего счёта пользователя"),
                field("design","Дизайн: azure, midnight или lilac"),
                field("multicurrency","Мультивалютная: 0 — нет, 1 — да")])]);
        }
        v
    }).collect()
}

fn folded(column: &str) -> String {
    // SQLite's built-in lower() only case-folds ASCII. Handle the project's
    // primary Cyrillic locale directly, without relying on an ICU extension.
    "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ"
        .chars()
        .fold(format!("lower({column})"), |s, c| {
            format!(
                "replace({s},'{c}','{}')",
                c.to_lowercase().next().unwrap_or(c)
            )
        })
}

fn sort_expr(registry: &Registry, sort: &str) -> String {
    let (column, direction) = match sort.strip_prefix('-') {
        Some(column) => (column, "DESC"),
        None => (sort, "ASC"),
    };
    if !registry.columns.iter().any(|(key, _)| *key == column) {
        return "order_value DESC,id ASC".to_owned();
    }
    let raw = match column {
        "name" => folded("name"),
        "status" => "status".to_owned(),
        "created_at" => "order_value".to_owned(),
        _ => {
            // Column was checked against the static registry definition above.
            let p = format!("json_extract(record,'$.{column}')");
            if column.ends_with("_minor")
                || column.ends_with("_bps")
                || matches!(column, "clients" | "decimals")
            {
                format!("CAST({p} AS INTEGER)")
            } else {
                p
            }
        }
    };
    format!("({raw}) IS NULL,{raw} {direction},id ASC")
}

fn parse(raw: &str) -> Result<Value, sqlx::Error> {
    serde_json::from_str(raw).map_err(|error| sqlx::Error::Decode(Box::new(error)))
}

pub(crate) async fn list(
    pool: &SqlitePool,
    section: &str,
    q: &str,
    page: u32,
    sort: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(r) = registry(section) else {
        return Ok(None);
    };
    let mut tx = pool.begin().await?;
    let q: String = q
        .trim()
        .chars()
        .take(120)
        .flat_map(char::to_lowercase)
        .collect();
    // Bound parameters and instr treat %, _, and quotes as literal search characters.
    let folded_search = ["id", "name", "status", "extra"]
        .iter()
        .map(|column| format!("instr({},?1)>0", folded(column)))
        .collect::<Vec<_>>()
        .join(" OR ");
    let where_clause = format!(" WHERE ?1='' OR {folded_search}");
    let select = format!("WITH visible AS ({})", r.rows);
    let count = format!("{select} SELECT count(*) FROM visible {where_clause}");
    let total: i64 = sqlx::query_scalar(&count)
        .bind(&q)
        .fetch_one(&mut *tx)
        .await?;
    let page = i64::from(page.max(1)).min(((total + PAGE_SIZE - 1) / PAGE_SIZE).max(1));
    let order = sort_expr(r, sort);
    let query = format!(
        "{select} SELECT record FROM visible {where_clause} ORDER BY {order} LIMIT ?2 OFFSET ?3"
    );
    let rows: Vec<String> = sqlx::query_scalar(&query)
        .bind(q)
        .bind(PAGE_SIZE)
        .bind((page - 1) * PAGE_SIZE)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    let rows = rows
        .iter()
        .map(|value| parse(value))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(
        json!({"rows":rows,"total":total,"page":page,"page_size":PAGE_SIZE}),
    ))
}

const USER_DETAIL: &str = "SELECT json_object(
  'email_verified',u.email_verified,
  'telegram_linked',EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u.id),
  'mfa_enabled',EXISTS(SELECT 1 FROM mfa_factors WHERE user_id=u.id),
   'is_operator',(EXISTS(SELECT 1 FROM control_memberships WHERE user_id=u.id)
     OR EXISTS(SELECT 1 FROM admin_principals WHERE user_id=u.id)
     OR EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u.id AND telegram_id=?2)),
  'accounts',json((SELECT COALESCE(json_group_array(json_object(
     'id',id,'bank',book,'currency',currency,'balance_minor',CAST(balance AS TEXT))), '[]') FROM
       (SELECT * FROM account_balances WHERE owner_id=u.id ORDER BY currency,book LIMIT 50))),
  'cards',json((SELECT COALESCE(json_group_array(json_object('id',id,'status',status,'currency',currency)), '[]') FROM
       (SELECT id,status,currency FROM virtual_cards WHERE owner_id=u.id ORDER BY created_at DESC,id LIMIT 25))),
  'web_sessions',json((SELECT COALESCE(json_group_array(json_object('id',id,'started_at',datetime(created_at,'unixepoch'),
    'expires_at',datetime(expires_at,'unixepoch'))), '[]') FROM
      (SELECT m.id,m.created_at,s.expires_at FROM sessions s JOIN session_metadata m ON s.token_hash=m.token_hash
       WHERE s.user_id=u.id AND s.expires_at>unixepoch() ORDER BY m.seq DESC LIMIT 50))),
  'mini_sessions',(SELECT count(*) FROM mini_sessions WHERE user_id=u.id AND expires_at>unixepoch())
) FROM users u WHERE u.id=?1";

const BANK_DETAIL: &str = "SELECT json_object(
  'owners',json((SELECT COALESCE(json_group_array(json_object('id',u.id,'username',u.username)),'[]')
     FROM bank_management_roles m JOIN users u ON u.id=m.user_id WHERE m.bank=i.id AND m.role='owner')),
  'licenses',json((SELECT COALESCE(json_group_array(json_object('type',kind,'status',status)),'[]')
     FROM institution_licenses WHERE institution_id=i.id)),
   'capital_minor',(SELECT CAST(capital AS TEXT) FROM bank_applications WHERE institution_id=i.id),
  'liquidation_available',EXISTS(SELECT 1 FROM control_bank_liquidation_positions p WHERE p.bank_id=i.id),
  'liquidation_pending',EXISTS(SELECT 1 FROM control_bank_liquidation_requests q LEFT JOIN control_bank_liquidation_decisions d ON d.request_id=q.id
      WHERE q.bank_id=i.id AND d.request_id IS NULL),
  'liquidated_at',(SELECT datetime(created_at,'unixepoch') FROM control_liquidated_banks WHERE bank_id=i.id),
  'reserve_positions',json((SELECT COALESCE(json_group_array(json_object('currency',currency,
     'reserve_minor',reserve_minor,'liability_minor',liability_minor,'reconciled',reconciled)),'[]')
     FROM cb_bank_monitor WHERE bank=i.id))
) FROM institutions i WHERE i.id=?1";

const LIQUIDATION_DETAIL: &str = "SELECT json_object(
  'reason',q.reason,'review_reason',d.reason,'reviewer',(SELECT username FROM users WHERE id=d.reviewer),
  'decision_at',datetime(d.created_at,'unixepoch'),'settlement_id',f.settlement_id,
  'founding_capital_minor',CAST(a.capital AS TEXT),'founding_collateral_minor',CAST(a.collateral AS TEXT),
  'currently_eligible',EXISTS(SELECT 1 FROM control_bank_liquidation_positions b WHERE b.bank_id=q.bank_id))
  FROM control_bank_liquidation_requests q JOIN bank_applications a ON a.institution_id=q.bank_id
  LEFT JOIN control_bank_liquidation_decisions d ON d.request_id=q.id
  LEFT JOIN control_liquidated_banks f ON f.request_id=q.id WHERE q.id=?1";

const APPLICATION_DETAIL: &str = "SELECT json_object(
 'fee_minor',CAST(a.fee AS TEXT),'collateral_minor',CAST(a.collateral AS TEXT),
 'tariff_version',a.tariff_version,'institution_id',a.institution_id,
 'decision',d.decision,'decision_reason',d.reason,'decided_at',datetime(d.decided_at,'unixepoch'))
 FROM bank_applications a LEFT JOIN bank_decisions d ON d.application_id=a.id WHERE a.id=?1";

const CHARTER_REQUEST_DETAIL: &str = "SELECT json_object('requester',o.username,'central_bank_proposer',p.username,
 'central_bank_reviewer',r.username,'daily_issue_cap_minor',CAST(q.daily_issue_cap AS TEXT),
 'decision_by',(SELECT username FROM users WHERE id=d.actor_id),'reason',d.reason,'result_currency',d.charter_currency,
 'decided_at',datetime(d.decided_at,'unixepoch'))
 FROM control_currency_requests q JOIN users o ON o.id=q.requester_id JOIN users p ON p.id=q.proposer_id
 JOIN users r ON r.id=q.reviewer_id LEFT JOIN control_currency_decisions d ON d.request_id=q.id WHERE q.id=?1";

const CB_DETAIL: &str = "SELECT json_object('deposit_bps',p.deposit_bps,'lending_bps',p.lending_bps,
  'reserve_bps',p.reserve_bps,'daily_issue_cap_minor',CAST(p.daily_issue_cap AS TEXT),
  'updated_at',datetime(p.updated_at,'unixepoch'),
  'serviced_banks',json((SELECT COALESCE(json_group_array(json_object('id',bank,'name',name,'currency',currency,
    'reserve_minor',reserve_minor,'liability_minor',liability_minor,'reconciled',reconciled)),'[]')
    FROM (SELECT * FROM cb_bank_monitor WHERE cb=p.cb ORDER BY bank,currency LIMIT 50))),
  'facility_available',EXISTS(SELECT 1 FROM cb_facilities WHERE cb=p.cb)) FROM cb_policy p WHERE p.cb=?1";

const PROPOSAL_DETAIL: &str = "SELECT json_object('kind',p.kind,'member',u.username,'expected_version',p.expected_version,
 'key_bps',p.key_bps,'deposit_bps',p.deposit_bps,'lending_bps',p.lending_bps,'reserve_bps',p.reserve_bps,
 'reason',p.reason,'reviewer',(SELECT username FROM users WHERE id=d.reviewer),
 'review_reason',d.reason,'decided_at',datetime(d.decided_at,'unixepoch'))
 FROM cb_proposals p JOIN users u ON u.id=p.proposer LEFT JOIN cb_decisions d ON d.proposal=p.id WHERE p.id=?1";

const CURRENCY_DETAIL: &str = "SELECT json_object(
  'issuers',json((SELECT COALESCE(json_group_array(json_object('id',id,'name',name)),'[]')
    FROM institutions WHERE currency=?1 AND kind='central_bank')),
  'monetary_base_minor',CAST(COALESCE((SELECT sum(balance) FROM account_balances
    WHERE currency=?1 AND kind='reserve_liability'),0) AS TEXT))";

const FX_DETAIL: &str = "SELECT json_object(
  'lot_minor',CAST(m.lot_minor AS TEXT),
  'bid_lots',CAST(COALESCE((SELECT sum(remaining) FROM fx_orders WHERE market=m.id AND side='buy' AND status='open'),0) AS TEXT),
  'ask_lots',CAST(COALESCE((SELECT sum(remaining) FROM fx_orders WHERE market=m.id AND side='sell' AND status='open'),0) AS TEXT),
  'open_orders',json((SELECT COALESCE(json_group_array(json_object('id',id,'side',side,'price_minor',CAST(price AS TEXT),
    'lots',CAST(lots AS TEXT),'remaining',CAST(remaining AS TEXT))), '[]')
    FROM (SELECT id,side,price,lots,remaining FROM fx_orders WHERE market=m.id AND status='open' ORDER BY seq DESC LIMIT 25))),
  'trades',json((SELECT COALESCE(json_group_array(json_object('id',id,'price_minor',CAST(price AS TEXT),
    'lots',CAST(lots AS TEXT),'created_at',datetime(created_at,'unixepoch'))), '[]')
    FROM (SELECT id,price,lots,created_at FROM fx_trades WHERE market=m.id ORDER BY seq DESC LIMIT 25)))
) FROM fx_markets m WHERE m.id=?1";

const CARD_DETAIL: &str = "SELECT json_object('design',c.design,'version',c.version,
 'created_at',datetime(c.created_at,'unixepoch'),'owner_status',c.status,'admin_locked',l.card_id IS NOT NULL,
  'locked_at',datetime(l.created_at,'unixepoch'),
 'replacement_id',(SELECT n.card_id FROM control_card_issuances n WHERE n.replaces_card_id=c.id),
 'replaces_card_id',(SELECT n.replaces_card_id FROM control_card_issuances n WHERE n.card_id=c.id),
 'events',json((SELECT COALESCE(json_group_array(json_object('type',action,'version',version,
   'created_at',datetime(created_at,'unixepoch'))),'[]') FROM
   (SELECT action,version,created_at FROM card_events WHERE card_id=c.id ORDER BY version DESC LIMIT 25))))
 FROM virtual_cards c LEFT JOIN admin_card_locks l ON l.card_id=c.id WHERE c.id=?1";

const FAST_PAY_DETAIL: &str = "SELECT json_object('hold_expires_at',datetime(p.hold_expires_at,'unixepoch'),
  'expires_at',datetime(p.expires_at,'unixepoch'),'fee_minor',CAST(x.fee_minor AS TEXT),
 'returned_minor',CAST(r.returned_minor AS TEXT),
 'events',json((SELECT COALESCE(json_group_array(json_object('event',action,'created_at',datetime(created_at,'unixepoch'))),'[]')
    FROM (SELECT action,created_at FROM payment_actions WHERE payment_id=p.id ORDER BY created_at,id LIMIT 25)))
 ) FROM payment_intents p JOIN payment_actuals x ON x.id=p.id JOIN control_payment_return_display r ON r.id=p.id WHERE p.id=?1 AND x.payment_method='fast_pay'";

fn field(key: &str, label: &str) -> Value {
    // Decimal strings keep minor amounts and optimistic versions exact in JavaScript.
    json!({"key":key,"label":label,"type":"text","required":true})
}

fn action(id: &str, label: &str, fields: Vec<Value>) -> Value {
    json!({"id":id,"label":label,"fields":fields})
}

fn actions(section: &str, r: &Value) -> Vec<Value> {
    let stat = r["status"].as_str().unwrap_or("");
    let simple = |id, label| action(id, label, vec![]);
    let rename = || {
        action(
            "rename",
            "Изменить название",
            vec![field("name", "Новое название")],
        )
    };
    match section {
        "users" if r["operator_status"] == "protected" => vec![],
        "users" if stat == "active" => {
            let mut list = vec![simple("suspend", "Заблокировать доступ")];
            if r["web_sessions"].as_array().is_some_and(|s| !s.is_empty())
                || r["mini_sessions"].as_i64().unwrap_or(0) > 0
            {
                list.push(simple("revoke-sessions", "Завершить все сессии"));
            }
            list
        }
        "users" if stat == "suspended" => vec![simple("unsuspend", "Разблокировать доступ")],
        "currencies" => vec![rename()],
        "banks" => {
            if stat == "liquidated" {
                return vec![];
            }
            let mut list = vec![rename()];
            if r["liquidation_available"] == 1 && r["liquidation_pending"] == 0 {
                list.push(simple("request-liquidation", "Запросить ликвидацию банка"));
            }
            if r["id"] != "velora" && stat == "active" {
                list.push(simple(
                    "suspend-license",
                    "Приостановить лицензию на вклады",
                ));
            } else if r["id"] != "velora" && stat == "suspended" {
                list.push(simple("resume-license", "Возобновить лицензию на вклады"));
            }
            list
        }
        "bank-liquidations" if stat == "pending" => {
            let mut list = vec![simple("reject", "Отклонить ликвидацию")];
            if r["currently_eligible"] == 1 {
                list.insert(
                    0,
                    simple("approve", "Подтвердить ликвидацию и возврат капитала"),
                );
            }
            list
        }
        "bank-applications" if stat == "under_review" => vec![
            simple("approve", "Выдать лицензию и открыть банк"),
            simple("reject", "Отклонить заявку и освободить резерв"),
        ],
        "currency-charter-requests" if stat == "pending" => vec![
            simple("approve", "Зарегистрировать валюту"),
            simple("reject", "Отклонить регистрацию"),
        ],
        "central-banks" => {
            let version = || field("version", "Текущая версия политики (в карточке)");
            let mut list = vec![action(
                "propose-policy",
                "Запросить изменение ставок",
                vec![
                    version(),
                    field("key_bps", "Ключевая ставка, б.п."),
                    field("deposit_bps", "Депозитная ставка, б.п."),
                    field("lending_bps", "Кредитная ставка, б.п."),
                    field("reserve_bps", "Норма резервирования, б.п."),
                ],
            )];
            if r["facility_available"] == 1 {
                list.push(action(
                    "propose-issue",
                    "Предложить эмиссию",
                    vec![
                        version(),
                        field("amount_minor", "Сумма в минимальных единицах"),
                    ],
                ));
                list.push(action(
                    "propose-withdraw",
                    "Предложить изъятие",
                    vec![
                        version(),
                        field("amount_minor", "Сумма в минимальных единицах"),
                    ],
                ));
            }
            list
        }
        "central-bank-proposals" if stat == "pending" => vec![
            simple("approve", "Утвердить решение"),
            simple("reject", "Отклонить решение"),
        ],
        "fx" if stat == "active" => vec![simple("pause", "Закрыть приём новых заявок")],
        "fx" if stat == "paused" => vec![simple("resume", "Открыть приём заявок")],
        "cards" => {
            let mut list = vec![];
            if r["admin_locked"] == 1 {
                list.push(simple("unblock", "Снять административную блокировку"));
            } else if matches!(stat, "active" | "frozen") {
                list.push(simple("block", "Заблокировать операции по карте"));
            }
            if r["admin_locked"] != 1
                && r["owner_status"] != "frozen"
                && r["replacement_id"].is_null()
            {
                list.push(action(
                    "reissue",
                    "Перевыпустить на том же счёте",
                    vec![field("version", "Текущая версия карты (в карточке)")],
                ));
            }
            if r["owner_status"] != "closed" {
                list.push(action(
                    "close",
                    "Закрыть карту без возможности восстановления",
                    vec![field("version", "Текущая версия карты (в карточке)")],
                ));
            }
            list
        }
        _ => vec![],
    }
}

pub(crate) async fn detail(
    pool: &SqlitePool,
    section: &str,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(r) = registry(section) else {
        return Ok(None);
    };
    let mut tx = pool.begin().await?;
    let q = format!(
        "WITH visible AS ({}) SELECT record FROM visible WHERE id=?1",
        r.rows
    );
    let Some(raw) = sqlx::query_scalar::<_, String>(&q)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(None);
    };
    let extra = match section {
        "users" => USER_DETAIL,
        "banks" => BANK_DETAIL,
        "bank-applications" => APPLICATION_DETAIL,
        "bank-liquidations" => LIQUIDATION_DETAIL,
        "currency-charter-requests" => CHARTER_REQUEST_DETAIL,
        "central-banks" => CB_DETAIL,
        "central-bank-proposals" => PROPOSAL_DETAIL,
        "currencies" => CURRENCY_DETAIL,
        "fx" => FX_DETAIL,
        "cards" => CARD_DETAIL,
        "fast-pay" => FAST_PAY_DETAIL,
        _ => {
            return Err(sqlx::Error::Protocol(
                "unmapped control registry section".into(),
            ))
        }
    };
    let mut additional = sqlx::query_scalar(extra).bind(id);
    if section == "users" {
        additional = additional.bind(crate::control_access::configured_owner_telegram());
    }
    let additional: String = additional.fetch_one(&mut *tx).await?;
    tx.commit().await?;
    let mut record = parse(&raw)?;
    if let (Some(row), Value::Object(mut more)) = (record.as_object_mut(), parse(&additional)?) {
        if section == "users" {
            let protected = more.remove("is_operator").and_then(|v| v.as_i64()) == Some(1);
            if protected {
                more.insert("operator_status".into(), json!("protected"));
            }
        }
        row.extend(more);
    }
    Ok(Some(
        json!({"actions":actions(section,&record),"record":record}),
    ))
}

fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "not_found")
}
fn denied() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "forbidden")
}

fn cleaned<'a>(body: &'a Value, key: &str, min: usize, max: usize) -> Api<&'a str> {
    body[key]
        .as_str()
        .map(str::trim)
        .filter(|v| {
            (min..=max).contains(&v.chars().count())
                && !v.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
        })
        .ok_or_else(|| bad("invalid_field"))
}

fn number(body: &Value, key: &str, min: i64, max: i64) -> Api<i64> {
    body[key]
        .as_i64()
        .or_else(|| body[key].as_str().and_then(|s| s.parse::<i64>().ok()))
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| bad("invalid_number"))
}

fn change(from: &str, to: &str, response: Value) -> Option<Mutation> {
    Some(Mutation {
        from_state: Some(from.to_owned()),
        to_state: Some(to.to_owned()),
        response,
    })
}

async fn user_change(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
) -> Api<Option<Mutation>> {
    if !matches!(action, "suspend" | "unsuspend" | "revoke-sessions") {
        return Ok(None);
    }
    if actor.user_id == id {
        return Err(denied());
    }
    let (active,suspended,privileged): (bool,bool,bool)=sqlx::query_as(
        "SELECT deleted_at IS NULL AND deletion_due_at IS NULL,
         EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id),
         (EXISTS(SELECT 1 FROM control_memberships a WHERE a.user_id=u.id) OR EXISTS(SELECT 1 FROM admin_principals a WHERE a.user_id=u.id)
          OR EXISTS(SELECT 1 FROM telegram_links l WHERE l.user_id=u.id AND l.telegram_id=?2))
         FROM users u WHERE u.id=?1").bind(id).bind(crate::control_access::configured_owner_telegram()).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
    if !active || privileged {
        return Err(denied());
    }
    if action == "unsuspend" && suspended {
        sqlx::query("DELETE FROM admin_suspensions WHERE user_id=?")
            .bind(id)
            .execute(&mut **tx)
            .await?;
        return Ok(change(
            "suspended",
            "active",
            json!({"id":id,"status":"active"}),
        ));
    }
    if suspended || action == "unsuspend" {
        return Err(conflict("state_changed"));
    }
    if action == "suspend" {
        sqlx::query("INSERT INTO admin_suspensions(user_id,actor_id) VALUES(?,?)")
            .bind(id)
            .bind(&actor.user_id)
            .execute(&mut **tx)
            .await?;
        sqlx::query("UPDATE developer_keys SET revoked_at=unixepoch() WHERE user_id=? AND revoked_at IS NULL")
            .bind(id).execute(&mut **tx).await?;
    }
    // Browser sessions derived from a Mini session are linked by 0022 and removed
    // by its cascade. Explicitly delete both independent session kinds as well.
    let n = sqlx::query("DELETE FROM sessions WHERE user_id=? AND expires_at>unixepoch()")
        .bind(id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    let m = sqlx::query("DELETE FROM mini_sessions WHERE user_id=? AND expires_at>unixepoch()")
        .bind(id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    let status = if action == "suspend" {
        "suspended"
    } else {
        "active"
    };
    if n == 0 && m == 0 && action == "revoke-sessions" {
        return Err(conflict("no_sessions_to_revoke"));
    }
    Ok(change(
        "active",
        status,
        json!({"id":id,"status":status,"web_sessions_revoked":n,"mini_sessions_revoked":m}),
    ))
}

async fn card_change(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if id == "new" && action == "issue" {
        let deposit = Uuid::parse_str(cleaned(body, "deposit_id", 36, 36)?)
            .map_err(|_| bad("invalid_deposit"))?;
        let design = cleaned(body, "design", 4, 12)?;
        let multi = number(body, "multicurrency", 0, 1)? == 1;
        let result = velora_sqlite_core::business::issue_card_via_control(
            tx,
            &actor.user_id,
            deposit,
            design,
            multi,
        )
        .await?;
        return Ok(change("not_issued", "active", result));
    }
    if action == "reissue" {
        let previous = Uuid::parse_str(id).map_err(|_| not_found())?;
        let stat: String = sqlx::query_scalar("SELECT status FROM virtual_cards WHERE id=?")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(not_found)?;
        let r = velora_sqlite_core::business::reissue_card_via_control(
            tx,
            &actor.user_id,
            previous,
            number(body, "version", 1, i64::MAX)?,
        )
        .await?;
        return Ok(change(&stat, "replaced", r));
    }
    if action == "close" {
        let card = Uuid::parse_str(id).map_err(|_| not_found())?;
        let (old,): (String,) = sqlx::query_as("SELECT status FROM virtual_cards WHERE id=?")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(not_found)?;
        let response = velora_sqlite_core::business::close_card_via_control(
            tx,
            &actor.user_id,
            card,
            number(body, "version", 1, i64::MAX)?,
        )
        .await?;
        return Ok(change(&old, "closed", response));
    }
    if !matches!(action, "block" | "unblock") {
        return Ok(None);
    }
    let (locked,available):(bool,bool)=sqlx::query_as("SELECT EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=c.id),
        c.status IN ('active','frozen') AND c.expires_at>unixepoch() FROM virtual_cards c WHERE c.id=?")
        .bind(id).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
    if action == "block" {
        if !available || locked {
            return Err(conflict("state_changed"));
        }
        sqlx::query("INSERT INTO admin_card_locks(card_id,actor_id,reason) VALUES(?,?,?)")
            .bind(id)
            .bind(&actor.user_id)
            .bind(cleaned(body, "reason", 5, 500)?)
            .execute(&mut **tx)
            .await?;
        return Ok(change(
            "not_blocked",
            "blocked",
            json!({"id":id,"admin_locked":true}),
        ));
    }
    if !locked {
        return Err(conflict("state_changed"));
    }
    sqlx::query("DELETE FROM admin_card_locks WHERE card_id=?")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(change(
        "blocked",
        "not_blocked",
        json!({"id":id,"admin_locked":false}),
    ))
}

async fn propose(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    let kind = match action {
        "propose-policy" => "policy",
        "propose-issue" => "issue",
        "propose-withdraw" => "withdraw",
        _ => return Ok(None),
    };
    let (version,proposer,facility,operation_cap):(i64,bool,bool,i64)=sqlx::query_as(
        "SELECT p.version,EXISTS(SELECT 1 FROM cb_members m WHERE m.cb=p.cb AND m.user_id=?1 AND m.role='proposer'),
         EXISTS(SELECT 1 FROM cb_facilities f WHERE f.cb=p.cb),(SELECT value FROM settings WHERE key='cb_operation_max_minor')
         FROM cb_policy p WHERE p.cb=?2").bind(&actor.user_id).bind(id).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
    if !proposer {
        return Err(denied());
    }
    if version != number(body, "version", 1, i64::MAX)? {
        return Err(conflict("state_changed"));
    }
    let (key, deposit, lending, reserve, n) = if kind == "policy" {
        let key = number(body, "key_bps", 0, 10_000)?;
        (
            Some(key),
            Some(number(body, "deposit_bps", 0, key)?),
            Some(number(body, "lending_bps", key, 10_000)?),
            Some(number(body, "reserve_bps", 0, 10_000)?),
            None,
        )
    } else {
        if !facility {
            return Err(conflict("cb_facility_unavailable"));
        }
        (
            None,
            None,
            None,
            None,
            Some(number(
                body,
                "amount_minor",
                1,
                operation_cap.min(1_000_000_000),
            )?),
        )
    };
    let proposal = Uuid::new_v4().to_string();
    let reason = cleaned(body, "reason", 5, 500)?;
    // The existing CB proposal trigger verifies membership, daily/per-operation
    // controls and version. No money changes until independent approval.
    sqlx::query("INSERT INTO cb_proposals(id,cb,proposer,idem,kind,expected_version,key_bps,deposit_bps,lending_bps,reserve_bps,amount,reason)
          VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")
        .bind(&proposal).bind(id).bind(&actor.user_id).bind(&proposal).bind(kind).bind(version)
        .bind(key).bind(deposit).bind(lending).bind(reserve).bind(n).bind(reason).execute(&mut **tx).await.map_err(registry_error)?;
    Ok(change(
        "no_proposal",
        "pending",
        json!({"id":proposal,"central_bank":id,"status":"pending"}),
    ))
}

async fn decide(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if !matches!(action, "approve" | "reject") {
        return Ok(None);
    }
    let (eligible,finalized): (bool,bool)=sqlx::query_as(
        "SELECT p.proposer<>?1 AND EXISTS(SELECT 1 FROM cb_members m WHERE m.cb=p.cb AND m.user_id=?1 AND m.role='reviewer'),
         EXISTS(SELECT 1 FROM cb_decisions d WHERE d.proposal=p.id) FROM cb_proposals p WHERE p.id=?2")
        .bind(&actor.user_id).bind(id).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
    if !eligible {
        return Err(denied());
    }
    if finalized {
        return Err(conflict("state_changed"));
    }
    // The existing trigger creates the canonical settlement and atomically checks caps/reserves.
    sqlx::query("INSERT INTO cb_decisions(proposal,reviewer,decision,reason) VALUES(?,?,?,?)")
        .bind(id)
        .bind(&actor.user_id)
        .bind(action)
        .bind(cleaned(body, "reason", 5, 500)?)
        .execute(&mut **tx)
        .await
        .map_err(registry_error)?;
    Ok(change("pending", action, json!({"id":id,"status":action})))
}

fn registry_error(e: sqlx::Error) -> ApiError {
    match e.as_database_error().map(|x| x.message()) {
        Some("cb proposal forbidden or stale" | "cb decision forbidden or stale") => {
            conflict("state_changed")
        }
        Some("cb issue cap") => conflict("cb_issue_limit"),
        Some("cb facility funds or reserves") => conflict("insufficient_bank_reserves"),
        Some("cb facility unavailable") => conflict("cb_facility_unavailable"),
        _ => e.into(),
    }
}

async fn bank_application(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if !matches!(action, "approve" | "reject") {
        return Ok(None);
    }
    let application = Uuid::parse_str(id).map_err(|_| not_found())?;
    let response = velora_sqlite_core::institutions::bank_decide_in_tx(
        tx,
        &actor.user_id,
        application,
        action,
        cleaned(body, "reason", 5, 500)?,
    )
    .await?;
    if response["replayed"] == true {
        return Err(conflict("state_changed"));
    }
    let to = if action == "approve" {
        "active"
    } else {
        "rejected"
    };
    Ok(change("under_review", to, response))
}

async fn bank_license(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
) -> Api<Option<Mutation>> {
    if !matches!(action, "suspend-license" | "resume-license") {
        return Ok(None);
    }
    if id == "velora" {
        return Err(denied());
    }
    let regulator: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?)")
            .bind(&actor.user_id)
            .fetch_one(&mut **tx)
            .await?;
    if !regulator {
        return Err(denied());
    }
    let (state, pending): (String,bool)=sqlx::query_as("SELECT l.status,
         EXISTS(SELECT 1 FROM payment_intents p JOIN virtual_cards c ON c.id=p.card_id
           JOIN accounts a ON a.id=c.account_id WHERE p.status='authorized' AND a.book=i.id)
         FROM institutions i JOIN institution_licenses l ON l.institution_id=i.id AND l.kind='deposit'
         WHERE i.id=? AND i.kind='commercial_bank'").bind(id).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
    let (expected, to) = if action == "suspend-license" {
        ("active", "suspended")
    } else {
        ("suspended", "active")
    };
    if state != expected {
        return Err(conflict("state_changed"));
    }
    if pending && action == "suspend-license" {
        return Err(conflict("bank_has_open_authorizations"));
    }
    sqlx::query(
        "UPDATE institution_licenses SET status=?2 WHERE institution_id=?1 AND kind='deposit'",
    )
    .bind(id)
    .bind(to)
    .execute(&mut **tx)
    .await?;
    Ok(change(
        expected,
        to,
        json!({"id":id,"kind":"deposit","status":to}),
    ))
}

async fn request_charter(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    body: &Value,
) -> Api<Option<Mutation>> {
    let code = cleaned(body, "code", 3, 3)?.to_ascii_uppercase();
    if code.len() != 3 || !code.bytes().all(|c| c.is_ascii_uppercase()) {
        return Err(bad("invalid_currency_code"));
    }
    let name = cleaned(body, "name", 2, 64)?;
    let bank_name = cleaned(body, "bank_name", 3, 80)?;
    let proposer = cleaned(body, "proposer", 3, 32)?;
    let reviewer = cleaned(body, "reviewer", 3, 32)?;
    let cap = number(body, "daily_issue_cap_minor", 1, 1_000_000_000)?;
    if proposer == reviewer {
        return Err(bad("independent_review_required"));
    }
    let duplicates:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM currencies WHERE code='SIM:'||?1
        UNION SELECT 1 FROM control_currency_requests r LEFT JOIN control_currency_decisions d ON d.request_id=r.id
        WHERE r.code=?1 AND d.request_id IS NULL)").bind(&code).fetch_one(&mut **tx).await?;
    if duplicates {
        return Err(conflict("currency_code_unavailable"));
    }
    async fn get_user(tx: &mut Transaction<'_, Sqlite>, username: &str) -> Api<String> {
        sqlx::query_scalar("SELECT u.id FROM users u WHERE u.username=? AND u.deleted_at IS NULL
          AND u.deletion_due_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)")
          .bind(username).fetch_optional(&mut **tx).await?.ok_or_else(||bad("invalid_central_bank_member"))
    }
    let p = get_user(tx, proposer).await?;
    let r = get_user(tx, reviewer).await?;
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO control_currency_requests(id,code,currency_name,bank_name,proposer_id,reviewer_id,daily_issue_cap,requester_id)
         VALUES(?,?,?,?,?,?,?,?)").bind(&id).bind(&code).bind(name).bind(bank_name).bind(p).bind(r).bind(cap).bind(&actor.user_id)
         .execute(&mut **tx).await?;
    Ok(change(
        "no_request",
        "pending",
        json!({"id":id,"code":code,"status":"pending"}),
    ))
}

async fn decide_charter(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if !matches!(action, "approve" | "reject") {
        return Ok(None);
    }
    let (code,name,bank,proposer,reviewer,cap,requester,finalized,regulator):
        (String,String,String,String,String,i64,String,bool,bool)=sqlx::query_as(
        "SELECT r.code,r.currency_name,r.bank_name,p.username,q.username,r.daily_issue_cap,r.requester_id,
         EXISTS(SELECT 1 FROM control_currency_decisions d WHERE d.request_id=r.id),
         EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?1) FROM control_currency_requests r
         JOIN users p ON p.id=r.proposer_id JOIN users q ON q.id=r.reviewer_id WHERE r.id=?2")
        .bind(&actor.user_id).bind(id).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
    if requester == actor.user_id || !regulator {
        return Err(denied());
    }
    if finalized {
        return Err(conflict("state_changed"));
    }
    let reason = cleaned(body, "reason", 5, 500)?;
    let currency = if action == "approve" {
        let key = Uuid::parse_str(id).map_err(|_| not_found())?;
        let input = velora_sqlite_core::institutions::Charter {
            code: &code,
            currency_name: &name,
            bank_name: &bank,
            proposer: &proposer,
            reviewer: &reviewer,
            daily_issue_cap: cap,
        };
        let r = velora_sqlite_core::institutions::cb_charter_in_tx(tx, &actor.user_id, key, input)
            .await?;
        Some(
            r["currency"]
                .as_str()
                .ok_or_else(|| conflict("invalid_charter_state"))?
                .to_owned(),
        )
    } else {
        None
    };
    sqlx::query("INSERT INTO control_currency_decisions(request_id,actor_id,decision,reason,charter_currency) VALUES(?,?,?,?,?)")
        .bind(id).bind(&actor.user_id).bind(action).bind(reason).bind(&currency).execute(&mut **tx).await?;
    Ok(change(
        "pending",
        action,
        json!({"id":id,"status":action,"currency":currency}),
    ))
}

async fn request_bank_liquidation(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if id == "velora" {
        return Err(denied());
    }
    let (founder, regulator): (String, bool) = sqlx::query_as(
        "SELECT a.founder,EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?1)
           FROM bank_applications a WHERE a.institution_id=?2 AND a.status='active'",
    )
    .bind(&actor.user_id)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(not_found)?;
    if !regulator || founder == actor.user_id {
        return Err(denied());
    }
    let request = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO control_bank_liquidation_requests(id,bank_id,requester,reason) VALUES(?,?,?,?)")
      .bind(&request).bind(id).bind(&actor.user_id).bind(cleaned(body,"reason",5,500)?)
      .execute(&mut **tx).await.map_err(liquidation_error)?;
    Ok(change(
        "not_pending",
        "pending",
        json!({"id":request,"bank_id":id,"status":"pending"}),
    ))
}

async fn decide_bank_liquidation(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    id: &str,
    verb: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    if !matches!(verb, "approve" | "reject") {
        return Ok(None);
    }
    let (bank,allowed,decided):(String,bool,bool)=sqlx::query_as(
        "SELECT q.bank_id,q.requester<>?1 AND a.founder<>?1
             AND EXISTS(SELECT 1 FROM regulator_members WHERE user_id=?1),
         EXISTS(SELECT 1 FROM control_bank_liquidation_decisions d WHERE d.request_id=q.id)
         FROM control_bank_liquidation_requests q JOIN bank_applications a ON a.institution_id=q.bank_id WHERE q.id=?2")
        .bind(&actor.user_id).bind(id).fetch_optional(&mut **tx).await?.ok_or_else(not_found)?;
    if !allowed {
        return Err(denied());
    }
    if decided {
        return Err(conflict("state_changed"));
    }
    sqlx::query("INSERT INTO control_bank_liquidation_decisions(request_id,reviewer,decision,reason) VALUES(?,?,?,?)")
       .bind(id).bind(&actor.user_id).bind(verb).bind(cleaned(body,"reason",5,500)?)
       .execute(&mut **tx).await.map_err(liquidation_error)?;
    let status = if verb == "approve" {
        "liquidated"
    } else {
        "rejected"
    };
    Ok(change(
        "pending",
        status,
        json!({"id":id,"bank_id":bank,"status":status}),
    ))
}

fn liquidation_error(e: sqlx::Error) -> ApiError {
    match e.as_database_error().map(|x| x.message()) {
        Some("liquidation unavailable or unauthorized") => {
            conflict("liquidation_outstanding_positions")
        }
        Some("liquidation already pending") => conflict("liquidation_already_pending"),
        Some("liquidation independent regulator required") => denied(),
        Some("bank liquidated") => conflict("bank_liquidated"),
        _ => e.into(),
    }
}

pub(crate) async fn mutate(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &ControlActor,
    section: &str,
    id: &str,
    action: &str,
    body: &Value,
) -> Api<Option<Mutation>> {
    match section {
        "users" => return user_change(tx, actor, id, action).await,
        "cards" => return card_change(tx, actor, id, action, body).await,
        "central-banks" => return propose(tx, actor, id, action, body).await,
        "central-bank-proposals" => return decide(tx, actor, id, action, body).await,
        "bank-liquidations" => return decide_bank_liquidation(tx, actor, id, action, body).await,
        "banks" if action == "request-liquidation" => {
            return request_bank_liquidation(tx, actor, id, body).await
        }
        "bank-applications" => return bank_application(tx, actor, id, action, body).await,
        "currency-charter-requests" => return decide_charter(tx, actor, id, action, body).await,
        "banks" if matches!(action, "suspend-license" | "resume-license") => {
            return bank_license(tx, actor, id, action).await
        }
        "currencies" if id == "new" && action == "request-charter" => {
            return request_charter(tx, actor, body).await
        }
        _ => {}
    }
    let out = match (section, action) {
        ("banks" | "currencies", "rename") => {
            let name = cleaned(body, "name", 3, 80)?;
            let (exists, used, write) = if section == "banks" {
                (
                    "SELECT EXISTS(SELECT 1 FROM institutions WHERE id=? AND kind='commercial_bank')",
                    "SELECT EXISTS(SELECT 1 FROM institutions WHERE id<>?1 AND lower(name)=lower(?2)
                     UNION SELECT 1 FROM bank_applications WHERE institution_id IS NULL AND status='under_review' AND lower(name)=lower(?2))",
                    "UPDATE institutions SET name=?2 WHERE id=?1 AND kind='commercial_bank' AND name<>?2"
                )
            } else {
                (
                    "SELECT EXISTS(SELECT 1 FROM currencies WHERE code=?)",
                    "SELECT EXISTS(SELECT 1 FROM currencies WHERE code<>?1 AND lower(name)=lower(?2))",
                    "UPDATE currencies SET name=?2 WHERE code=?1 AND name<>?2"
                )
            };
            if !sqlx::query_scalar::<_, bool>(exists)
                .bind(id)
                .fetch_one(&mut **tx)
                .await?
            {
                return Err(not_found());
            }
            let used = used
                .replace("lower(name)", &folded("name"))
                .replace("lower(?2)", &folded("?2"));
            if sqlx::query_scalar::<_, bool>(&used)
                .bind(id)
                .bind(name)
                .fetch_one(&mut **tx)
                .await?
            {
                return Err(conflict("name_unavailable"));
            }
            let n = sqlx::query(write)
                .bind(id)
                .bind(name)
                .execute(&mut **tx)
                .await?
                .rows_affected();
            if n == 0 {
                return Err(conflict("state_changed"));
            }
            change("registered", "renamed", json!({"id":id,"name":name}))
        }
        ("fx", "pause" | "resume") => {
            let active: bool = sqlx::query_scalar("SELECT active FROM fx_markets WHERE id=?")
                .bind(id)
                .fetch_optional(&mut **tx)
                .await?
                .ok_or_else(not_found)?;
            let requested = action == "resume";
            if requested == active {
                return Err(conflict("state_changed"));
            }
            sqlx::query("UPDATE fx_markets SET active=?2 WHERE id=?1")
                .bind(id)
                .bind(requested)
                .execute(&mut **tx)
                .await?;
            let to = if requested { "active" } else { "paused" };
            change(
                if active { "active" } else { "paused" },
                to,
                json!({"id":id,"status":to}),
            )
        }
        _ => None,
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    use velora_sqlite_core as core;

    struct TestDb(PathBuf, SqlitePool);
    impl TestDb {
        async fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("velora-control-registry-{}.db", Uuid::new_v4()));
            let pool = core::open(&path).await.unwrap();
            Self(path, pool)
        }
    }
    impl Drop for TestDb {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm"] {
                let _ = fs::remove_file(format!("{}{suffix}", self.0.display()));
            }
        }
    }

    async fn test_user(pool: &SqlitePool, name: &str, token: &[u8; 32]) -> core::Registration {
        core::register(pool, name, "$argon2id$registry-test", token)
            .await
            .unwrap()
    }
    async fn issue(pool: &SqlitePool, token: &[u8; 32]) -> String {
        core::business::issue_card(pool, token, Uuid::new_v4(), "azure", "velora", "SIM:VLR")
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn registry_lists_and_details_safe_fields_and_exact_amounts() {
        let db = TestDb::new().await;
        let pool = &db.1;
        let actor = test_user(pool, "test_admin_observer", &[1; 32]).await;
        let card = issue(pool, &[1; 32]).await;
        // Every published statement should prepare against the actual migration tree.
        for r in REGISTRIES {
            for (key, _) in r.columns {
                let p = list(pool, r.id, "", 1, &format!("-{key}"))
                    .await
                    .unwrap()
                    .unwrap();
                assert!(p["rows"].is_array());
            }
        }
        let currency = list(pool, "currencies", "ВеЛоРа", 1, "name")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(currency["rows"].as_array().unwrap().len(), 1);
        assert_eq!(currency["rows"][0]["id"], "SIM:VLR");
        assert_eq!(
            list(pool, "currencies", "'%_", 1, "")
                .await
                .unwrap()
                .unwrap()["total"],
            0
        );
        let mut ids = vec![
            ("users", actor.user_id),
            ("cards", card),
            ("banks", "velora".into()),
            ("currencies", "SIM:VLR".into()),
            ("central-banks", "cb-vlr".into()),
        ];
        let market: String = sqlx::query_scalar("SELECT id FROM fx_markets LIMIT 1")
            .fetch_one(pool)
            .await
            .unwrap();
        ids.push(("fx", market));
        for (r, id) in ids {
            let data = detail(pool, r, &id).await.unwrap().unwrap();
            assert_eq!(data["record"]["id"], id);
            let output = data.to_string();
            for forbidden in ["argon2", "token_hash", "sealed", "cvv", "password_hash"] {
                assert!(!output.contains(forbidden), "{r} exposes {forbidden}");
            }
            if r == "users" {
                assert_eq!(data["record"]["accounts"][0]["balance_minor"], "100000");
                assert_eq!(data["record"]["web_sessions"].as_array().unwrap().len(), 1);
            }
            if r == "cards" {
                let full: String =
                    sqlx::query_scalar("SELECT number FROM virtual_card_numbers WHERE card_id=?")
                        .bind(&id)
                        .fetch_one(pool)
                        .await
                        .unwrap();
                assert!(!output.contains(&full));
                assert!(data["record"]["name"]
                    .as_str()
                    .unwrap()
                    .ends_with(&full[full.len() - 4..]));
            }
        }
    }

    #[tokio::test]
    async fn registry_legacy_and_actor_locks_are_canonical() {
        let db = TestDb::new().await;
        let pool = &db.1;
        let actor = test_user(pool, "test_actor", &[1; 32]).await;
        let customer = test_user(pool, "test_customer", &[2; 32]).await;
        let card = issue(pool, &[2; 32]).await;
        sqlx::query(
            "INSERT INTO admin_card_locks(card_id,actor_id,reason) VALUES(?,?,'registry test')",
        )
        .bind(&card)
        .bind(&actor.user_id)
        .execute(pool)
        .await
        .unwrap();
        let card_result = detail(pool, "cards", &card).await.unwrap().unwrap();
        assert_eq!(card_result["record"]["status"], "blocked");
        let eligible: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payment_eligible_cards WHERE id=?)")
                .bind(&card)
                .fetch_one(pool)
                .await
                .unwrap();
        assert!(!eligible);
        // Existing customer cannot undo this restriction by changing own card state.
        let card_uid = Uuid::parse_str(&card).unwrap();
        core::business::change_card(pool, &[2; 32], card_uid, 1, "frozen")
            .await
            .unwrap();
        assert!(
            core::business::change_card(pool, &[2; 32], card_uid, 2, "active")
                .await
                .is_err()
        );
        assert!(
            sqlx::query("INSERT INTO admin_suspensions(user_id) VALUES(?)")
                .bind(&customer.user_id)
                .execute(pool)
                .await
                .is_err()
        );
        sqlx::query("INSERT INTO admin_suspensions(user_id,actor_id) VALUES(?,?)")
            .bind(&customer.user_id)
            .bind(&actor.user_id)
            .execute(pool)
            .await
            .unwrap();
        // A legacy restriction must deny even a session inserted before the restriction.
        assert!(core::business::cards(pool, &[2; 32]).await.is_err());
        let susp = detail(pool, "users", &customer.user_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(susp["record"]["status"], "suspended");
        assert!(
            sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+900)")
                .bind(vec![3u8; 32])
                .bind(&customer.user_id)
                .execute(pool)
                .await
                .is_err()
        );
        let forbidden=sqlx::query("INSERT INTO admin_card_locks(card_id,telegram_admin_id,actor_id,reason) VALUES(?,123,?,'test reason')")
            .bind(&card).bind(&actor.user_id).execute(pool).await;
        assert!(forbidden.is_err());
        assert!(sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(pool)
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn registry_writes_follow_canonical_guards() {
        let db = TestDb::new().await;
        let pool = &db.1;
        let proposer = crate::control_access::test_actor(
            test_user(pool, "control_proposer", &[11; 32]).await.user_id,
        );
        let reviewer = crate::control_access::test_actor(
            test_user(pool, "control_reviewer", &[12; 32]).await.user_id,
        );
        let user = test_user(pool, "control_customer", &[13; 32]).await;
        let card = issue(pool, &[13; 32]).await;
        let reason = json!({"reason":"Verified test reason"});
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        mutate(&mut tx, &proposer, "cards", &card, "block", &reason)
            .await
            .unwrap()
            .unwrap();
        mutate(&mut tx, &proposer, "cards", &card, "unblock", &reason)
            .await
            .unwrap()
            .unwrap();
        let mv = mutate(
            &mut tx,
            &proposer,
            "users",
            &user.user_id,
            "suspend",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(mv.response["web_sessions_revoked"], 1);
        assert!(mutate(
            &mut tx,
            &proposer,
            "users",
            &proposer.user_id,
            "suspend",
            &reason
        )
        .await
        .is_err());
        mutate(
            &mut tx,
            &proposer,
            "users",
            &user.user_id,
            "unsuspend",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id=?")
            .bind(&user.user_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, 0);
        let name = json!({"name":"вЕлОрА","reason":"Rename test"});
        assert!(
            mutate(&mut tx, &proposer, "currencies", "SIM:NVA", "rename", &name)
                .await
                .is_err()
        );
        sqlx::query("INSERT INTO cb_members(cb,user_id,role) VALUES('cb-vlr',?1,'proposer'),('cb-vlr',?1,'reviewer'),('cb-vlr',?2,'reviewer')")
            .bind(&proposer.user_id).bind(&reviewer.user_id).execute(&mut *tx).await.unwrap();
        let before:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=(SELECT fund FROM cb_facilities WHERE cb='cb-vlr')")
            .fetch_one(&mut *tx).await.unwrap();
        let propose = mutate(
            &mut tx,
            &proposer,
            "central-banks",
            "cb-vlr",
            "propose-issue",
            &json!({"version":"1","amount_minor":"10","reason":"Verified test issue"}),
        )
        .await
        .unwrap()
        .unwrap();
        let id = propose.response["id"].as_str().unwrap();
        assert!(mutate(
            &mut tx,
            &proposer,
            "central-bank-proposals",
            id,
            "approve",
            &reason
        )
        .await
        .is_err());
        mutate(
            &mut tx,
            &reviewer,
            "central-bank-proposals",
            id,
            "approve",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        assert!(mutate(
            &mut tx,
            &reviewer,
            "central-bank-proposals",
            id,
            "approve",
            &reason
        )
        .await
        .is_err());
        let after:i64=sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=(SELECT fund FROM cb_facilities WHERE cb='cb-vlr')")
            .fetch_one(&mut *tx).await.unwrap();
        assert_eq!(after, before + 10);
        tx.commit().await.unwrap();
        assert!(core::business::cards(pool, &[13; 32]).await.is_err());
        let proposal = detail(pool, "central-bank-proposals", id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(proposal["record"]["status"], "approve");
    }

    #[tokio::test]
    async fn registry_fast_pay_does_not_claim_card_checkouts() {
        let db = TestDb::new().await;
        let pool = &db.1;
        sqlx::query("UPDATE settings SET value=100000000 WHERE key='starter_grant_minor'")
            .execute(pool)
            .await
            .unwrap();
        let owner = [21; 32];
        let buyer = [22; 32];
        test_user(pool, "control_merchant", &owner).await;
        let buyer_id = test_user(pool, "control_buyer", &buyer).await.user_id;
        sqlx::query(
            "UPDATE users SET email='mini-test@example.invalid',email_verified=1 WHERE id=?",
        )
        .bind(&buyer_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,12345678)")
            .bind(&buyer_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO mini_consents(user_id) VALUES(?)")
            .bind(&buyer_id)
            .execute(pool)
            .await
            .unwrap();
        let mini_token = [23u8; 32];
        sqlx::query("INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+604800)")
            .bind(mini_token.as_slice()).bind(&buyer_id).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO mini_bank_sessions(token_hash,mini_token_hash) VALUES(?,?)")
            .bind(buyer.as_slice())
            .bind(mini_token.as_slice())
            .execute(pool)
            .await
            .unwrap();
        fn result_id(v: Value) -> Uuid {
            Uuid::parse_str(v["id"].as_str().unwrap()).unwrap()
        }
        let v = core::business::company_quote(pool, &owner).await.unwrap()["version"]
            .as_i64()
            .unwrap();
        let co = result_id(
            core::business::establish(pool, &owner, Uuid::new_v4(), "Registry test merchant", v)
                .await
                .unwrap(),
        );
        let v = core::network::quote(pool, &owner).await.unwrap()["version"]
            .as_i64()
            .unwrap();
        let m = result_id(
            core::network::register_merchant(pool, &owner, Uuid::new_v4(), co, v)
                .await
                .unwrap(),
        );
        let t = result_id(
            core::network::register_terminal(
                pool,
                &owner,
                Uuid::new_v4(),
                m,
                v,
                "Fast Pay fixture",
            )
            .await
            .unwrap(),
        );
        let payment = result_id(
            core::network::create(
                pool,
                &owner,
                Uuid::new_v4(),
                t,
                237,
                "Test",
                Default::default(),
            )
            .await
            .unwrap(),
        );
        let ordinary = result_id(
            core::network::create(
                pool,
                &owner,
                Uuid::new_v4(),
                t,
                180,
                "Test",
                Default::default(),
            )
            .await
            .unwrap(),
        );
        assert_eq!(
            list(pool, "fast-pay", "", 1, "").await.unwrap().unwrap()["total"],
            0
        );
        let card = Uuid::parse_str(&issue(pool, &buyer).await).unwrap();
        core::network::authorize_fast_pay(pool, &buyer, payment, card, 237)
            .await
            .unwrap();
        core::network::step(pool, &buyer, ordinary, "authorize", Some(card), Some(180))
            .await
            .unwrap();
        let r = list(pool, "fast-pay", "", 1, "-amount_minor")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(r["total"], 1);
        assert_eq!(r["rows"][0]["id"], payment.to_string());
        assert_eq!(r["rows"][0]["amount_minor"], "237");
        assert!(detail(pool, "fast-pay", &ordinary.to_string())
            .await
            .unwrap()
            .is_none());
        let result = detail(pool, "fast-pay", &payment.to_string())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result["record"]["status"], "authorized");
        assert_eq!(result["record"]["events"].as_array().unwrap().len(), 2);
        assert_eq!(result["record"]["returned_minor"], "0");
        core::network::step(pool, &owner, payment, "capture", None, None)
            .await
            .unwrap();
        let operator = test_user(pool, "control_return_operator", &[24; 32])
            .await
            .user_id;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        core::control_finance::refund_in_tx(
            &mut tx,
            &operator,
            payment,
            100,
            Uuid::new_v4(),
            "Test partial return",
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let partial = detail(pool, "fast-pay", &payment.to_string())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(partial["record"]["returned_minor"], "100");
        assert_eq!(partial["record"]["status"], "captured");
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        core::control_finance::refund_in_tx(
            &mut tx,
            &operator,
            payment,
            137,
            Uuid::new_v4(),
            "Test exact remainder return",
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let refunded = list(pool, "fast-pay", "refunded", 1, "-returned_minor")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(refunded["total"], 1);
        assert_eq!(refunded["rows"][0]["returned_minor"], "237");
        assert_eq!(refunded["rows"][0]["status"], "refunded");
    }

    #[tokio::test]
    async fn charter_requires_independent_regulator_and_starts_at_zero() {
        let db = TestDb::new().await;
        let pool = &db.1;
        let a = crate::control_access::test_actor(
            test_user(pool, "charter_proposer", &[31; 32]).await.user_id,
        );
        let b = crate::control_access::test_actor(
            test_user(pool, "charter_reviewer", &[32; 32]).await.user_id,
        );
        sqlx::query("INSERT INTO regulator_members(user_id) VALUES(?),(?)")
            .bind(&a.user_id)
            .bind(&b.user_id)
            .execute(pool)
            .await
            .unwrap();
        let body = json!({"code":"zqa","name":"Регламент","bank_name":"ЦБ Регламента",
          "proposer":"charter_proposer","reviewer":"charter_reviewer",
          "daily_issue_cap_minor":"10000","reason":"Проверка новой валюты"});
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let result = mutate(&mut tx, &a, "currencies", "new", "request-charter", &body)
            .await
            .unwrap()
            .unwrap();
        let id = result.response["id"].as_str().unwrap();
        let reason = json!({"reason":"Проверка независимым регулятором"});
        assert!(mutate(
            &mut tx,
            &a,
            "currency-charter-requests",
            id,
            "approve",
            &reason
        )
        .await
        .is_err());
        assert!(
            mutate(&mut tx, &a, "currencies", "new", "request-charter", &body)
                .await
                .is_err()
        );
        let approved = mutate(
            &mut tx,
            &b,
            "currency-charter-requests",
            id,
            "approve",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(approved.response["currency"], "SIM:ZQA");
        assert!(mutate(
            &mut tx,
            &b,
            "currency-charter-requests",
            id,
            "approve",
            &reason
        )
        .await
        .is_err());
        tx.commit().await.unwrap();
        let created = detail(pool, "currencies", "SIM:ZQA")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(created["record"]["monetary_base_minor"], "0");
        assert_eq!(created["record"]["issuers"][0]["id"], "cb-zqa");
        let p = detail(pool, "currency-charter-requests", id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(p["record"]["status"], "approve");
    }

    #[tokio::test]
    async fn funded_bank_case_and_card_closure_reuse_canonical_state() {
        let db = TestDb::new().await;
        let pool = &db.1;
        sqlx::query("UPDATE settings SET value=100000000 WHERE key='starter_grant_minor'")
            .execute(pool)
            .await
            .unwrap();
        let founder = crate::control_access::test_actor(
            test_user(pool, "control_founder", &[41; 32]).await.user_id,
        );
        let regulator = crate::control_access::test_actor(
            test_user(pool, "control_regulator", &[42; 32])
                .await
                .user_id,
        );
        sqlx::query("INSERT INTO regulator_members(user_id) VALUES(?),(?)")
            .bind(&founder.user_id)
            .bind(&regulator.user_id)
            .execute(pool)
            .await
            .unwrap();
        let quote = core::institutions::bank_quote(pool, &[41; 32])
            .await
            .unwrap();
        let request = core::institutions::submit_bank(
            pool,
            &[41; 32],
            Uuid::new_v4(),
            "Registry Bank",
            quote["version"].as_i64().unwrap(),
        )
        .await
        .unwrap();
        let id = request["id"].as_str().unwrap();
        let app = detail(pool, "bank-applications", id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(app["record"]["status"], "under_review");
        let card = issue(pool, &[41; 32]).await;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let reason = json!({"reason":"Explicit test approval"});
        assert!(mutate(
            &mut tx,
            &founder,
            "bank-applications",
            id,
            "approve",
            &reason
        )
        .await
        .is_err());
        let approved = mutate(
            &mut tx,
            &regulator,
            "bank-applications",
            id,
            "approve",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        let bank = approved.response["institution_id"].as_str().unwrap();
        let susp = mutate(
            &mut tx,
            &regulator,
            "banks",
            bank,
            "suspend-license",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(susp.response["status"], "suspended");
        let resumed = mutate(
            &mut tx,
            &regulator,
            "banks",
            bank,
            "resume-license",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(resumed.response["status"], "active");
        assert!(mutate(
            &mut tx,
            &regulator,
            "cards",
            &card,
            "close",
            &json!({"version":"2","reason":"Test stale version"})
        )
        .await
        .is_err());
        let closed = mutate(
            &mut tx,
            &regulator,
            "cards",
            &card,
            "close",
            &json!({"version":"1","reason":"Test card closure"}),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(closed.response["version"], 2);
        tx.commit().await.unwrap();
        let record = detail(pool, "cards", &card).await.unwrap().unwrap();
        assert_eq!(record["record"]["status"], "closed");
        assert_eq!(record["record"]["events"][0]["type"], "closed");
        let actual: String =
            sqlx::query_scalar("SELECT actor FROM card_events WHERE card_id=? AND action='closed'")
                .bind(&card)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(actual, regulator.user_id);
        let reserves: i64 =
            sqlx::query_scalar("SELECT count(*) FROM bank_reserve_accounts WHERE bank_id=?")
                .bind(bank)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(reserves, 1);
    }

    #[tokio::test]
    async fn supervised_card_issue_and_reissue_preserve_owner_and_roll_back_old_card() {
        let db = TestDb::new().await;
        let pool = &db.1;
        let operator = crate::control_access::test_actor(
            test_user(pool, "control_issuer", &[51; 32]).await.user_id,
        );
        let owner = test_user(pool, "card_reissue_owner", &[52; 32]).await;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let body = json!({"deposit_id":owner.account_id,"design":"azure","multicurrency":"1","reason":"Supervised test issue"});
        let result = mutate(&mut tx, &operator, "cards", "new", "issue", &body)
            .await
            .unwrap()
            .unwrap()
            .response;
        let old = result["id"].as_str().unwrap();
        assert!(!result.to_string().contains("number"));
        assert!(!result.to_string().contains("cvv"));
        tx.commit().await.unwrap();

        for _ in 0..4 {
            issue(pool, &[52; 32]).await;
        }
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let stale = json!({"version":"2","reason":"Replacement request"});
        let replace = json!({"version":"1","reason":"Replacement request"});
        assert!(mutate(&mut tx, &operator, "cards", "new", "issue", &body)
            .await
            .is_err());
        assert!(mutate(&mut tx, &operator, "cards", old, "reissue", &stale)
            .await
            .is_err());
        sqlx::query("UPDATE institution_licenses SET status='suspended' WHERE institution_id='velora' AND kind='card_issuance'")
            .execute(&mut *tx).await.unwrap();
        assert!(
            mutate(&mut tx, &operator, "cards", old, "reissue", &replace)
                .await
                .is_err()
        );
        tx.commit().await.unwrap();
        let record = detail(pool, "cards", old).await.unwrap().unwrap();
        assert_eq!(record["record"]["owner_status"], "active");
        assert!(record["record"]["replacement_id"].is_null());

        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        sqlx::query("UPDATE institution_licenses SET status='active' WHERE institution_id='velora' AND kind='card_issuance'")
            .execute(&mut *tx).await.unwrap();
        let block = json!({"reason":"Testing blocked replacement"});
        mutate(&mut tx, &operator, "cards", old, "block", &block)
            .await
            .unwrap()
            .unwrap();
        assert!(
            mutate(&mut tx, &operator, "cards", old, "reissue", &replace)
                .await
                .is_err()
        );
        mutate(&mut tx, &operator, "cards", old, "unblock", &block)
            .await
            .unwrap()
            .unwrap();
        let replacement = mutate(&mut tx, &operator, "cards", old, "reissue", &replace)
            .await
            .unwrap()
            .unwrap()
            .response;
        let new_id = replacement["id"].as_str().unwrap();
        assert_ne!(new_id, old);
        assert!(mutate(&mut tx, &operator, "cards", old, "reissue", &stale)
            .await
            .is_err());
        tx.commit().await.unwrap();

        let active: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM virtual_cards WHERE owner_id=? AND status='active'",
        )
        .bind(&owner.user_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(active, 5);
        let row: (String, String, String, String, bool) = sqlx::query_as(
            "SELECT c.owner_id,c.account_id,e.actor,v.number,
             EXISTS(SELECT 1 FROM virtual_multicurrency_cards WHERE card_id=c.id)
             FROM virtual_cards c JOIN card_events e ON e.card_id=c.id AND e.action='issued'
             JOIN virtual_card_numbers v ON v.card_id=c.id WHERE c.id=?",
        )
        .bind(new_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row.0, owner.user_id);
        assert_eq!(row.1, owner.account_id);
        assert_eq!(row.2, operator.user_id);
        assert!(row.4);
        let old_number: String =
            sqlx::query_scalar("SELECT number FROM virtual_card_numbers WHERE card_id=?")
                .bind(old)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_ne!(old_number, row.3);
        assert!(!replacement.to_string().contains(&row.3));
        let old_record = detail(pool, "cards", old).await.unwrap().unwrap();
        assert_eq!(old_record["record"]["owner_status"], "closed");
        assert_eq!(old_record["record"]["replacement_id"], new_id);
    }

    #[tokio::test]
    async fn liquidation_requires_two_regulators_and_closes_the_real_onboarding_rail() {
        let db = TestDb::new().await;
        let pool = &db.1;
        sqlx::query("UPDATE settings SET value=100000000 WHERE key='starter_grant_minor'")
            .execute(pool)
            .await
            .unwrap();
        let founder = test_user(pool, "wind_down_founder", &[61; 32]).await;
        let proposer = crate::control_access::test_actor(
            test_user(pool, "wind_down_proposer", &[62; 32])
                .await
                .user_id,
        );
        let reviewer = crate::control_access::test_actor(
            test_user(pool, "wind_down_reviewer", &[63; 32])
                .await
                .user_id,
        );
        sqlx::query("INSERT INTO regulator_members(user_id) VALUES(?),(?)")
            .bind(&proposer.user_id)
            .bind(&reviewer.user_id)
            .execute(pool)
            .await
            .unwrap();
        let quote = core::institutions::bank_quote(pool, &[61; 32])
            .await
            .unwrap();
        let proposal = core::institutions::submit_bank(
            pool,
            &[61; 32],
            Uuid::new_v4(),
            "Wind-down control fixture",
            quote["version"].as_i64().unwrap(),
        )
        .await
        .unwrap();
        let app = Uuid::parse_str(proposal["id"].as_str().unwrap()).unwrap();
        let approved = core::institutions::bank_decide(
            pool,
            &[62; 32],
            app,
            "approve",
            "Approved fixture funding",
        )
        .await
        .unwrap();
        let bank = approved["institution_id"].as_str().unwrap();
        let old_account = core::settlement::open_account(pool, &[61; 32], bank)
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let check = detail(pool, "banks", bank).await.unwrap().unwrap();
        assert_eq!(check["record"]["liquidation_available"], 1);
        assert!(check["actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == "request-liquidation"));
        let start: i64 = sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?")
            .bind(&founder.account_id)
            .fetch_one(pool)
            .await
            .unwrap();
        let reason = json!({"reason":"Confirmed bank wind-down"});
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        assert!(mutate(
            &mut tx,
            &proposer,
            "banks",
            "velora",
            "request-liquidation",
            &reason
        )
        .await
        .is_err());
        let r = mutate(
            &mut tx,
            &proposer,
            "banks",
            bank,
            "request-liquidation",
            &reason,
        )
        .await
        .unwrap()
        .unwrap()
        .response;
        let id = r["id"].as_str().unwrap();
        assert!(mutate(
            &mut tx,
            &proposer,
            "bank-liquidations",
            id,
            "approve",
            &reason
        )
        .await
        .is_err());
        mutate(
            &mut tx,
            &reviewer,
            "bank-liquidations",
            id,
            "approve",
            &reason,
        )
        .await
        .unwrap()
        .unwrap();
        tx.commit().await.unwrap();

        assert!(core::settlement::open_account(pool, &[61; 32], bank)
            .await
            .is_err());
        let original: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?)")
            .bind(&old_account)
            .fetch_one(pool)
            .await
            .unwrap();
        assert!(original);
        let after: i64 = sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?")
            .bind(&founder.account_id)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(after - start, 11_000_000);
        let bank_detail = detail(pool, "banks", bank).await.unwrap().unwrap();
        assert_eq!(bank_detail["record"]["status"], "liquidated");
        assert_eq!(bank_detail["actions"], json!([]));
        let decision = detail(pool, "bank-liquidations", id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(decision["record"]["settlement_id"], id);
        assert_eq!(decision["record"]["status"], "liquidated");
    }
}
