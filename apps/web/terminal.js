'use strict';
const $=id=>document.getElementById(id);
let owner='',device='',credential=null,selected='',current=null,pending=null,busy=false,currency=$('invoice-currency').textContent;
let linkDown=false, terminalBank=null, checking=false, deviceHistory=[];
let authorizationDefault=null, invoiceAuthorization=false, saleDraft='', authorizationDraft='';
const uuid=/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i;
const endings=new Set(['captured','cancelled','expired','refunded']);
const states={pending:'Ожидает подтверждения',authorized:'Средства в резерве',captured:'Оплачено',cancelled:'Отменён',expired:'Срок истёк',refunded:'Возвращён'};
const errors={unauthorized:'Ключ или сессия недействительны.',credential_changed:'Ключ уже изменён. Обновите состояние.',payment_unavailable:'Операция недоступна в текущем состоянии.',idempotency_conflict:'Ключ запроса уже использован для другой суммы.',rate_limited:'Слишком много запросов. Повторите позже.',payment_not_found:'Платёж не найден.',invalid_amount:'Некорректная сумма.'};
function message(s='',error=false){$('pos-message').textContent=s;$('pos-message').classList.toggle('error',error);}
function connection(down){
  linkDown=down;const n=$('pos-connect-state');n.dataset.link=down?'offline':'online';
  n.querySelector('b').textContent=down?'Нет связи с сервером':'Касса подключена';
  $('pos-reconnect').hidden=!down;sync();
}
async function request(path,options){
  const controller=new AbortController(),timer=setTimeout(()=>controller.abort(),8000);
  try{
    const r=await fetch(path,{...options,signal:controller.signal,cache:'no-store',redirect:'error'});
    connection(false);return r;
  }catch{
    connection(true);const e=Error('Нет ответа от сервера Velora.');e.noResponse=true;throw e;
  }finally{clearTimeout(timer);}
}
async function api(path,token,body,idem){
  const h={};if(token)h.Authorization='Bearer '+token;if(body!==undefined)h['Content-Type']='application/json';if(idem)h['Idempotency-Key']=idem;
  const r=await request('/api/v1'+path,{method:body===undefined?'GET':'POST',headers:h,body:body===undefined?undefined:JSON.stringify(body)});
  let j;try{j=await r.json()}catch{const e=Error('Не удалось прочитать ответ сервера.');e.noResponse=true;throw e;}
  if(!r.ok){const e=Error(errors[j.error]||j.error||'Ошибка сервера');e.code=j.error;e.status=r.status;if(r.status>=500)e.noResponse=true;throw e;}return j;
}
function money(n){let v=BigInt(n);return (v/100n).toLocaleString('ru-RU')+','+String(v%100n).padStart(2,'0')+' '+currency;}
function minor(s){s=s.trim().replace(',','.');if(!/^\d{1,11}(\.\d{1,2})?$/.test(s))return null;const [a,b='']=s.split('.');const n=BigInt(a)*100n+BigInt(b.padEnd(2,'0'));return n>0n&&n<=1000000000000n?String(n):null;}
function validMinor(n){return typeof n==='string'&&/^[0-9]{1,13}$/.test(n)&&BigInt(n)>0n&&BigInt(n)<=1000000000000n;}
function decimalMinor(n){const v=BigInt(n);return String(v/100n)+','+String(v%100n).padStart(2,'0');}
function capturedMinor(p){
  const n=p?.captured_amount_minor;
  return validMinor(n)&&validMinor(p.amount_minor)&&BigInt(n)<=BigInt(p.amount_minor)?n:null;
}
function actionAmount(p){
  if(p.card_authorization===true&&['captured','refunded'].includes(p.status))return capturedMinor(p);
  return validMinor(p.amount_minor)?p.amount_minor:null;
}
function deviceAmount(p){
  const n=actionAmount(p);
  return n?(p.card_authorization===true&&['pending','authorized'].includes(p.status)?'До ':'')+money(n):'—';
}
function knownReceipt(p){return p?.status==='captured'&&(p.card_authorization!==true||!!capturedMinor(p));}
function canCapture(p){
  if(p?.status!=='authorized'||p.verification_only===true)return false;
  const timed=p.card_authorization===true||Number.isInteger(p.authorization_hold_seconds);
  return !timed||Number.isSafeInteger(p.hold_expires_at)&&p.hold_expires_at*1000>Date.now();
}
function setInvoiceMode(authorization, {reset=false}={}){
  const input=$('invoice-amount');
  if(reset){saleDraft='';authorizationDraft=authorizationDefault?decimalMinor(authorizationDefault):'';}
  else if(invoiceAuthorization)authorizationDraft=input.value;
  else saleDraft=input.value;
  invoiceAuthorization=authorization&&!!authorizationDefault;
  $('invoice-mode').hidden=!authorizationDefault;
  $('invoice-mode-sale').setAttribute('aria-pressed',String(!invoiceAuthorization));
  $('invoice-mode-auth').setAttribute('aria-pressed',String(invoiceAuthorization));
  $('invoice-amount-label').textContent=invoiceAuthorization?'Максимальная сумма':'Введите сумму';
  $('invoice-mode-note').hidden=!invoiceAuthorization;
  $('invoice-submit-label').textContent=invoiceAuthorization?'Создать авторизацию':'К оплате';
  input.value=invoiceAuthorization?authorizationDraft:saleDraft;
}
function syncCapture(){
  const special=current?.card_authorization===true;
  const field=$('capture-amount'), allowed=!linkDown&&canCapture(current);
  const ceiling=special&&validMinor(current.amount_minor)?current.amount_minor:null;
  const n=special?minor(field.value):null;
  const over=!!(n&&ceiling&&BigInt(n)>BigInt(ceiling));
  $('capture-amount-box').hidden=!special||!canCapture(current)||!ceiling;
  $('capture-amount-note').textContent=ceiling?(over?'Сумма превышает максимум. ':'')+'Не больше '+money(ceiling)+'.':'';
  field.setAttribute('aria-invalid',String(over));
  field.disabled=!allowed;
  $('capture').textContent=special?'Списать итоговую сумму':'Списать резерв';
  $('capture').disabled=!allowed||(special&&(!n||!ceiling||over));
}
$('invoice-mode-sale').onclick=()=>setInvoiceMode(false);
$('invoice-mode-auth').onclick=()=>setInvoiceMode(true);
$('capture-amount').oninput=()=>{if(!busy)syncCapture();};
async function run(fn){if(busy)return;busy=true;message();document.querySelectorAll('button, input, select').forEach(b=>{b.dataset.wasDisabled=String(b.disabled);b.disabled=true;});try{await fn();}catch(e){message(e.message||'Ошибка соединения.',true);}finally{busy=false;document.querySelectorAll('button, input, select').forEach(b=>{if('wasDisabled'in b.dataset){b.disabled=b.dataset.wasDisabled==='true';delete b.dataset.wasDisabled;}});sync();}}
function sync(){
  if(busy)return;
  $('issue-key').disabled=!owner||!selected||credential===undefined;$('revoke-key').disabled=!owner||!selected||!credential;
  syncCapture();$('cancel-payment').disabled=linkDown||!['pending','authorized'].includes(current?.status);
  $('receipt').hidden=!knownReceipt(current);$('invoice-submit').disabled=!!pending||linkDown;
  $('invoice-amount').disabled=!!pending;$('invoice-desc').disabled=!!pending;
  $('invoice-mode-sale').disabled=!!pending;$('invoice-mode-auth').disabled=!!pending;
  for(const key of $('pos-keypad').querySelectorAll('button'))key.disabled=!!pending;
  $('invoice-retry').hidden=!pending;$('invoice-retry').disabled=linkDown;
  $('invoice-key').hidden=!pending;$('invoice-key').textContent=pending?'Ключ повторного запроса: '+pending.key:'';
}
$('pos-keypad').addEventListener('click',e=>{
  const key=e.target.closest('button[data-digit]')?.dataset.digit,input=$('invoice-amount');
  if(!key||busy||input.disabled)return;
  const old=input.value.trim().replace('.',',');let value;
  if(key==='back')value=old.slice(0,-1);
  else if(key===','){if(old.includes(','))return;value=(old||'0')+',';}
  else {
    if(!/^\d{0,11}(,\d{0,2})?$/.test(old))return;
    if((old.includes(',')&&old.split(',')[1].length>=2)||(!old.includes(',')&&old.length>=11))return;
    value=(old==='0'?'':old)+key;
  }
  input.value=value;input.dispatchEvent(new Event('input',{bubbles:true}));
});
const resultWindow=$('pos-result-window');
function dismissResult(){if(resultWindow.open)resultWindow.close();window.VeloraReceipt?.hide();}
resultWindow.addEventListener('close',()=>window.VeloraReceipt?.hide());
function receiptContext(){
  return {merchant:$('merchant-name').textContent,terminal:$('terminal-name').textContent,bank:terminalBank,currency};
}
function result(payment,extra={}){
  if(!window.VeloraReceipt)return;
  window.VeloraReceipt.render(payment,{...receiptContext(),onPrint:knownReceipt(payment)&&!extra.uncertain?()=>printReceipt():undefined,onClose:dismissResult,...extra});
  if(!resultWindow.open)resultWindow.showModal();
}
async function probe(){
  const r=await request('/healthz',{method:'GET'});
  if(!r.ok)throw Error('Сервер ответил, но не готов принимать платежи.');
  message('Сервер Velora отвечает.');
}
$('pos-reconnect').onclick=()=>run(probe);
const menu=$('pos-menu'),devPanel=$('pos-dev-panel');
function setService(shown){
  $('device-info').hidden=true;
  $('pos-menu-main').hidden=shown;
  $('pos-menu-service').hidden=!shown;
  $('pos-menu-title').textContent=shown?'Служебные операции':'Меню терминала';
}
$('terminal-menu').onclick=()=>{setService(false);menu.showModal();};
$('pos-menu-close').onclick=()=>menu.close();
$('pos-dev-close').onclick=()=>devPanel.close();
if(document.body.dataset.terminalDev==='true')menu.querySelector('[data-pos-menu="dev"]').hidden=false;
menu.addEventListener('click',e=>{
  const target=e.target.closest('button[data-pos-menu]')?.dataset.posMenu;
  if(target==='service'||target==='back'){setService(target==='service');menu.querySelector(target==='service'?'[data-pos-menu="back"]':'[data-pos-menu="service"]').focus();return;}
  if(target==='info'){
    $('info-merchant').textContent=$('merchant-name').textContent;
    $('info-terminal').textContent=$('terminal-name').textContent;
    $('info-currency').textContent=currency;
    $('info-link').textContent=$('pos-connect-state').textContent.trim();
    $('pos-menu-service').hidden=true;
    $('device-info').hidden=false;
    $('pos-menu-title').textContent='Об устройстве';
    $('device-info').querySelector('button').focus();
    return;
  }
  if(!['amount','history','link','dev'].includes(target))return;
  menu.close();
  if(target==='amount')$('invoice-amount').focus();
  if(target==='history')$('pos-history').focus();
  if(target==='link')run(probe);
  if(target==='dev'&&document.body.dataset.terminalDev==='true')devPanel.showModal();
});
function tab(which){
  if(busy)return;
  hideKey();
  for(const mode of ['device','owner']){
    $(mode+'-panel').hidden=mode!==which;
    $(mode+'-tab').setAttribute('aria-pressed',String(mode===which));
  }
  message();
}
$('device-tab').onclick=()=>tab('device');$('owner-tab').onclick=()=>tab('owner');
async function loadCredential(){credential=undefined;$('credential-state').textContent='Загрузка…';if(!selected){$('credential-state').textContent='Нет зарегистрированных терминалов.';return;}const r=await api('/network/terminals/'+selected+'/credential',owner);credential=r.credential;$('credential-state').textContent=credential?(credential.active?'Ключ активен до ':'Ключ истёк: ')+new Date(credential.expires_at).toLocaleString('ru-RU'):'Ключ ещё не выпущен.';}
$('owner-form').onsubmit=e=>{e.preventDefault();run(async()=>{const password=$('owner-password').value;$('owner-password').value='';const r=await api('/auth/login','',{username:$('owner-name').value,password});owner=r.token;try{const m=await api('/network/merchants',owner);$('terminal-select').replaceChildren();for(const a of m.items)for(const t of a.terminals){const o=document.createElement('option');o.value=t.id;o.textContent=a.name+' · '+t.name;$('terminal-select').append(o);}selected=$('terminal-select').value;$('owner-login').hidden=true;$('owner-work').hidden=false;await loadCredential();}catch(e){owner='';$('owner-login').hidden=false;$('owner-work').hidden=true;throw e;}});};
function hideKey(){$('new-key').value='';$('new-key-box').hidden=true;}
$('hide-key').onclick=hideKey;$('terminal-select').onchange=()=>run(async()=>{hideKey();selected=$('terminal-select').value;await loadCredential();});
$('issue-key').onclick=()=>{if(credential&&!confirm('Заменить ключ? Старый перестанет работать.'))return;run(async()=>{hideKey();try{const r=await api('/network/terminals/'+selected+'/credential',owner,{expected_id:credential?.id||null});$('new-key').value=r.device_key;$('new-key-box').hidden=false;}finally{await loadCredential();}});};
$('revoke-key').onclick=()=>{if(!confirm('Отозвать ключ кассы?'))return;run(async()=>{hideKey();try{await api('/network/terminals/'+selected+'/credential/revoke',owner,{expected_id:credential.id});}finally{await loadCredential();}});};
$('owner-exit').onclick=()=>run(async()=>{try{await api('/auth/logout',owner,{});}finally{owner='';selected='';credential=null;hideKey();$('terminal-select').replaceChildren();$('owner-work').hidden=true;$('owner-login').hidden=false;}});
function renderDeviceHistory(){
  const list=$('payment-list'),query=$('history-search').value.trim().toLocaleLowerCase();
  const items=deviceHistory.filter(p=>!query||[p.description,p.id,states[p.status],deviceAmount(p)].some(
    value=>String(value??'').toLocaleLowerCase().replace(/\s/g,' ').includes(query)));
  list.replaceChildren();
  if(!items.length){
    const empty=document.createElement('p');empty.className='pos-empty';empty.setAttribute('role','status');
    empty.textContent=query&&deviceHistory.length?'Нет платежей по этому запросу.':'Здесь появятся платежи этой кассы.';
    list.append(empty);return;
  }
  for(const p of items){
    const b=document.createElement('button'),label=document.createElement('span'),status=document.createElement('small'),amount=document.createElement('strong');
    label.textContent=p.description;status.textContent=states[p.status]||p.status;
    status.dataset.paymentState=p.status;label.append(status);amount.textContent=deviceAmount(p);
    b.type='button';b.dataset.paymentId=p.id;b.setAttribute('aria-controls','payment-card');b.setAttribute('aria-current',String(current?.id===p.id));
    b.append(label,amount);b.onclick=()=>run(()=>loadPayment(p.id));list.append(b);
  }
}
async function history(){
  const key=device,r=await api('/device/payments',device);
  if(key!==device)return;
  deviceHistory=r.items;renderDeviceHistory();
}
$('history-search').addEventListener('input',renderDeviceHistory);
async function loadPayment(id,{quiet=false}={}){const before=current;const payment=await api('/device/payments/'+id,device);if(quiet&&(busy||!device||current!==before||menu.open||devPanel.open||resultWindow.open))return;current=payment;if(before?.id!==current.id)$('capture-amount').value='';
 $('payment-card').hidden=false;$('payment-amount').textContent=deviceAmount(current);
 const authNote=$('payment-authorization-note');authNote.hidden=current.card_authorization!==true;
 const captured=capturedMinor(current);
 authNote.textContent=current.card_authorization!==true?'':current.status==='pending'?'Авторизация карты. Ожидается подтверждение максимальной суммы.':
   current.status==='authorized'?(canCapture(current)?'Карта авторизована. Укажите итоговую сумму, не больше максимума.':
     'Списание недоступно. Проверьте статус резерва.'):
   current.status==='captured'&&captured&&BigInt(captured)<BigInt(current.amount_minor)?'Неиспользованный остаток резерва освобождён.':'';
 if(!authNote.textContent)authNote.hidden=true;$('payment-desc').textContent=current.description;$('payment-status').textContent=states[current.status]||current.status;$('payment-status').dataset.state=current.status;for(const b of $('payment-list').querySelectorAll('button'))b.setAttribute('aria-current',String(b.dataset.paymentId===current.id));$('payment-id').textContent=current.id;
 if(endings.has(current.status)&&(!quiet||before?.id!==current.id||before?.status!==current.status))result(current);
 else if(!quiet&&!endings.has(current.status))dismissResult();
 sync();
}
$('device-form').onsubmit=e=>{e.preventDefault();run(async()=>{const key=$('device-key').value.trim();$('device-key').value='';if(!/^vpos_[0-9a-f]{64}$/i.test(key))throw Error('Некорректный формат ключа кассы.');const r=await api('/device/info',key);device=key;terminalBank=r.bank||null;authorizationDefault=validMinor(r.authorization_amount_minor)?r.authorization_amount_minor:null;setInvoiceMode(false,{reset:true});currency=typeof r.currency==='string'&&r.currency.startsWith('SIM:')?r.currency.slice(4):currency;$('invoice-currency').textContent=currency;$('merchant-name').textContent=r.merchant;$('terminal-name').textContent=r.terminal;$('device-login').hidden=true;$('device-work').hidden=false;setService(false);menu.showModal();await history();});};
$('device-exit').onclick=()=>{if(busy||pending&&!confirm('Неизвестен результат запроса. При повторном подключении проверьте историю. Отключить?'))return;device='';current=null;pending=null;terminalBank=null;authorizationDefault=null;setInvoiceMode(false,{reset:true});$('capture-amount').value='';deviceHistory=[];dismissResult();$('device-work').hidden=true;$('device-login').hidden=false;$('payment-card').hidden=true;$('history-search').value='';$('payment-list').replaceChildren();$('invoice-form').reset();$('print-receipt').textContent='';$('print-receipt').hidden=true;sync();};
async function sendInvoice(){
  if(!pending||linkDown)return;
  const invoice=pending;let r;
  try{
    r=await api('/device/payments',device,invoice.body,invoice.key);
    if(typeof r.id!=='string'||!uuid.test(r.id)){const e=Error('Сервер не вернул номер счёта.');e.noResponse=true;throw e;}
  }catch(e){
    const uncertain=e.noResponse||e.code==='idempotency_conflict';
    if(!uncertain)pending=null;
    result(null,{amount_minor:invoice.body.amount_minor,uncertain,
      message:uncertain?'Сервер не подтвердил результат. Проверьте связь и повторите тот же запрос вручную.':'Счёт не создан. '+e.message});
    throw e;
  }
  pending=null;$('invoice-form').reset();setInvoiceMode(false,{reset:true});
  try{await loadPayment(r.id);}
  catch(e){result({id:r.id,amount_minor:invoice.body.amount_minor,description:invoice.body.description},
    {uncertain:true,message:'Счёт создан, но текущий статус пока неизвестен. Найдите его по ID в истории.'});throw e;}
  await history();
}
$('invoice-form').onsubmit=e=>{e.preventDefault();run(async()=>{
  if(pending||linkDown)return;
  const n=minor($('invoice-amount').value),description=$('invoice-desc').value.trim();
  if(!n||!description)throw Error('Проверьте сумму и назначение.');
  if(!crypto.randomUUID)throw Error('Требуется HTTPS или localhost.');
  pending={body:{amount_minor:n,description,...(invoiceAuthorization?{card_authorization:true}:{})},key:crypto.randomUUID()};
  await sendInvoice();
});};
$('invoice-retry').onclick=()=>run(sendInvoice);
$('payment-refresh').onclick=()=>run(()=>loadPayment(current.id));
$('history-refresh').onclick=()=>run(history);
for(const [id,act] of [['capture','capture'],['cancel-payment','cancel']])$(id).onclick=()=>{
  if(!current||linkDown||busy||$(id).disabled)return;
  const p=current,special=act==='capture'&&p.card_authorization===true;
  const n=special?minor($('capture-amount').value):null;
  if(act==='capture'&&(!canCapture(p)||special&&(!n||!validMinor(p.amount_minor)||BigInt(n)>BigInt(p.amount_minor))))return;
  if(!confirm(act==='capture'?(special?'Списать '+money(n)+'? Неиспользованная часть резерва освободится.':'Списать зарезервированные средства?'):'Отменить платёж?'))return;
  run(async()=>{
    let answer;
    try{
      answer=await api('/device/payments/'+p.id+'/'+act,device,special?{amount_minor:n}:{});
      if(!answer?.status||answer.id!==p.id){const e=Error('Не удалось подтвердить результат операции.');e.noResponse=true;throw e;}
    }catch(e){
      if(e.noResponse)result({...p,amount_minor:n||p.amount_minor,fee_minor:null},{uncertain:true,message:'Сервер не подтвердил результат. Проверьте статус счёта, прежде чем повторять действие.'});
      else result(null,{amount_minor:n||p.amount_minor,message:'Операция не выполнена. '+e.message});
      throw e;
    }
    try{await loadPayment(p.id);}
    catch(e){result({...p,status:answer.status,captured_amount_minor:answer.captured_amount_minor,changed_at:null},{onPrint:undefined,message:'Статус подтверждён сервером. Время операции пока недоступно.'});throw e;}
    await history();
  });
};
// Read-only polling: never retry a write when connectivity returns.
setInterval(async()=>{
  if(!device||busy||checking||document.hidden||$('device-panel').hidden||menu.open||devPanel.open||resultWindow.open)return;
  checking=true;
  try{
    if(linkDown)await request('/healthz',{method:'GET'});
    else if(current&&['pending','authorized'].includes(current.status))await loadPayment(current.id,{quiet:true});
  }catch{}finally{checking=false;}
},9000);
window.addEventListener('online',()=>{if(device&&linkDown&&!busy)request('/healthz',{method:'GET'}).catch(()=>{});});
let serviceLinks;
async function checkoutLink(id){
  if(!serviceLinks)serviceLinks=await api('/service-links','');
  const path = (serviceLinks.pay ? '/' : '/pay/') + encodeURIComponent(id);
  return new URL(path,serviceLinks.pay || serviceLinks.bank || location.origin).href;
}
const copyTimers=new Map();
async function copy(s,buttonId){
  try{await navigator.clipboard.writeText(s);}catch{
    const field=document.createElement('textarea');
    field.value=s;
    field.readOnly=true;
    field.className='pos-copy-helper';
    document.body.append(field);
    try{
      field.select();
      if(!document.execCommand('copy'))throw Error('Не удалось скопировать. Проверьте доступ к буферу обмена.');
    }finally{field.remove();}
  }
  message('Скопировано.');
  const button=$(buttonId);
  if(!button.dataset.copyLabel)button.dataset.copyLabel=button.textContent;
  button.textContent='Скопировано';
  clearTimeout(copyTimers.get(button));
  copyTimers.set(button,setTimeout(()=>{
    button.textContent=button.dataset.copyLabel;
    copyTimers.delete(button);
  },1400));
}
$('copy-key').onclick=()=>run(()=>copy($('new-key').value,'copy-key'));
$('copy-payment').onclick=()=>run(()=>copy(current.id,'copy-payment'));
$('copy-checkout-link').onclick=()=>run(async()=>copy(await checkoutLink(current.id),'copy-checkout-link'));
const printReceipt=()=>run(async()=>{
  if(current?.status!=='captured')return;
  const fresh=await api('/device/payments/'+current.id,device);
  if(!knownReceipt(fresh)){dismissResult();await loadPayment(fresh.id);throw Error('Платёж больше не оплачен.');}
  const el=$('print-receipt'),paper=window.VeloraReceipt?.buildPaper(fresh,receiptContext());
  if(!paper)throw Error('Не удалось подготовить чек для печати.');
  el.replaceChildren(paper);el.hidden=false;
  try{window.print();}finally{el.hidden=true;el.replaceChildren();}
});
$('receipt').onclick=printReceipt;
sync();
