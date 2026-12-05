WITH recent AS MATERIALIZED (
 SELECT * FROM owned_postings WHERE user_id=?1
 AND (?2 IS NULL OR (created_at,journal_id,account_id)<(?2,?3,?4))
 ORDER BY created_at DESC,journal_id DESC,account_id DESC LIMIT ?5
)
SELECT json_object('items',json_group_array(json_object(
 '_cursor_epoch',created_at,'id',journal_id,'account_id',account_id,'bank',bank,'type',event_type,
 'currency',currency,'amount_minor',CAST(amount AS TEXT),
 'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',created_at,'unixepoch'),
 'receipt_kind',receipt_kind
)))
FROM (
 SELECT o.*,CASE
   WHEN c.id IS NOT NULL THEN 'card_transfer'
   WHEN v.id IS NOT NULL THEN CASE e.payment_method WHEN 'fast_pay' THEN 'fast_pay' ELSE 'velora_pay' END
   WHEN o.event_type='currency_burn' THEN 'currency_burn'
 END AS receipt_kind
 FROM recent o
 LEFT JOIN card_transfer_receipts c ON o.event_type IN ('transfer','rtgs') AND c.id=o.correlation AND o.account_id IN (c.from_id,c.to_id)
 LEFT JOIN control_payment_returns r ON o.event_type IN ('payment_partial_return','payment_chargeback') AND r.id=o.correlation
 LEFT JOIN payment_intents p ON o.event_type IN ('payment_hold','payment_capture','payment_release','payment_refund','payment_partial_return','payment_chargeback')
  AND p.id=COALESCE(r.payment_id,o.correlation) AND p.buyer=o.user_id
 LEFT JOIN virtual_cards v ON v.id=p.card_id AND v.account_id=o.account_id
 LEFT JOIN payment_actions e ON e.payment_id=p.id AND e.action='authorized'
 ORDER BY o.created_at DESC,o.journal_id DESC,o.account_id DESC
)
