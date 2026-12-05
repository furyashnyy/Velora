//! Recognized platform activity, not full P&L. Source: immutable settlement batches.
use super::*;
use std::collections::BTreeMap;

const CHUNK: i64 = 512;
pub(super) const COVERAGE: &str = "Результат по учтённым операциям в каждой валюте: комиссии за вычетом возвратов и защищённых долей, плюс взносы за подписки за вычетом их возвратов и защищённой операционной доли, минус проведённые операционные расходы. Взносы в бюджет, холды и выплаты мерчантам не являются доходами или расходами. Это не полная прибыль бизнеса.";
// One row per settlement event per currency. Gross returns are actual credits
// to the payer deposit, not the intermediary reserve/clearing legs. Credits
// may be split (rolling reserve + merchant), so sum only the payer's final type.
// Fees count only actual movement into/out of the fixed Velora fee treasury.
const EVENTS: &str = r#"
WITH page AS MATERIALIZED(
    SELECT id,event_type,created_at,pairs FROM settlement_batches
    WHERE event_type IN ('payment_capture','payment_refund','payment_partial_return','payment_chargeback',
                         'merchant_fee','terminal_fee','tariff_subscription_charge','company_formation',
                         'bank_application_fee','share_listing_fee','acquiring_fee_allocation','acquiring_fee_recoup','operating_expense_paid','tariff_subscription_allocation','tariff_subscription_refund')
      AND created_at>=?1 AND created_at<?2 AND (created_at,id)>(?3,?4)
    ORDER BY created_at,id LIMIT ?5
), legs AS MATERIALIZED(
    SELECT b.id,b.event_type,b.created_at,CAST(json_extract(j.value,'$.currency') AS TEXT) AS currency,
           CAST(json_extract(j.value,'$.debit') AS TEXT) AS debit,
           CAST(json_extract(j.value,'$.credit') AS TEXT) AS credit,
           CAST(json_extract(j.value,'$.amount') AS INTEGER) AS amount,
           CAST(json_extract(j.value,'$.book') AS TEXT) AS book
    FROM page b,json_each(b.pairs) j
), parts AS (
    SELECT l.id,l.event_type,l.created_at,l.currency,
           SUM(CASE WHEN l.event_type IN ('payment_refund','payment_partial_return','payment_chargeback')
                    AND a.kind='deposit' THEN l.amount ELSE 0 END) AS refund_cash,
           SUM(CASE WHEN l.book='velora' AND l.credit='00000000-0000-4000-8000-000000000005'
                    THEN l.amount ELSE 0 END) AS fee_credited,
           SUM(CASE WHEN l.book='velora' AND l.debit='00000000-0000-4000-8000-000000000005'
                    THEN l.amount ELSE 0 END) AS fee_debited,
           SUM(CASE WHEN l.event_type='tariff_subscription_charge' AND l.credit='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4' THEN l.amount ELSE 0 END) AS subscriptions,
           SUM(CASE WHEN l.event_type='tariff_subscription_refund' THEN l.amount ELSE 0 END) AS subscription_refunds,
           SUM(CASE WHEN l.event_type='tariff_subscription_allocation' AND l.credit GLOB 'subscription-operations:*' THEN l.amount ELSE 0 END) AS subscription_allocations,
           SUM(CASE WHEN l.event_type='tariff_subscription_refund' AND l.debit GLOB 'subscription-operations:*' THEN l.amount ELSE 0 END) AS subscription_recouped,
           SUM(CASE WHEN l.event_type='operating_expense_paid' THEN l.amount ELSE 0 END) AS expenses
    FROM legs l LEFT JOIN accounts a ON a.id=l.credit
    GROUP BY l.id,l.event_type,l.created_at,l.currency
)
SELECT l.id,l.event_type,l.created_at,date(l.created_at,'unixepoch') AS day,l.currency,
       CASE WHEN l.event_type='payment_capture' AND l.currency=buyer.currency THEN v.captured_amount ELSE NULL END capture_cash,
       l.refund_cash,l.fee_credited,l.fee_debited,l.expenses,l.subscriptions,l.subscription_refunds,l.subscription_allocations,l.subscription_recouped
FROM parts l
LEFT JOIN payment_actions act ON l.event_type='payment_capture' AND act.id=l.id AND act.action='captured'
LEFT JOIN payment_actuals v ON v.id=act.payment_id
LEFT JOIN payment_context p ON p.id=act.payment_id
LEFT JOIN accounts buyer ON buyer.id=p.buyer_account
ORDER BY l.created_at,l.id,l.currency
"#;
#[derive(sqlx::FromRow)]
struct Event {
    id: String,
    event_type: String,
    created_at: i64,
    day: String,
    currency: String,
    capture_cash: Option<i64>,
    refund_cash: i64,
    fee_credited: i64,
    fee_debited: i64,
    subscriptions: i64,
    subscription_refunds: i64,
    subscription_allocations: i64,
    subscription_recouped: i64,
    expenses: i64,
}
#[derive(Default)]
struct Activity {
    captures: u64,
    refunds: u64,
    chargebacks: u64,
    gross: i128,
    refund_cash: i128,
    chargeback_cash: i128,
    pay_fee: i128,
    other_fee: i128,
    fee_loss: i128,
    restricted_net: i128,
    expenses: i128,
    subscriptions: i128,
    subscription_refunds: i128,
    subscription_allocations: i128,
    subscription_recouped: i128,
}
impl Activity {
    fn accrue(&mut self, ev: &Event) {
        match ev.event_type.as_str() {
            "payment_capture" => {
                if let Some(amount) = ev.capture_cash {
                    self.captures += 1;
                    self.gross += i128::from(amount);
                }
                self.pay_fee += i128::from(ev.fee_credited);
            }
            "payment_refund" | "payment_partial_return" => {
                if ev.refund_cash > 0 {
                    self.refunds += 1;
                    self.refund_cash += i128::from(ev.refund_cash);
                }
                self.fee_loss += i128::from(ev.fee_debited);
            }
            "payment_chargeback" => {
                if ev.refund_cash > 0 {
                    self.chargebacks += 1;
                    self.chargeback_cash += i128::from(ev.refund_cash);
                }
                self.fee_loss += i128::from(ev.fee_debited);
            }
            "operating_expense_paid" => self.expenses += i128::from(ev.expenses),
            "tariff_subscription_charge" => self.subscriptions += i128::from(ev.subscriptions),
            "tariff_subscription_allocation" => self.subscription_allocations += i128::from(ev.subscription_allocations),
            "tariff_subscription_refund" => {
                self.subscription_refunds += i128::from(ev.subscription_refunds);
                self.subscription_recouped += i128::from(ev.subscription_recouped);
            }
            "acquiring_fee_allocation" => self.restricted_net += i128::from(ev.fee_debited),
            "acquiring_fee_recoup" => self.restricted_net -= i128::from(ev.fee_credited),
            _ => self.other_fee += i128::from(ev.fee_credited),
        }
    }
    fn has_activity(&self) -> bool {
        self.captures > 0
            || self.refunds > 0
            || self.chargebacks > 0
            || self.pay_fee != 0
            || self.other_fee != 0
            || self.fee_loss != 0
            || self.restricted_net != 0
            || self.expenses != 0
            || self.subscriptions != 0
            || self.subscription_refunds != 0
            || self.subscription_allocations != 0
            || self.subscription_recouped != 0
    }
    fn row(self, day: String, currency: String) -> Value {
        let all = self.pay_fee + self.other_fee;
        let net_subscriptions = self.subscriptions-self.subscription_refunds-self.subscription_allocations+self.subscription_recouped;
        json!({"id":format!("{day}:{currency}"),"day":day,"currency":currency,
            "captures":self.captures,"refunds":self.refunds,"chargebacks":self.chargebacks,
            "gross_minor":self.gross.to_string(),"refunds_minor":self.refund_cash.to_string(),
            "chargebacks_minor":self.chargeback_cash.to_string(),"fees_minor":self.pay_fee.to_string(),
            "service_fees_minor":self.other_fee.to_string(),"fees_returned_minor":self.fee_loss.to_string(),
            "net_recognized_minor":(all-self.fee_loss).to_string(),
            "restricted_fee_change_minor":self.restricted_net.to_string(),
            "subscription_gross_minor":self.subscriptions.to_string(),
            "subscription_refunds_minor":self.subscription_refunds.to_string(),
            "subscription_allocated_minor":self.subscription_allocations.to_string(),
            "subscription_allocations_recouped_minor":self.subscription_recouped.to_string(),
            "subscription_income_minor":net_subscriptions.to_string(),"operating_expense_minor":self.expenses.to_string(),
            "tracked_result_minor":(all-self.fee_loss-self.restricted_net+net_subscriptions-self.expenses).to_string()})
    }
}
struct Snapshot {
    rows: Vec<Value>,
    window_start: String,
    window_end: String,
}
async fn load(db: &SqlitePool) -> Result<Snapshot, sqlx::Error> {
    let mut tx = db.begin().await?;
    let (begin,end,window_start,window_end):(i64,i64,String,String)=sqlx::query_as(
        "SELECT unixepoch('now','start of day','-365 days'),unixepoch()+1,strftime('%Y-%m-%dT%H:%M:%SZ','now','start of day','-365 days'),strftime('%Y-%m-%dT%H:%M:%SZ','now','+1 second')")
        .fetch_one(&mut *tx).await?;
    let (mut last_time, mut last_id) = (begin - 1, String::new());
    let mut grouped: BTreeMap<(String, String), Activity> = BTreeMap::new();
    loop {
        let rows: Vec<Event> = sqlx::query_as(EVENTS)
            .bind(begin)
            .bind(end)
            .bind(last_time)
            .bind(&last_id)
            .bind(CHUNK)
            .fetch_all(&mut *tx)
            .await?;
        let Some(last) = rows.last() else {
            break;
        };
        let chunk_full = rows.len() >= CHUNK as usize;
        last_time = last.created_at;
        last_id.clone_from(&last.id);
        for ev in rows {
            grouped
                .entry((ev.day.clone(), ev.currency.clone()))
                .or_default()
                .accrue(&ev);
        }
        if !chunk_full {
            break;
        }
    }
    tx.commit().await?;
    Ok(Snapshot {
        rows: grouped
            .into_iter()
            .rev()
            .filter(|(_, r)| r.has_activity())
            .map(|((day, currency), r)| r.row(day, currency))
            .collect(),
        window_start,
        window_end,
    })
}
const KEYS: &[&str] = &[
    "day",
    "currency",
    "captures",
    "refunds",
    "chargebacks",
    "gross_minor",
    "refunds_minor",
    "chargebacks_minor",
    "fees_minor",
    "service_fees_minor",
    "fees_returned_minor",
    "net_recognized_minor",
    "restricted_fee_change_minor",
    "subscription_gross_minor",
    "subscription_refunds_minor",
    "subscription_allocated_minor",
    "subscription_allocations_recouped_minor",
    "subscription_income_minor",
    "operating_expense_minor",
    "tracked_result_minor",
];
fn with_order(rows: &mut [Value], sort: &str) {
    let (first, asc) = if let Some(key) = sort.strip_prefix('-') {
        (key, false)
    } else if let Some((key, dir)) = sort.split_once(':') {
        (key, dir == "asc")
    } else {
        (sort, true)
    };
    if !KEYS.contains(&first) {
        return;
    }
    rows.sort_by(|a, b| {
        let cmp = if first.ends_with("_minor") {
            let parse = |r: &Value| {
                r[first]
                    .as_str()
                    .and_then(|v| v.parse::<i128>().ok())
                    .unwrap_or_default()
            };
            parse(a).cmp(&parse(b))
        } else if matches!(first, "captures" | "refunds" | "chargebacks") {
            a[first].as_u64().cmp(&b[first].as_u64())
        } else {
            a[first].as_str().cmp(&b[first].as_str())
        };
        (if asc { cmp } else { cmp.reverse() })
            .then_with(|| b["id"].as_str().cmp(&a["id"].as_str()))
    });
}
pub(super) async fn list(
    db: &SqlitePool,
    q: &str,
    page: u32,
    sort: &str,
) -> Result<Value, sqlx::Error> {
    let mut snapshot = load(db).await?;
    let q = q
        .trim()
        .chars()
        .take(100)
        .collect::<String>()
        .to_lowercase();
    snapshot.rows.retain(|row| {
        q.is_empty()
            || KEYS.iter().any(|key| {
                row[*key]
                    .as_str()
                    .map(str::to_lowercase)
                    .unwrap_or_else(|| row[*key].to_string())
                    .contains(&q)
            })
    });
    with_order(&mut snapshot.rows, sort);
    let total = snapshot.rows.len();
    let page = page.max(1);
    let offset = (u64::from(page) - 1) * u64::from(PAGE);
    let rows = snapshot
        .rows
        .into_iter()
        .skip(usize::try_from(offset).unwrap_or(usize::MAX))
        .take(PAGE as usize)
        .collect::<Vec<_>>();
    Ok(
        json!({"rows":rows,"total":total,"page":page,"page_size":PAGE,"period_start_utc":snapshot.window_start,
        "period_end_utc_exclusive":snapshot.window_end,"unit":"minor_currency_unit","coverage":COVERAGE}),
    )
}
pub(super) async fn detail(db: &SqlitePool, id: &str) -> Result<Option<Value>, sqlx::Error> {
    let snapshot = load(db).await?;
    Ok(snapshot
        .rows
        .into_iter()
        .find(|row| row["id"] == id || (row["day"] == id && row["currency"] == "SIM:VLR"))
        .map(|mut record| {
            record["coverage"] = json!(COVERAGE);
            json!({"record":record,"actions":[]})
        }))
}
pub(super) async fn export(db: &SqlitePool) -> Api<Response> {
    let snapshot = load(db).await?;
    let mut csv = String::from(
        "day_utc,currency,captures,refunds,chargebacks,gross_minor,refunds_minor,chargebacks_minor,fees_minor,service_fees_minor,fees_returned_minor,net_recognized_minor,restricted_fee_change_minor,subscription_gross_minor,subscription_refunds_minor,subscription_allocated_minor,subscription_allocations_recouped_minor,subscription_income_minor,operating_expense_minor,tracked_result_minor,period_start_utc,period_end_utc_exclusive\r\n",
    );
    for row in snapshot.rows {
        for (i, key) in KEYS.iter().enumerate() {
            if i > 0 {
                csv.push(',');
            }
            if let Some(v) = row[*key].as_str() {
                csv.push_str(v);
            } else {
                csv.push_str(&row[*key].to_string());
            }
        }
        csv.push_str(&format!(
            ",{},{}\r\n",
            snapshot.window_start, snapshot.window_end
        ));
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=velora-recognized-fees.csv",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        csv,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_arithmetic_and_currency_order_omit_fake_profit() {
        let mut a = Activity::default();
        for _ in 0..5 {
            a.accrue(&Event {
                id: String::new(),
                event_type: "payment_capture".into(),
                created_at: 0,
                day: String::new(),
                currency: "SIM:VLR".into(),
                capture_cash: Some(i64::MAX),
                fee_credited: i64::MAX,
                refund_cash: 0,
                fee_debited: 0,
                subscriptions: 0,
                subscription_refunds: 0,
                subscription_allocations: 0,
                subscription_recouped: 0,
                expenses: 0,
            });
        }
        let row = a.row("2026-01-01".into(), "SIM:VLR".into());
        assert_eq!(row["gross_minor"], "46116860184273879035");
        assert_eq!(row["net_recognized_minor"], "46116860184273879035");
        assert!(row.get("profit_minor").is_none());
        let mut rows = vec![
            row,
            json!({"id":"2026-01-01:SIM:ELN","currency":"SIM:ELN","net_recognized_minor":"-10"}),
            json!({"id":"2026-01-01:SIM:NVA","currency":"SIM:NVA","net_recognized_minor":"91"}),
        ];
        with_order(&mut rows, "net_recognized_minor:asc");
        assert_eq!(
            rows.iter()
                .map(|r| r["currency"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["SIM:ELN", "SIM:NVA", "SIM:VLR"]
        );
    }

    #[tokio::test]
    async fn paid_operating_costs_only_are_reported_in_their_actual_currency() {
        let path = std::env::temp_dir().join(format!(
            "velora-operating-report-{}.sqlite3",
            Uuid::new_v4()
        ));
        let db = core::open(&path).await.unwrap();
        let maker = core::register(&db, "expense_maker", "$argon2id$fixture", &[81; 32])
            .await
            .unwrap();
        let reviewer = core::register(&db, "expense_checker", "$argon2id$fixture", &[82; 32])
            .await
            .unwrap();
        let payee = core::register(&db, "expense_supplier", "$argon2id$fixture", &[83; 32])
            .await
            .unwrap();
        let maker_nva = core::fx::open_wallet(&db, &[81; 32], "SIM:NVA")
            .await
            .unwrap();
        let payee_nva = core::fx::open_wallet(&db, &[83; 32], "SIM:NVA")
            .await
            .unwrap();
        core::fx::place(
            &db,
            &[81; 32],
            Uuid::new_v4(),
            "NVA-VLR",
            "buy",
            "IOC",
            220,
            10,
        )
        .await
        .unwrap();
        let submit = |kind: &str, account: &str, amount: i64| {
            let (kind, acct, actor, db) = (
                kind.to_owned(),
                account.to_owned(),
                maker.user_id.clone(),
                db.clone(),
            );
            async move {
                let id = Uuid::new_v4().to_string();
                sqlx::query("INSERT INTO operating_requests(id,kind,account_id,proposer,amount_minor,reference,category,reason) VALUES(?,?,?,?,?,?,?, 'Test document')")
                    .bind(&id).bind(&kind).bind(acct).bind(actor).bind(amount).bind(id.to_ascii_uppercase())
                    .bind(if kind=="fund"{"funding"}else{"services"}).execute(&db).await.unwrap();
                id
            }
        };
        let decide = |id: String, decision: &str| {
            let (db, actor, d) = (db.clone(), reviewer.user_id.clone(), decision.to_owned());
            async move {
                sqlx::query("INSERT INTO operating_decisions(id,request_id,reviewer,decision,reason) VALUES(?,?,?,?, 'Reviewed invoice')")
                .bind(Uuid::new_v4().to_string()).bind(id).bind(actor).bind(d).execute(&db).await
            }
        };
        for (src, dst, currency, funding, paid) in [
            (
                maker.account_id.as_str(),
                payee.account_id.as_str(),
                "SIM:VLR",
                300,
                127,
            ),
            (
                maker_nva["id"].as_str().unwrap(),
                payee_nva["id"].as_str().unwrap(),
                "SIM:NVA",
                200,
                13,
            ),
        ] {
            let tx = submit("fund", src, funding).await;
            decide(tx, "approve").await.unwrap();
            let expense = submit("expense", dst, paid).await;
            let void = submit("expense", dst, 19).await;
            decide(void, "reject").await.unwrap();
            let over = submit("expense", dst, funding + 1).await;
            assert!(decide(over, "approve").await.is_err());
            assert!(
                list(&db, currency, 1, "").await.unwrap()["rows"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            decide(expense, "approve").await.unwrap();
        }
        let r = list(&db, "", 1, "tracked_result_minor:asc").await.unwrap();
        let rows = r["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for (r, code, paid, net) in [
            (&rows[0], "SIM:VLR", "127", "-127"),
            (&rows[1], "SIM:NVA", "13", "-13"),
        ] {
            assert_eq!(r["currency"], code);
            assert_eq!(r["operating_expense_minor"], paid);
            assert_eq!(r["tracked_result_minor"], net);
            assert_eq!(r["net_recognized_minor"], "0");
            assert_eq!(r["restricted_fee_change_minor"], "0");
            assert!(r.get("profit_minor").is_none());
        }
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
    #[tokio::test]
    async fn actual_full_and_partial_returns_reconcile_on_their_own_settlement_days() {
        let path = std::env::temp_dir().join(format!("velora-report-{}.sqlite3", Uuid::new_v4()));
        let db = core::open(&path).await.unwrap();
        let seller = core::register(&db, "merchant_fixture", "$argon2id$fixture", &[51; 32])
            .await
            .unwrap();
        let buyer = core::register(&db, "buyer_fixture", "$argon2id$fixture", &[52; 32])
            .await
            .unwrap();
        let third = core::register(&db, "third_fixture", "$argon2id$fixture", &[53; 32])
            .await
            .unwrap();
        let sid = Uuid::parse_str(&seller.account_id).unwrap();
        core::transfer(
            &db,
            &[52; 32],
            Uuid::new_v4(),
            Uuid::parse_str(&buyer.account_id).unwrap(),
            sid,
            50_000,
        )
        .await
        .unwrap();
        core::transfer(
            &db,
            &[53; 32],
            Uuid::new_v4(),
            Uuid::parse_str(&third.account_id).unwrap(),
            sid,
            100_000,
        )
        .await
        .unwrap();
        fn id(v: &Value) -> Uuid {
            Uuid::parse_str(v["id"].as_str().unwrap()).unwrap()
        }
        let co =
            id(
                &core::business::establish(&db, &[51; 32], Uuid::new_v4(), "Fixture Company", 1)
                    .await
                    .unwrap(),
            );
        let mid = id(
            &core::network::register_merchant(&db, &[51; 32], Uuid::new_v4(), co, 1)
                .await
                .unwrap(),
        );
        sqlx::query("INSERT INTO control_commission_policy_versions(merchant_id,version,issuer_bps,operations_bps,actor,reason) VALUES(?,1,2500,2500,?,'Test allocation')")
            .bind(mid.to_string()).bind(&seller.user_id).execute(&db).await.unwrap();
        let pos = id(&core::network::register_terminal(
            &db,
            &[51; 32],
            Uuid::new_v4(),
            mid,
            1,
            "Fixture POS",
        )
        .await
        .unwrap());
        let card = id(&core::business::issue_card(
            &db,
            &[52; 32],
            Uuid::new_v4(),
            "azure",
            "velora",
            "SIM:VLR",
        )
        .await
        .unwrap());
        let create = || {
            core::network::create(
                &db,
                &[51; 32],
                Uuid::new_v4(),
                pos,
                10_000,
                "Fixture intent",
                Default::default(),
            )
        };
        let paid = id(&create().await.unwrap());
        core::network::step(&db, &[52; 32], paid, "authorize", Some(card), Some(10_000))
            .await
            .unwrap();
        core::network::step(&db, &[51; 32], paid, "capture", None, None)
            .await
            .unwrap();
        core::network::step(&db, &[51; 32], paid, "refund", None, None)
            .await
            .unwrap();
        // These schema objects only exist after the acquiring PR has been applied.
        // On integration runs the requirement guard prevents silently skipping it.
        let has_partial: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='control_payment_returns')",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        if std::env::var("VELORA_REPORT_REQUIRE_PARTIAL_FIXTURE")
            .ok()
            .as_deref()
            == Some("1")
        {
            assert!(has_partial);
        }
        if has_partial {
            let later = id(&create().await.unwrap());
            core::network::step(&db, &[52; 32], later, "authorize", Some(card), Some(10_000))
                .await
                .unwrap();
            core::network::step(&db, &[51; 32], later, "capture", None, None)
                .await
                .unwrap();
            sqlx::query("INSERT INTO control_payment_returns(id,payment_id,kind,source,actor,idempotency_key,amount,fee,reserve_draw,reason) VALUES(?,?,'refund','control',?,?,2000,40,0,'Fixture partial refund')")
                .bind(Uuid::new_v4().to_string()).bind(later.to_string()).bind(&seller.user_id).bind(Uuid::new_v4().to_string())
                .execute(&db).await.unwrap();
            let dispute = Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO control_disputes(id,payment_id,opened_by,reason,amount) VALUES(?,?,?,'Fixture dispute',3000)")
                .bind(&dispute).bind(later.to_string()).bind(&seller.user_id).execute(&db).await.unwrap();
            sqlx::query("INSERT INTO control_dispute_decisions(dispute_id,id,actor,outcome,reason) VALUES(?,?,?,'upheld','Fixture resolution')")
                .bind(dispute).bind(Uuid::new_v4().to_string()).bind(&third.user_id).execute(&db).await.unwrap();
        }
        // Keep generated payment/settlement cash legs real. Move only fixture
        // timestamps to the previous day, without waiting 24 hours or changing
        // the system clock. This connection owns a throwaway SQLite database.
        let mut tx = db.begin().await.unwrap();
        sqlx::query("DROP TRIGGER settlement_no_update")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("UPDATE settlement_batches SET created_at=unixepoch('now','start of day','-1 day','+1 hour') WHERE event_type NOT IN ('payment_refund','payment_partial_return','payment_chargeback','acquiring_fee_recoup')")
            .execute(&mut *tx).await.unwrap();
        sqlx::query("CREATE TRIGGER settlement_no_update BEFORE UPDATE ON settlement_batches BEGIN SELECT RAISE(ABORT,'immutable settlement'); END")
            .execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        let report = list(&db, "", 1, "day:desc").await.unwrap();
        let rows = report["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let (today, yesterday) = (&rows[0], &rows[1]);
        assert_eq!(
            yesterday["gross_minor"],
            if has_partial { "20000" } else { "10000" }
        );
        assert_eq!(
            yesterday["fees_minor"],
            if has_partial { "400" } else { "200" }
        );
        assert_eq!(yesterday["service_fees_minor"], "65000");
        assert_eq!(today["gross_minor"], "0");
        assert_eq!(
            today["refunds_minor"],
            if has_partial { "12000" } else { "10000" }
        );
        assert_eq!(
            today["chargebacks_minor"],
            if has_partial { "3000" } else { "0" }
        );
        assert_eq!(
            today["net_recognized_minor"],
            if has_partial { "-300" } else { "-200" }
        );
        assert_eq!(
            yesterday["restricted_fee_change_minor"],
            if has_partial { "200" } else { "100" }
        );
        assert_eq!(
            yesterday["tracked_result_minor"],
            if has_partial { "65200" } else { "65100" }
        );
        assert_eq!(
            today["restricted_fee_change_minor"],
            if has_partial { "-150" } else { "-100" }
        );
        assert_eq!(
            today["tracked_result_minor"],
            if has_partial { "-150" } else { "-100" }
        );
        assert_eq!(today["refunds"], if has_partial { 2 } else { 1 });
        assert_eq!(today["chargebacks"], if has_partial { 1 } else { 0 });
        assert!(today.get("profit_minor").is_none());
        let csv = export(&db).await.unwrap();
        assert_eq!(csv.headers()[header::CACHE_CONTROL], "no-store");
        let text = axum::body::to_bytes(csv.into_body(), 65536).await.unwrap();
        assert!(
            std::str::from_utf8(&text)
                .unwrap()
                .contains(if has_partial {
                    ",SIM:VLR,0,2,1,0,12000,3000,0,0,300,-300,"
                } else {
                    ",SIM:VLR,0,1,0,0,10000,0,0,0,200,-200,"
                })
        );
        db.close().await;
        std::fs::remove_file(path).unwrap();
    }
}
