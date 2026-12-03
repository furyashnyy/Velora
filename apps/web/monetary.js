'use strict';
let cbSequence=0, cbCurrent=null;
Object.assign(errors,{invalid_cb_proposal:'Проверьте параметры, процентный коридор и обоснование.',policy_changed:'Политика изменилась. Обновите данные; устаревшую заявку можно отклонить.',proposal_limit:'Слишком много открытых предложений.',proposal_final:'Решение уже принято.',issuance_cap:'Превышен лимит эмиссии.',facility_insufficient:'В отдельном фонде недостаточно средств.',cb_not_found:'Центральный банк не найден.'});
function cbFormError(e){
 const labels={invalid_action:'Проверьте параметры операции.',already_exists:'Валюта с таким кодом уже существует.',recipient_unavailable:'У получателя нет доступного счёта в этой валюте.',not_found:'Один из участников совета не найден или недоступен.',forbidden:'Для этой операции нужны права регулятора или участника совета.'};
 return labels[e.message]||err(e);
}
function cbPct(n){return (n/100).toLocaleString('ru-RU',{maximumFractionDigits:2})+'%';}
function cbKind(k){return {policy:'Изменение политики',issue:'Эмиссия',withdraw:'Изъятие'}[k]||k;}
function resetMonetary(){cbSequence++;cbCurrent=null;const registry=$('cb-registry');if(registry){registry.hidden=true;registry.open=false;$('cb-register-form').reset();msg('cb-register-message');}const target=$('cb-issue-recipient');if(target)target.value='';$('cb-select').replaceChildren();$('cb-form').reset();$('cb-proposer').hidden=true;$('cb-governance').hidden=true;for(const id of ['cb-summary','cb-rates','cb-monitor','cb-history','cb-proposals'])$(id).replaceChildren();for(const id of ['cb-message','cb-submit-message','cb-decision-message'])msg(id);cbToggle();}
async function loadMonetaryView(view,preferredCurrency){if(view!=='monetary'||!token)return;const s=++cbSequence,e=epoch;try{const [data,rights]=await Promise.all([api('/central-banks'),api('/permissions').catch(()=>({regulator:false}))]);if(s!==cbSequence||e!==epoch)return;cbRegistryPanel().hidden=rights.regulator!==true;const select=$('cb-select'),old=select.value;select.replaceChildren();for(const b of data.items){const o=element('option',b.currency.replace('SIM:','')+' · '+b.name);o.value=b.cb;select.append(o);}const preferred=data.items.find(b=>b.currency===preferredCurrency);if(preferred)select.value=preferred.cb;else if(data.items.some(b=>b.cb===old))select.value=old;await cbLoad();}catch(error){if(s===cbSequence&&e===epoch)msg('cb-message',err(error),true);}}
async function cbLoad(){const cb=$('cb-select').value;if(!cb||!token)return;const recipient=$('cb-issue-recipient');if(recipient&&cbCurrent&&cbCurrent.cb!==cb)recipient.value='';const s=++cbSequence,e=epoch;cbCurrent=null;$('cb-proposer').hidden=true;$('cb-governance').hidden=true;for(const id of ['cb-summary','cb-rates','cb-monitor','cb-history','cb-proposals'])$(id).replaceChildren();try{const [d,g]=await Promise.all([api('/central-banks/'+cb),api('/central-banks/'+cb+'/governance')]);if(s!==cbSequence||e!==epoch)return;const a=d.summary,c=a.currency.replace('SIM:',''),suffix=' '+c;cbCurrent=a;cbIssueField();cbToggle();const summary=$('cb-summary');summary.append(element('p','Денежная база','muted'),element('div',money(a.monetary_base_minor)+suffix,'cb-metric'));row(summary,'Депозиты до востребования','Доступные клиентские остатки',a.demand_deposits_minor===null?'Мало данных':money(a.demand_deposits_minor)+suffix);row(summary,'Фонд эмиссии','Изолированные средства',money(a.facility_minor)+suffix);row(summary,'Эмиссия сегодня','Лимит UTC: '+money(a.daily_issue_cap_minor)+suffix,money(a.issued_today_minor)+suffix);row(summary,'Выпущено / изъято','После v0.8',money(a.issued_minor)+' / '+money(a.withdrawn_minor)+suffix);const rates=$('cb-rates');for(const [title,value] of [['Депозитная',a.deposit_bps],['Ключевая',a.key_bps],['Кредитная',a.lending_bps]]){const box=element('div');box.append(element('small',title),element('strong',cbPct(value)));rates.append(box);}rates.parentElement.querySelector('.cb-reserve-note')?.remove();rates.after(element('p','Ориентир резервов: '+cbPct(a.reserve_bps)+' · версия '+a.version,'muted cb-reserve-note'));
 const monitor=$('cb-monitor');for(const b of d.banks){const box=element('div',undefined,'cb-monitor-item');box.append(element('h3',b.name),element('p','Резервы '+money(b.reserve_minor)+suffix),element('p',b.indicative_requirement_minor===null?'Ориентир: мало данных':'Ориентир '+money(b.indicative_requirement_minor)+suffix,'muted'),element('p',(b.reconciled?'Сверка: совпадает':'Сверка: расхождение')+' · '+(b.meets_indicative_requirement===null?'Не рассчитан':b.meets_indicative_requirement?'Ориентир выполнен':'Ниже ориентира'),'muted'));monitor.append(box);}if(!d.banks.length)monitor.append(element('p','Нет резервных счетов.','muted'));
 for(const h of d.history)row($('cb-history'),'Версия '+h.version,dateLabel(h.effective_at),cbPct(h.key_bps));$('cb-proposer').hidden=!g.proposer;$('cb-governance').hidden=!(g.proposer||g.reviewer);for(const [id,value] of [['cb-key',a.key_bps],['cb-deposit',a.deposit_bps],['cb-lending',a.lending_bps],['cb-reserve',a.reserve_bps]])$(id).value=value;
 for(const q of g.items){const box=element('div',undefined,'application-item');box.append(element('h3',cbKind(q.kind)),element('p',q.kind==='policy'?`Ключевая ${cbPct(q.key_bps)} · депозитная ${cbPct(q.deposit_bps)} · кредитная ${cbPct(q.lending_bps)} · резервы ${cbPct(q.reserve_bps)}`:money(q.amount_minor)+suffix),element('p',q.reason),element('p',({pending:'На рассмотрении',approved:'Одобрено',rejected:'Отклонено'})[q.status]+' · '+dateLabel(q.created_at),'muted'));if(q.recipient)box.append(element('p','Получатель эмиссии: '+q.recipient));if(q.decision_reason)box.append(element('p',q.decision_reason,'muted'));if(g.reviewer&&!q.own&&q.status==='pending'){const label=element('label','Причина решения'),input=element('textarea');input.maxLength=500;input.rows=2;label.append(input);box.append(label);const controls=element('div',undefined,'card-controls');for(const [name,decision] of [['Одобрить','approve'],['Отклонить','reject']]){const btn=action(name,async()=>{const reason=input.value.trim();if(reason.length<5){msg('cb-decision-message',errors.invalid_decision,true);return;}if(!confirm(name+' предложение?'))return;if(await mutate('/central-banks/'+cb+'/proposals/'+q.id+'/decision',{decision,reason},btn,'cb-decision-message',false))await cbLoad();});controls.append(btn);}box.append(controls);}else if(q.own&&q.status==='pending')box.append(element('p','Нужен другой участник совета.','muted'));$('cb-proposals').append(box);}if(!g.items.length)$('cb-proposals').append(element('p','Нет предложений.','muted'));msg('cb-message');
 }catch(error){if(s===cbSequence&&e===epoch)msg('cb-message',err(error),true);}}
function cbToggle(){
 const kind=$('cb-kind').value,p=kind==='policy';
 $('cb-policy-fields').hidden=!p;$('cb-amount-label').hidden=p;
 const label=$('cb-issue-recipient-label');
 if(label){label.hidden=!(kind==='issue'&&cbCurrent?.can_issue_to_wallet);$('cb-issue-recipient').disabled=label.hidden;}
}
function cbIssueField(){
 if($('cb-issue-recipient-label'))return;
 const label=element('label','Получатель (по желанию)'),input=element('input');
 label.id='cb-issue-recipient-label';label.hidden=true;input.id='cb-issue-recipient';input.maxLength=32;input.pattern='[a-z0-9_]{3,32}';input.autocomplete='off';input.spellcheck=false;input.placeholder='Имя пользователя';
 label.append(input,element('small','Получатель должен открыть счёт этой валюты. Без имени деньги поступят в фонд ЦБ.','muted'));
 $('cb-amount-label').after(label);
 const issue=$('cb-kind').querySelector('[value="issue"]');
 issue.textContent='Эмиссия';
}
function cbRegistryPanel(){
 let panel=$('cb-registry');if(panel)return panel;
 panel=element('details',undefined,'surface panel vpay-sub-panel');panel.id='cb-registry';panel.hidden=true;
 panel.append(element('summary','Зарегистрировать валюту и ЦБ'),element('p','Валюта создаётся с нулевой эмиссией. В совет назначаются два разных действующих аккаунта, чтобы один предлагал выпуск, а другой подтверждал.','muted'));
 const form=element('form');form.id='cb-register-form';
 const fields=[
  ['code','Код валюты','AUR',3,'[A-Za-z]{3}'],
  ['currency_name','Название валюты','Аур',64],
  ['bank_name','Название центрального банка','ЦБ Аурии',80],
  ['proposer','Кто подаёт предложения','alice',32,'[a-z0-9_]{3,32}'],
  ['reviewer','Кто одобряет предложения','bob',32,'[a-z0-9_]{3,32}'],
  ['cap','Дневной лимит эмиссии (в валюте ЦБ)','50000,00',14]
 ];
 for(const [key,title,placeholder,max,pattern] of fields){
  const label=element('label',title),input=element('input');
  input.name=key;input.required=true;input.placeholder=placeholder;input.maxLength=max;input.autocomplete='off';
  if(pattern)input.pattern=pattern;if(key==='code')input.setAttribute('autocapitalize','characters');if(key==='cap')input.inputMode='decimal';
  label.append(input);form.append(label);
 }
 const btn=element('button','Создать валюту и ЦБ','primary');btn.type='submit';form.append(btn);
 const status=element('p',undefined,'message');status.id='cb-register-message';status.setAttribute('role','status');
 panel.append(form,status);
 $('cb-summary').closest('.vpay-sub-panel').before(panel);
 form.onsubmit=async e=>{
  e.preventDefault();if(busy)return;
  const f=new FormData(form),value=k=>String(f.get(k)||'').trim();
  const code=value('code').toUpperCase(),currency_name=value('currency_name'),bank_name=value('bank_name'),proposer=value('proposer'),reviewer=value('reviewer'),daily_issue_cap_minor=minor(value('cap'));
  if(!/^[A-Z]{3}$/.test(code)||currency_name.length<2||bank_name.length<3||!daily_issue_cap_minor||BigInt(daily_issue_cap_minor)>1000000000n||proposer===reviewer){
   msg(status.id,'Проверьте код, названия, разных участников совета и лимит.',true);return;
  }
  if(!confirm('Создать '+code+' и назначить двух участников совета?'))return;
  if(await mutate('/central-banks',{code,currency_name,bank_name,proposer,reviewer,daily_issue_cap_minor},btn,status.id,true,cbFormError)){
   form.reset();msg(status.id,'Валюта '+code+' и центральный банк зарегистрированы.');
   await loadMonetaryView('monetary','SIM:'+code);
  }
 };
 return panel;
}
$('cb-select').onchange=cbLoad;$('cb-refresh').onclick=()=>loadMonetaryView('monetary');$('cb-kind').onchange=cbToggle;
$('cb-form').onsubmit=async e=>{e.preventDefault();if(!cbCurrent||busy)return;const a=cbCurrent,kind=$('cb-kind').value,reason=$('cb-reason').value.trim(),body={kind,expected_version:a.version,reason};if(kind==='policy'){for(const [key,id] of [['key_bps','cb-key'],['deposit_bps','cb-deposit'],['lending_bps','cb-lending'],['reserve_bps','cb-reserve']]){if(!/^\d+$/.test($(id).value)){msg('cb-submit-message',errors.invalid_cb_proposal,true);return;}body[key]=Number($(id).value);}if(body.deposit_bps>body.key_bps||body.key_bps>body.lending_bps){msg('cb-submit-message',errors.invalid_cb_proposal,true);return;}}else{body.amount_minor=minor($('cb-amount').value);if(!body.amount_minor||(kind==='issue'&&BigInt(body.amount_minor)>BigInt(a.daily_issue_cap_minor||'0'))||(a.operation_cap_minor&&BigInt(body.amount_minor)>BigInt(a.operation_cap_minor))){msg('cb-submit-message',errors.invalid_cb_proposal,true);return;}const target=$('cb-issue-recipient');if(kind==='issue'&&a.can_issue_to_wallet&&target?.value.trim())body.recipient=target.value.trim();}if(reason.length<5||!confirm('Отправить: '+cbKind(kind)+'?'))return;if(await mutate('/central-banks/'+a.cb+'/governance',body,$('cb-submit'),'cb-submit-message',true,cbFormError)){$('cb-reason').value='';if($('cb-issue-recipient'))$('cb-issue-recipient').value='';await cbLoad();}};
