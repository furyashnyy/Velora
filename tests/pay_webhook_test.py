"""Offline SQLite and SDK regressions for the webhook migration."""
import hashlib
import hmac
import json
import sqlite3
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/pay-python"))
from velora_pay import verify_webhook

class WebhookTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.db.execute("PRAGMA foreign_keys=ON")
        self.db.executescript("""
        CREATE TABLE payment_intents(id TEXT PRIMARY KEY, terminal_id TEXT, amount INTEGER);
        CREATE TABLE payment_actions(id TEXT PRIMARY KEY, payment_id TEXT, action TEXT, created_at INTEGER);
        """)
        self.db.executescript((ROOT / "experiments/sqlite-core/migrations/0027_pay_webhooks.sql").read_text())
        self.db.execute("INSERT INTO pay_webhook_targets VALUES('terminal-a','v1','https://merchant.example/result')")
        self.db.commit()

    def tearDown(self):
        self.db.close()

    def payment(self, payment_id, terminal):
        self.db.execute("INSERT INTO payment_intents VALUES(?,?,2500)", (payment_id, terminal))

    def event(self, event_id, payment_id, action):
        self.db.execute("INSERT INTO payment_actions VALUES(?,?,?,123)", (event_id, payment_id, action))

    def test_scope_and_snapshot(self):
        self.payment("pay-a", "terminal-a")
        self.payment("pay-b", "terminal-b")
        self.event("event-a", "pay-a", "created")
        self.event("event-b", "pay-b", "created")
        self.db.execute("UPDATE pay_webhook_targets SET version='v2',return_url='https://merchant.example/new'")
        self.event("event-c", "pay-a", "authorized")
        rows=self.db.execute("SELECT id,version,payload FROM pay_webhook_events ORDER BY id").fetchall()
        self.assertEqual([(r[0],r[1]) for r in rows], [("event-a","v1"),("event-c","v2")])
        self.assertEqual(json.loads(rows[0][2])["data"], {"id":"pay-a","terminal_id":"terminal-a","amount_minor":"2500","currency":"SIM:VLR","status":"pending"})
        self.assertEqual(json.loads(rows[1][2])["type"], "payment.authorized")
        self.assertEqual(self.db.execute("SELECT return_url FROM pay_checkout_returns WHERE payment_id='pay-a'").fetchone()[0], "https://merchant.example/result")

    def test_rollback(self):
        self.payment("p", "terminal-a")
        self.event("e", "p", "created")
        self.db.rollback()
        self.assertEqual(self.db.execute("SELECT count(*) FROM pay_webhook_events").fetchone()[0], 0)
        self.assertEqual(self.db.execute("SELECT count(*) FROM pay_checkout_returns").fetchone()[0], 0)

    def test_signature(self):
        secret="a"*64
        stamp="1234567890"
        body=b'{"id":"event-a","type":"payment.captured"}'
        signature="v1="+hmac.new(secret.encode(),stamp.encode()+b"."+body,hashlib.sha256).hexdigest()
        self.assertTrue(verify_webhook(body,timestamp=stamp,signature=signature,secret=secret,now=int(stamp)))
        self.assertFalse(verify_webhook(body+b" ",timestamp=stamp,signature=signature,secret=secret,now=int(stamp)))
        self.assertFalse(verify_webhook(body,timestamp=stamp,signature=signature,secret=secret,now=int(stamp)+301))
        source="""
import {verifyWebhook} from './sdk/pay-js/index.mjs';
const [body,timestamp,signature,secret]=process.argv.slice(1);
const opts={timestamp,signature,secret,now:Number(timestamp)};
if(!verifyWebhook(Buffer.from(body),opts)||verifyWebhook(body+' ',opts)||verifyWebhook(body,{...opts,now:opts.now+301}))process.exit(1);
"""
        subprocess.run(["node","--input-type=module","-e",source,body.decode(),stamp,signature,secret],cwd=ROOT,check=True)
