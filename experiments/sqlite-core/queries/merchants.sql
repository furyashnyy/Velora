SELECT json_object('items',json(COALESCE((
  SELECT json_group_array(json_object(
    'id',m.id,
    'company_id',c.id,
    'name',c.name,
    'card_authorization_enabled',json(CASE COALESCE(s.enabled,1) WHEN 1 THEN 'true' ELSE 'false' END),
    'authorization_amount_minor',CAST(s.amount_minor AS TEXT),
    'terminals',json(COALESCE((
      SELECT json_group_array(json_object(
        'id',t.id,
        'name',t.name,
        'authorization_amount_minor',(SELECT CAST(d.amount_minor AS TEXT) FROM terminal_authorization_defaults d WHERE d.terminal_id=t.id)
      ))
      FROM (SELECT * FROM payment_terminals WHERE merchant_id=m.id ORDER BY created_at,id)t
    ),'[]'))
  ))
  FROM (SELECT * FROM merchants ORDER BY created_at,id)m
  JOIN companies c ON c.id=m.company_id
  LEFT JOIN merchant_authorization_settings s ON s.merchant_id=m.id
  WHERE c.founder=?1
),'[]')))
