WITH me(u) AS (VALUES (?1))
SELECT json_object('simulation',json('true'),'month',strftime('%Y-%m','now'),
 'budgets',json((SELECT json_group_array(json_object('id',id,'label',label,'currency',currency,'event_type',event_type,'limit_minor',CAST(limit_minor AS TEXT),'used_minor',used_minor)) FROM (SELECT * FROM budget_usage WHERE user_id=(SELECT u FROM me) ORDER BY currency,event_type))),
 'contacts',json((SELECT json_group_array(json_object('account_id',account_id,'label',label,'bank',book,'currency',currency)) FROM (SELECT c.*,a.book,a.currency FROM personal_contacts c JOIN accounts a ON a.id=c.account_id WHERE c.user_id=(SELECT u FROM me) ORDER BY c.label,c.account_id))))
