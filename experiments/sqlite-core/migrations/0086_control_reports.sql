-- Only settlement event families that yield recognized revenue or Pay activity.
CREATE INDEX control_report_settlements ON settlement_batches(created_at,id)
WHERE event_type IN ('payment_capture','payment_refund','payment_partial_return','payment_chargeback',
                     'merchant_fee','terminal_fee','tariff_subscription_charge','company_formation',
                     'bank_application_fee','share_listing_fee');
