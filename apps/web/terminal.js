'use strict';
const $=id=>document.getElementById(id);
let owner='',device='',credential=null,selected='',current=null,pending=null,busy=false;
const states={pending:'Ожидает подтверждения',authorized:'Средства в резерве',captured:'Оплачено',cancelled:'Отменён',expired:'Срок истёк',refunded:'Возвращён'};
const errors={unauthorized:'Ключ или сессия недействительны.',credential_changed:'Ключ уже изменён. Обновите состояние.',payment_unavailable:'Операция недоступна в текущем состоянии.',idempotency_conflict:'Ключ запроса уже использован для другой суммы.',rate_limited:'Слишком много запросов. Повторите позже.',payment_not_found:'Платёж не найден.',invalid_amount:'Некорректная сумма.'};
function message(s='',error=false){$('pos-message').textContent=s;$('pos-message').classList.toggle('error',error);}
async function api(path,token,body,idem){const h={};if(token)h.Authorization='Bearer '+token;if(body!==undefined)h['Content-Type']='application/json';if(idem)h['Idempotency-Key']=idem;const r=await fetch('/api/v1'+path,{method:body===undefined?'GET':'POST',headers:h,body:body===undefined?undefined:JSON.stringify(body),cache:'no-store',redirect:'error'});let j;try{j=await r.json()}catch{throw Error('Сервер недоступен.')}if(!r.ok){const e=Error(errors[j.error]||j.error||'Ошибка сервера');e.code=j.error;e.status=r.status;throw e;}return j;}
function money(n){let v=BigInt(n);return (v/100n).toLocaleString('ru-RU')+','+String(v%100n).padStart(2,'0')+' VLR';}
function minor(s){s=s.trim().replace(',','.');if(!/^\d{1,11}(\.\d{1,2})?$/.test(s))return null;const [a,b='']=s.split('.');const n=BigInt(a)*100n+BigInt(b.padEnd(2,'0'));return n>0n&&n<=1000000000000n?String(n):null;}
async function run(fn){if(busy)return;busy=true;message();document.querySelectorAll('button, input, select').forEach(b=>{b.dataset.wasDisabled=String(b.disabled);b.disabled=true;});try{await fn();}catch(e){message(e.message||'Ошибка соединения.',true);}finally{busy=false;document.querySelectorAll('button, input, select').forEach(b=>{if('wasDisabled'in b.dataset){b.disabled=b.dataset.wasDisabled==='true';delete b.dataset.wasDisabled;}});sync();}}
function sync(){$('issue-key').disabled=!owner||!selected||credential===undefined;$('revoke-key').disabled=!owner||!selected||!credential;$('capture').disabled=current?.status!=='authorized';$('cancel-payment').disabled=!['pending','authorized'].includes(current?.status);$('receipt').hidden=current?.status!=='captured';$('invoice-submit').disabled=!!pending;$('invoice-amount').disabled=!!pending;$('invoice-desc').disabled=!!pending;$('invoice-retry').hidden=!pending;$('invoice-key').hidden=!pending;$('invoice-key').textContent=pending?'Ключ повторного запроса: '+pending.key:'';}
function tab(which){if(busy)return;hideKey();const dp=$('device-panel'),op=$('owner-panel');const wasD=dp.hidden,wasO=op.hidden;dp.hidden=which!=='device';op.hidden=which!=='owner';if(which==='device'&&wasD){dp.classList.remove('panel-enter');void dp.offsetWidth;dp.classList.add('panel-enter');}if(which==='owner'&&wasO){op.classList.remove('panel-enter');void op.offsetWidth;op.classList.add('panel-enter');}$('device-tab').setAttribute('aria-pressed',String(which==='device'));$('owner-tab').setAttribute('aria-pressed',String(which==='owner'));message();}
$('device-tab').onclick=()=>tab('device');$('owner-tab').onclick=()=>tab('owner');
async function loadCredential(){credential=undefined;$('credential-state').textContent='Загрузка…';if(!selected){$('credential-state').textContent='Нет зарегистрированных терминалов.';return;}const r=await api('/network/terminals/'+selected+'/credential',owner);credential=r.credential;$('credential-state').textContent=credential?(credential.active?'Ключ активен до ':'Ключ истёк: ')+new Date(credential.expires_at).toLocaleString('ru-RU'):'Ключ ещё не выпущен.';}
$('owner-form').onsubmit=e=>{e.preventDefault();run(async()=>{const password=$('owner-password').value;$('owner-password').value='';const r=await api('/auth/login','',{username:$('owner-name').value,password});owner=r.token;try{const m=await api('/network/merchants',owner);$('terminal-select').replaceChildren();for(const a of m.items)for(const t of a.terminals){const o=document.createElement('option');o.value=t.id;o.textContent=a.name+' · '+t.name;$('terminal-select').append(o);}selected=$('terminal-select').value;$('owner-login').hidden=true;$('owner-work').hidden=false;await loadCredential();}catch(e){owner='';$('owner-login').hidden=false;$('owner-work').hidden=true;throw e;}});};
function hideKey(){$('new-key').value='';$('new-key-box').hidden=true;}
$('hide-key').onclick=hideKey;$('terminal-select').onchange=()=>run(async()=>{hideKey();selected=$('terminal-select').value;await loadCredential();});
$('issue-key').onclick=()=>{if(credential&&!confirm('Заменить ключ? Старый перестанет работать.'))return;run(async()=>{hideKey();try{const r=await api('/network/terminals/'+selected+'/credential',owner,{expected_id:credential?.id||null});$('new-key').value=r.device_key;$('new-key-box').hidden=false;}finally{await loadCredential();}});};
$('revoke-key').onclick=()=>{if(!confirm('Отозвать ключ кассы?'))return;run(async()=>{hideKey();try{await api('/network/terminals/'+selected+'/credential/revoke',owner,{expected_id:credential.id});}finally{await loadCredential();}});};
$('owner-exit').onclick=()=>run(async()=>{try{await api('/auth/logout',owner,{});}finally{owner='';selected='';credential=null;hideKey();$('terminal-select').replaceChildren();$('owner-work').hidden=true;$('owner-login').hidden=false;}});
async function history(){const r=await api('/device/payments',device);$('payment-list').replaceChildren();if(!r.items.length){$('payment-list').textContent='Платежей пока нет.';return;}for(const p of r.items){const b=document.createElement('button'),l=document.createElement('span'),sm=document.createElement('small'),v=document.createElement('strong');l.textContent=p.description;sm.textContent=states[p.status]||p.status;l.append(sm);v.textContent=money(p.amount_minor);b.append(l,v);b.onclick=()=>run(()=>loadPayment(p.id));$('payment-list').append(b);}}
async function loadPayment(id){current=await api('/device/payments/'+id,device);$('payment-card').hidden=false;$('payment-amount').textContent=money(current.amount_minor);$('payment-desc').textContent=current.description;$('payment-status').textContent=states[current.status]||current.status;$('payment-id').textContent=current.id;sync();}
$('device-form').onsubmit=e=>{e.preventDefault();run(async()=>{const key=$('device-key').value.trim();$('device-key').value='';if(!/^vpos_[0-9a-f]{64}$/i.test(key))throw Error('Некорректный формат ключа кассы.');const r=await api('/device/info',key);device=key;$('merchant-name').textContent=r.merchant;$('terminal-name').textContent=r.terminal;$('device-login').hidden=true;$('device-work').hidden=false;await history();});};
$('device-exit').onclick=()=>{if(busy||pending&&!confirm('Неизвестен результат запроса. При повторном подключении проверьте историю. Отключить?'))return;device='';current=null;pending=null;$('device-work').hidden=true;$('device-login').hidden=false;$('payment-card').hidden=true;$('payment-list').replaceChildren();$('invoice-form').reset();$('print-receipt').textContent='';$('print-receipt').hidden=true;sync();};
async function sendInvoice(){let r;try{r=await api('/device/payments',device,pending.body,pending.key);}catch(e){if([400,401,404,409].includes(e.status)&&e.code!=='idempotency_conflict')pending=null;throw e;}pending=null;$('invoice-form').reset();await loadPayment(r.id);await history();}
$('invoice-form').onsubmit=e=>{e.preventDefault();run(async()=>{if(pending)return;const n=minor($('invoice-amount').value),description=$('invoice-desc').value.trim();if(!n||!description)throw Error('Проверьте сумму и назначение.');if(!crypto.randomUUID)throw Error('Требуется HTTPS или localhost.');pending={body:{amount_minor:n,description},key:crypto.randomUUID()};await sendInvoice();});};
$('invoice-retry').onclick=()=>run(sendInvoice);$('payment-refresh').onclick=()=>run(()=>loadPayment(current.id));$('history-refresh').onclick=()=>run(history);
for(const [id,act] of [['capture','capture'],['cancel-payment','cancel']])$(id).onclick=()=>{if(!current||!confirm(act==='capture'?'Списать зарезервированные средства?':'Отменить платёж?'))return;run(async()=>{const p=current.id;await api('/device/payments/'+p+'/'+act,device,{});await loadPayment(p);await history();});};
let serviceLinks;
async function checkoutLink(id){
  if(!serviceLinks)serviceLinks=await api('/service-links','');
  return new URL('/pay/'+encodeURIComponent(id),serviceLinks.pay||location.origin).href;
}
async function copy(s){await navigator.clipboard.writeText(s);message('Скопировано.');}
$('copy-key').onclick=()=>run(()=>copy($('new-key').value));$('copy-payment').onclick=()=>run(()=>copy(current.id));$('copy-checkout-link').onclick=()=>run(async()=>copy(await checkoutLink(current.id)));
$('receipt').onclick=()=>run(async()=>{if(current?.status!=='captured')return;await loadPayment(current.id);if(current.status!=='captured')throw Error('Платёж больше не оплачен.');const el=$('print-receipt');el.textContent=['VELORA PAY','СИМУЛЯЦИЯ / НЕ НАСТОЯЩИЕ ДЕНЬГИ','НЕ ФИСКАЛЬНЫЙ ЧЕК','',$('merchant-name').textContent,$('terminal-name').textContent,current.description,money(current.amount_minor),'Статус: оплачено','ID: '+current.id,'Дата: '+new Date(current.changed_at).toISOString()].join('\n');el.hidden=false;try{window.print();}finally{el.hidden=true;el.textContent='';}});
sync();
(()=>{
  const pre=$('velora-preloader');
  const hidePre=()=>{if(pre&&!pre.classList.contains('is-done'))setTimeout(()=>pre.classList.add('is-done'),180);};
  if(document.readyState==='complete')hidePre();else window.addEventListener('load',hidePre,{once:true});
  setTimeout(hidePre,900);
  window.addEventListener('pageshow',()=>{document.body.classList.remove('page-leaving');if(pre)pre.classList.add('is-done');});
  document.addEventListener('pointerdown',e=>{
    const btn=e.target.closest('.primary,.soft,.pos-tabs button,.pos-list button');
    if(!btn||btn.disabled)return;
    const r=btn.getBoundingClientRect(),d=Math.max(r.width,r.height),s=document.createElement('span');
    s.className='v-ripple';s.style.width=s.style.height=d+'px';
    s.style.left=(e.clientX-r.left-d/2)+'px';s.style.top=(e.clientY-r.top-d/2)+'px';
    btn.appendChild(s);s.addEventListener('animationend',()=>s.remove(),{once:true});
  });
  document.addEventListener('click',e=>{
    const a=e.target.closest('a[href]');
    if(!a||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey||a.target==='_blank'||a.hasAttribute('download'))return;
    const href=a.getAttribute('href');
    if(!href||href.startsWith('#')||href.startsWith('/api/')||!href.startsWith('/'))return;
    e.preventDefault();document.body.classList.add('page-leaving');
    setTimeout(()=>{location.href=a.href;},190);
  });
})();
