'use strict';
let managementSeq=0, managementData=null, managementDraft=null;
const managementRoles={owner:'Владелец',analyst:'Аналитик',product_manager:'Менеджер продуктов'};
const managementStatus={invited:'Приглашён',active:'Работает',revoked:'Отозвано',declined:'Отклонено'};
Object.assign(errors,{management_version:'Данные изменились. Обновите кабинет.',invalid_management:'Недопустимые параметры или состояние.',management_limit:'Достигнут лимит сотрудников или черновиков.'});
let issuerConfig=null, issuerGeneration=0, issuerBusy=false;
function clearIssuerConfig(){
  ++issuerGeneration;issuerConfig=null;issuerBusy=false;
  $('manage-issuer-authorization').hidden=true;$('manage-issuer-form').hidden=true;
  $('manage-issuer-form').reset();
  $('manage-issuer-reload').hidden=true;msg('manage-issuer-message');
}
function issuerEndpoint(bank){return '/managed-banks/'+encodeURIComponent(bank)+'/card-authorization';}
function issuerCurrent(bank,generation,session){
  return generation===issuerGeneration&&session===epoch&&$('manage-bank').value===bank&&managementData?.role==='owner';
}
function readIssuerForm(){
  const minutes=$('manage-issuer-minutes').valueAsNumber;
  return Number.isInteger(minutes)&&minutes>=1&&minutes<=60?{
    enabled:$('manage-issuer-enabled').checked,hold_seconds:minutes*60
  }:null;
}
function syncIssuerForm(){
  const form=$('manage-issuer-form'), changed=readIssuerForm();
  $('manage-issuer-enabled').disabled=!issuerConfig||issuerBusy;
  $('manage-issuer-minutes').disabled=!issuerConfig||issuerBusy;
  $('manage-issuer-reload').disabled=issuerBusy;
  $('manage-issuer-save').disabled=issuerBusy||!issuerConfig||!changed||
    (changed.enabled===issuerConfig.enabled&&changed.hold_seconds===issuerConfig.hold_seconds);
  form.setAttribute('aria-busy',String(issuerBusy));
}
function installIssuerConfig(data){
  if(typeof data.enabled!=='boolean'||!Number.isInteger(data.hold_seconds)||data.hold_seconds<60||data.hold_seconds>3600||
    !Number.isSafeInteger(data.version)||data.version<0)throw new Error('invalid_management');
  issuerConfig=data;
  $('manage-issuer-enabled').checked=data.enabled;
  const input=$('manage-issuer-minutes'),whole=data.hold_seconds%60===0;
  input.value=whole?String(data.hold_seconds/60):'';
  msg('manage-issuer-message',whole?'':'Текущий срок задан с точностью до секунды: '+data.hold_seconds+' с. Чтобы изменить настройки, укажите срок целыми минутами.');
}
async function loadIssuerConfig(){
  clearIssuerConfig();
  const bank=$('manage-bank').value;
  if(!bank||!token||managementData?.role!=='owner')return;
  const generation=issuerGeneration,session=epoch;
  $('manage-issuer-authorization').hidden=false;
  msg('manage-issuer-message','Загружаем настройки…');
  try{
    const data=await api(issuerEndpoint(bank));
    if(!issuerCurrent(bank,generation,session))return;
    installIssuerConfig(data);
    $('manage-issuer-form').hidden=false;
  }catch(error){
    if(!issuerCurrent(bank,generation,session))return;
    msg('manage-issuer-message','Не удалось загрузить настройки авторизации.',true);
    $('manage-issuer-reload').hidden=false;
  }finally{if(issuerCurrent(bank,generation,session))syncIssuerForm();}
}
$('manage-issuer-reload').onclick=loadIssuerConfig;
$('manage-issuer-form').oninput=syncIssuerForm;
$('manage-issuer-form').onsubmit=async event=>{
  event.preventDefault();
  const bank=$('manage-bank').value,generation=issuerGeneration,session=epoch;
  if(!issuerConfig||issuerBusy||!token||!issuerCurrent(bank,generation,session))return;
  const draft=readIssuerForm();
  if(!draft||$('manage-issuer-save').disabled)return;
  issuerBusy=true;syncIssuerForm();msg('manage-issuer-message','Сохраняем настройки…');
  try{
    const result=await api(issuerEndpoint(bank),'POST',{...draft,version:issuerConfig.version});
    if(!issuerCurrent(bank,generation,session))return;
    installIssuerConfig(result);
    msg('manage-issuer-message','Настройки авторизации сохранены.');
  }catch(error){
    if(!issuerCurrent(bank,generation,session))return;
    issuerConfig=null;
    const conflict=error.status===409||['management_version','state_changed'].includes(error.message);
    msg('manage-issuer-message',conflict?'Настройки уже изменились. Обновите их и проверьте перед сохранением.':
      'Не удалось подтвердить сохранение. Обновите настройки и проверьте их состояние.',true);
    $('manage-issuer-reload').hidden=false;
  }finally{
    if(issuerCurrent(bank,generation,session)){issuerBusy=false;syncIssuerForm();}
  }
};
function managementNew(){managementDraft=null;$('manage-draft-form').reset();$('manage-save').textContent='Сохранить черновик';}
function resetManagement(){managementSeq++;managementData=null;clearIssuerConfig();managementNew();$('manage-bank').replaceChildren();$('manage-body').hidden=true;$('manage-staff-form').reset();for(const id of ['manage-invites','manage-capital','manage-licenses','manage-report','manage-staff','manage-drafts','manage-audit'])$(id).replaceChildren();msg('manage-message');}
async function managementChange(bank,op,data,btn){const e=epoch;if(await mutate('/managed-banks/'+encodeURIComponent(bank)+'/'+op,data,btn,'manage-message')){if(e===epoch){managementNew();await loadManagementView('management');}return true;}return false;}
async function loadManagementView(view){if(view!=='management'||!token)return;const s=++managementSeq,e=epoch;try{const d=await api('/managed-banks');if(e!==epoch||s!==managementSeq)return;const sel=$('manage-bank'),old=sel.value;sel.replaceChildren();$('manage-invites').replaceChildren();for(const i of d.invitations){const box=element('div',undefined,'application-item');box.append(element('h3',i.name),element('p',managementRoles[i.role],'muted'));const controls=element('div',undefined,'card-controls');for(const [title,op] of [['Принять','accept'],['Отклонить','decline']]){const btn=action(title,()=>managementChange(i.bank,op,{version:i.version},btn));controls.append(btn);}box.append(controls);$('manage-invites').append(box);}for(const i of d.items){const o=element('option',i.name+' · '+managementRoles[i.role]);o.value=i.id;sel.append(o);}if(d.items.some(i=>i.id===old))sel.value=old;if(!sel.value){$('manage-body').hidden=true;managementData=null;clearIssuerConfig();msg('manage-message','Нет банков с доступом к управлению.');return;}await managementLoad();}catch(error){if(e===epoch&&s===managementSeq)msg('manage-message',err(error),true);}}
async function managementLoad(){const bank=$('manage-bank').value;if(!bank||!token)return;const s=++managementSeq,e=epoch;managementData=null;clearIssuerConfig();managementNew();$('manage-body').hidden=true;try{const d=await api('/managed-banks/'+encodeURIComponent(bank));if(s!==managementSeq||e!==epoch)return;managementData=d;$('manage-body').hidden=false;void loadIssuerConfig();$('manage-name').textContent=d.name;$('manage-role').textContent=managementRoles[d.role];for(const id of ['manage-capital','manage-licenses','manage-report','manage-staff','manage-drafts','manage-audit'])$(id).replaceChildren();if(d.capital_registry){row($('manage-capital'),'Учредитель','100% начального капитала',d.capital_registry.founder);row($('manage-capital'),'Первоначальный капитал','Реестр учреждения',money(d.capital_registry.initial_capital_minor)+' VLR');}for(const l of d.licenses)row($('manage-licenses'),({deposit:'Депозитная лицензия',lending:'Кредитная',card_issuance:'Выпуск карт',acquiring:'Эквайринг'})[l.kind]||l.kind,'Лицензия симуляции',l.status==='active'?'Действует':l.status);$('manage-report-panel').hidden=!d.report;$('manage-staff-panel').hidden=d.staff===null;$('manage-draft-panel').hidden=d.drafts===null;$('manage-audit-panel').hidden=d.events===null;
if(d.report){const r=d.report;for(const [title,key] of [['Активы','assets_minor'],['Обязательства','liabilities_minor'],['Капитал','equity_minor'],['Резервы','reserve_minor'],['Депозиты клиентов','deposit_minor']])row($('manage-report'),title,'Учётный остаток',money(r[key])+' VLR');row($('manage-report'),'Клиентские счета','Открытые счета',String(r.customer_count));row($('manage-report'),'Сверка книги','Сумма проводок',money(r.trial_balance_minor)+' VLR');}
for(const i of d.staff||[]){const box=element('div',undefined,'application-item');box.append(element('h3',i.username),element('p',managementRoles[i.role]+' · '+managementStatus[i.status],'muted'));if(['active','invited'].includes(i.status)){const btn=action('Отозвать',()=>{if(confirm('Отозвать доступ?'))managementChange(bank,'revoke',{username:i.username,version:i.version},btn);});box.append(btn);} $('manage-staff').append(box);}if(d.staff&&!d.staff.length)$('manage-staff').append(element('p','Команда пока пуста.','muted'));
for(const dft of d.drafts||[]){const box=element('div',undefined,'application-item');box.append(element('h3',dft.name),element('p',(dft.kind==='saving'?'Вклад':'Кредит')+' · '+(dft.rate_bps/100)+'% · '+dft.days+' дн.'),element('p',money(dft.min_minor)+' – '+money(dft.max_minor)+' VLR · версия '+dft.version+' · '+(dft.archived?'Архив':'Черновик'),'muted'));if(!dft.archived){const controls=element('div',undefined,'card-controls');const edit=action('Редактировать',()=>{managementDraft=dft;for(const [id,value] of [['manage-product-name',dft.name],['manage-kind',dft.kind],['manage-rate',dft.rate_bps],['manage-days',dft.days],['manage-min',money(dft.min_minor).replace(/\s/g,'')],['manage-max',money(dft.max_minor).replace(/\s/g,'')]])$(id).value=value;$('manage-save').textContent='Сохранить изменения';$('manage-product-name').focus();});const archive=action('В архив',()=>{if(confirm('Архивировать черновик?'))managementChange(bank,'archive',{id:dft.id,version:dft.version},archive);});controls.append(edit,archive);box.append(controls);} $('manage-drafts').append(box);}for(const i of d.events||[])row($('manage-audit'),({invite:'Приглашение',accept:'Принятие приглашения',decline:'Отказ',revoke:'Отзыв доступа',draft:'Сохранение черновика',archive:'Архивация'})[i.kind]||i.kind,dateLabel(i.created_at)+(i.actor?' · '+i.actor:''),i.payload?.username||i.payload?.name||'');msg('manage-message');}catch(error){if(s===managementSeq&&e===epoch)msg('manage-message',err(error),true);}}
$('manage-bank').onchange=managementLoad;$('manage-refresh').onclick=()=>loadManagementView('management');$('manage-new').onclick=managementNew;
$('manage-staff-form').onsubmit=async e=>{e.preventDefault();if(!managementData?.staff)return;const username=$('manage-username').value.trim(),old=managementData.staff.find(i=>i.username===username);if(await managementChange($('manage-bank').value,'invite',{username,role:$('manage-staff-role').value,version:old?.version||0},$('manage-invite')))$('manage-staff-form').reset();};
$('manage-draft-form').onsubmit=async e=>{e.preventDefault();if(!managementData?.drafts||busy)return;const lo=minor($('manage-min').value),hi=minor($('manage-max').value);if(!lo||!hi||BigInt(hi)<BigInt(lo)||!crypto?.randomUUID){msg('manage-message',errors.invalid_management,true);return;}managementDraft??={id:crypto.randomUUID(),version:0};await managementChange($('manage-bank').value,'draft',{id:managementDraft.id,version:managementDraft.version,name:$('manage-product-name').value.trim(),kind:$('manage-kind').value,rate_bps:Number($('manage-rate').value),days:Number($('manage-days').value),min_minor:lo,max_minor:hi},$('manage-save'));};
