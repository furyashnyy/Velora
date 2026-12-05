"""An existing paid subscription or linked mailbox is not consent to new automation."""
import unittest
import sqlite_network_test as network
from sqlite_core_test import uid


class ControlOptInUpgrade(unittest.TestCase):
    def test_existing_money_contacts_and_internal_campaigns_keep_their_semantics(self):
        # Populate the exact historical schema *before* applying the new SQL.
        fixture = network.Network()
        fixture.schema_through = 87
        fixture.setUp()
        self.addCleanup(fixture.tearDown)
        db = fixture.db
        db.execute("UPDATE users SET email='test@example.invalid',email_verified=1 WHERE id=?", (fixture.u,))
        db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,123456)', (fixture.u,))
        template, campaign, plan, subscription = (uid() for _ in range(4))
        db.execute('INSERT INTO control_notice_templates(id,title,body,updated_by) VALUES(?,?,?,?)',
                   (template,'Старая рассылка','Только внутри банка',fixture.w))
        db.execute('''INSERT INTO control_notice_campaigns
          (id,template_id,template_version,title,body,requested_by,expected_count)
          VALUES(?,?,1,'Старая рассылка','Только внутри банка',?,1)''', (campaign,template,fixture.w))
        db.execute('INSERT INTO control_notice_campaign_recipients(campaign_id,recipient,login_preview,ordinal) VALUES(?,?,?,1)',
                   (campaign,fixture.u,'alice'))
        db.execute('''INSERT INTO tariff_subscription_plans(id,family,version,title,amount_minor,period_days,card_bps,actor_id)
                      VALUES(?,'legacy',1,'Ранее принятый план',123,7,200,?)''', (plan,fixture.w))
        db.execute('INSERT INTO tariff_subscriptions(id,merchant_id,plan_id,offered_by) VALUES(?,?,?,?)',
                   (subscription,fixture.m,plan,fixture.w))
        db.execute('''INSERT INTO tariff_subscription_decisions(id,subscription_id,actor_id,idempotency_key,operation,plan_version,confirmed)
                      VALUES(?,?,?,?,'accept',1,1)''', (uid(),subscription,fixture.u,uid()))
        db.execute('''INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
                       SELECT ?,id,?,?,due_at,123,unixepoch(),unixepoch()+7*86400,'Оплачено вручную' FROM tariff_subscriptions WHERE id=?''',
                   (uid(),fixture.w,uid(),subscription))
        transfer = fixture.intent(2500)
        fixture.authorize(transfer,2500)
        fixture.act(transfer,'captured',fixture.u)
        def snapshot():
            return [db.execute(q).fetchall() for q in (
                'SELECT id,balance FROM account_balances ORDER BY id',
                'SELECT id,event_type,pairs FROM settlement_batches ORDER BY id',
                'SELECT * FROM tariff_subscription_charges ORDER BY id',
                'SELECT id,status,due_at,paid_until FROM tariff_subscriptions ORDER BY id',
                'SELECT id,status FROM payment_intents ORDER BY id')]
        previous = snapshot()
        for migration in sorted((network.ROOT/'migrations').glob('*.sql')):
            if 87 < int(migration.name[:4]) <= 93:
                db.executescript(migration.read_text())
        self.assertEqual(snapshot(),previous)
        self.assertEqual(db.execute('SELECT channel,consent_snapshot FROM control_notice_campaigns c JOIN'
                          ' control_notice_campaign_recipients t ON t.campaign_id=c.id WHERE c.id=?',(campaign,)).fetchall(),
                         [('internal',None)])
        self.assertEqual(set(db.execute('SELECT channel FROM campaign_channel_bindings WHERE user_id=?',(fixture.u,))),
                         {('email',),('telegram',)})
        for table in ('campaign_channel_consents','control_notice_deliveries','subscription_renewal_active',
                      'subscription_renewal_mandates','operating_requests','operating_decisions'):
            self.assertEqual(db.execute(f'SELECT count(*) FROM {table}').fetchone()[0],0,table)
        self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
        self.assertEqual(db.execute('PRAGMA integrity_check').fetchone()[0],'ok')


if __name__ == '__main__':
    unittest.main()
