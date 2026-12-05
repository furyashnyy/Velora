WITH owned AS (
  SELECT p.id,p.terminal_id,p.amount,p.description,p.expires_at,p.created_at,p.authorization_hold_seconds,p.verification_only,p.hold_expires_at,p.buyer,p.card_authorization,
         CASE WHEN (p.status='pending' OR (p.status='authorized' AND p.authorization_hold_seconds IS NULL AND p.card_authorization=0)) AND p.expires_at<=unixepoch()
              THEN 'expired' WHEN (SELECT fully_refunded FROM control_payment_return_display WHERE id=p.id) THEN 'refunded' ELSE p.status END AS status,
         p.changed_at,c.name AS merchant,t.name AS terminal
  FROM companies c
  JOIN merchants m ON m.company_id=c.id
  JOIN payment_terminals t ON t.merchant_id=m.id
  JOIN payment_intents p ON p.terminal_id=t.id
  WHERE c.founder=?1
), page AS (
  SELECT * FROM owned
  WHERE (?2 IS NULL OR terminal_id=?2)
    AND (?3 IS NULL OR status=?3)
    AND (?4 IS NULL OR instr(lower(description),lower(?4))>0 OR instr(id,lower(?4))>0)
    AND (?5 IS NULL OR created_at<?5 OR (created_at=?5 AND id<?6))
  ORDER BY created_at DESC,id DESC
  LIMIT ?7
)
SELECT json_object(
  'items',json(COALESCE((SELECT json_group_array(json_object(
    'id',id,'card_authorization',json(CASE card_authorization WHEN 1 THEN 'true' ELSE 'false' END),'returned_amount_minor',CAST((SELECT returned_minor FROM control_payment_return_display WHERE id=fee_rows.id) AS TEXT),'captured_amount_minor',CAST((SELECT a.captured_amount FROM payment_actuals a WHERE a.id=fee_rows.id) AS TEXT),'authorization_hold_seconds',authorization_hold_seconds,'verification_only',json(CASE verification_only WHEN 1 THEN 'true' ELSE 'false' END),'hold_expires_at',CASE WHEN buyer IS NOT NULL THEN COALESCE(hold_expires_at,expires_at) END,'terminal_id',terminal_id,'amount_minor',CAST(amount AS TEXT),'payment_method',(SELECT a.payment_method FROM payment_actuals a WHERE a.id=fee_rows.id),'fee_minor',CAST(COALESCE((SELECT a.fee_minor FROM payment_actuals a WHERE a.id=fee_rows.id),0) AS TEXT),'merchant_net_minor',CAST(COALESCE((SELECT a.captured_amount FROM payment_actuals a WHERE a.id=fee_rows.id),amount)-COALESCE((SELECT a.fee_minor FROM payment_actuals a WHERE a.id=fee_rows.id),0) AS TEXT),
    'description',description,'status',status,'merchant',merchant,'terminal',terminal,
    'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',created_at,'unixepoch'),'created_epoch',created_at,
    'expires_at',strftime('%Y-%m-%dT%H:%M:%SZ',expires_at,'unixepoch')
  )) FROM page fee_rows),'[]')),
  'summary',CASE WHEN ?8=1 THEN (
    SELECT json_object(
      'captured_minor',CAST(COALESCE(SUM(CASE WHEN status='captured' AND changed_at>=unixepoch()-2592000 THEN ((SELECT a.captured_amount FROM payment_actuals a WHERE a.id=owned.id)-(SELECT returned_minor FROM control_payment_return_display WHERE id=owned.id)) END),0) AS TEXT),
      'authorized_minor',CAST(COALESCE(SUM(CASE WHEN status='authorized' THEN amount END),0) AS TEXT)
    ) FROM owned
  ) ELSE NULL END
);
