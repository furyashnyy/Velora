WITH own AS MATERIALIZED (
 SELECT * FROM owned_postings WHERE user_id=?1 AND journal_id=?2 AND account_id=?3
)
SELECT json_object(
 'simulation',json('true'),'document_type','posting_receipt','journal_id',o.journal_id,
 'account_id',o.account_id,'bank',o.bank,'currency',o.currency,'amount_minor',CAST(o.amount AS TEXT),
 'event_type',o.event_type,'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',o.created_at,'unixepoch'),
 'details',json(CASE
   WHEN c.id IS NOT NULL THEN json_patch('{}',json_object(
     'kind','card_transfer','counterparty_username',u.username,
     'card_last_four',CASE WHEN o.account_id=c.from_id THEN m.sender_last_four ELSE m.recipient_last_four END))
   WHEN p.id IS NOT NULL THEN json_patch('{}',json_object(
     'kind',CASE e.payment_method WHEN 'fast_pay' THEN 'fast_pay' ELSE 'velora_pay' END,
     'merchant_name',p.merchant,'comment',p.description,
     'card_last_four',CASE WHEN e.payment_method IS NOT 'fast_pay' THEN substr(n.number,-4) END))
   WHEN o.event_type='currency_burn' THEN json_object('kind','currency_burn')
   ELSE json_object('kind','other')
 END)
)
FROM own o
LEFT JOIN card_transfer_receipts c ON o.event_type IN ('transfer','rtgs') AND c.id=o.correlation AND o.account_id IN (c.from_id,c.to_id)
LEFT JOIN card_transfer_masks m ON m.receipt_id=c.id
LEFT JOIN accounts a ON a.id=CASE WHEN o.account_id=c.from_id THEN c.to_id ELSE c.from_id END
LEFT JOIN users u ON u.id=a.owner_id AND u.deleted_at IS NULL
LEFT JOIN control_payment_returns r ON o.event_type IN ('payment_partial_return','payment_chargeback') AND r.id=o.correlation
LEFT JOIN payment_context p ON o.event_type IN ('payment_hold','payment_capture','payment_release','payment_refund','payment_partial_return','payment_chargeback')
 AND p.id=COALESCE(r.payment_id,o.correlation) AND p.buyer=o.user_id AND p.buyer_account=o.account_id
LEFT JOIN payment_actions e ON e.payment_id=p.id AND e.action='authorized'
LEFT JOIN virtual_card_numbers n ON n.card_id=e.card_id
