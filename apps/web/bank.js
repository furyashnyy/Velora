'use strict';
const $=id=>document.getElementById(id); let token='',registering=false,account=null,pending=null,busy=false,epoch=0,quote=null,formation=null,historyItems=[];
let passwordless=false;
const checkoutSearch=new URLSearchParams(location.search);
const checkoutParam=checkoutSearch.get('checkout')||'';
const staticPayParam=checkoutSearch.get('fast-pay-link')||'';
const staticPayLink=/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(staticPayParam)?staticPayParam:'';
if(staticPayLink){try{sessionStorage.setItem('velora.pending_fast_pay_link',staticPayLink)}catch{}}
function pendingFastPayLink(){let id=staticPayLink;try{id=id||sessionStorage.getItem('velora.pending_fast_pay_link')||''}catch{}return uuid().test(id)?id:'';}

const directPaymentId=/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(checkoutParam)?checkoutParam:'';
const fastPayLaunch=location.pathname==='/mini/bank'&&checkoutSearch.get('fast')==='1';
if(directPaymentId){document.body?.classList.add('hosted-checkout');try{sessionStorage.setItem('velora.pending_checkout',directPaymentId)}catch{}}
function pendingCheckoutId(){let saved='';try{saved=sessionStorage.getItem('velora.pending_checkout')||''}catch{}const id=directPaymentId||saved;return uuid().test(id)?id:'';}
let currentAccountUsername='';
function setCurrentAccountUsername(value){currentAccountUsername=typeof value==='string'?value.trim():'';if(typeof syncCardHolders==='function')syncCardHolders();const avatar=$('profile-initial');if(avatar)avatar.textContent=[...currentAccountUsername].slice(0,2).join('').toLocaleUpperCase()||'—';}
function dateLabel(s){const d=new Date(s);return Number.isNaN(d.getTime())?s:new Intl.DateTimeFormat(window.VeloraI18n?window.VeloraI18n.locale():'ru-RU',{dateStyle:'medium',timeStyle:'short'}).format(d)}
const errors={currency_burn_disabled:'Сжигание валюты отключено в настройках сервера.',smtp_unavailable:'Сервис отправки почты временно недоступен. Повторите позже.',tariff_changed:'Тариф изменился. Обновите условия.',company_name_taken:'Название уже занято.',invalid_company_name:'Некорректное название компании.',unauthorized:'Неверные данные или сессия истекла.',invalid_credentials_format:'Имя: 3–32 латинских строчных символа, цифры или _. Пароль: от 12 символов.',username_unavailable:'Это имя недоступно.',starter_fund_exhausted:'Стартовый фонд исчерпан.',insufficient_funds:'Недостаточно средств.',insufficient_bank_reserves:'Недостаточно свободного резерва банка.',recipient_unavailable:'Карта или банк для зачисления недоступны. Проверьте номер и валюту, затем обновите перевод.',same_account:'Нельзя переводить на тот же счёт.',idempotency_conflict:'Ключ операции уже использован с другими данными.',rate_limited:'Слишком много попыток. Повторите через минуту.',busy:'Сервер занят. Повторите позже.',invalid_amount:'Некорректная сумма.',database_error:'Ошибка сервера. Проверьте историю перед новым переводом.',network_error:'Нет ответа сервера. Повторите тот же запрос.',account_not_found:'Счёт недоступен.',email_unavailable:'На этот email уже есть аккаунт.',account_frozen:'Аккаунт заморожен перед удалением. Отмените удаление, чтобы снова пользоваться банком.',confirmation_mismatch:'Фраза подтверждения введена неверно.',password_incorrect:'Неверный пароль.',mfa_required:'Введите код двухфакторной защиты.',mfa_invalid:'Код двухфакторной защиты не подошёл.',mfa_unavailable:'Двухфакторная защита временно недоступна.'};
function msg(id,text='',error=false){$(id).textContent=text;$(id).classList.toggle('error',error)}
async function api(path,method='GET',body,key){const h={};if(token&&token!=='cookie')h.Authorization='Bearer '+token;if(body)h['Content-Type']='application/json';if(key)h['Idempotency-Key']=key;const controller=new AbortController(),timeout=setTimeout(()=>controller.abort(),path.startsWith('/auth/email/')||path==='/security/step-up'?35000:15000);let r,data;try{r=await fetch('/api/v1'+path,{method,headers:h,body:body?JSON.stringify(body):undefined,cache:'no-store',credentials:MINI_BANK?'omit':'same-origin',signal:controller.signal,redirect:'error'});data=await r.json()}catch(e){const error=new Error(e.name==='AbortError'?'request_timeout':e instanceof SyntaxError?'database_error':'network_error');error.requestId=r?.headers?.get?.('x-request-id')||'';throw error}finally{clearTimeout(timeout)}if(!r.ok){const error=new Error(data.error||'database_error');error.status=r.status;error.requestId=r.headers?.get?.('x-request-id')||'';throw error}return data;}
function err(e){const message=errors[e.message]||(e.message==='request_timeout'?'Сервер не ответил вовремя.':'Операция не выполнена.');return message+(typeof e.requestId==='string'&&/^[a-f0-9-]{36}$/i.test(e.requestId)?' · ID: '+e.requestId:'')}
function money(v){const n=BigInt(v),a=n<0n?-n:n,en=!window.VeloraI18n||window.VeloraI18n.lang()==='en';return (n<0n?'−':'')+new Intl.NumberFormat(en?'en-US':'ru-RU').format(a/100n)+(en?'.':',')+String(a%100n).padStart(2,'0');}
function minor(s){s=s.trim().replace(',','.');if(!/^\d{1,11}(\.\d{1,2})?$/.test(s))return null;const [i,f='']=s.split('.');const n=BigInt(i)*100n+BigInt(f.padEnd(2,'0'));return n>0n&&n<=1000000000000n?String(n):null;}
const bankMotion=window.matchMedia('(prefers-reduced-motion: reduce)'),bankAnimations=new WeakMap();
function bankAnimate(el,keyframes,duration){
  bankAnimations.get(el)?.cancel();
  if(bankMotion.matches||typeof el.animate!=='function')return;
  const anim=el.animate(keyframes,{duration,easing:'cubic-bezier(.2,.7,.25,1)'});
  bankAnimations.set(el,anim);
  anim.onfinish=()=>{if(bankAnimations.get(el)===anim)bankAnimations.delete(el);};
}
function writeBalance(el,amount){
  const next=money(amount);
  if(el.textContent===next)return;
  const changed=el.dataset.minor!==undefined;
  el.textContent=next;el.dataset.minor=String(amount);
  if(changed&&!$('dashboard').hidden&&document.body.dataset.view==='overview')bankAnimate(el,[{opacity:.55,transform:'translateY(3px)'},{opacity:1,transform:'none'}],210);
}
function uuid(){return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;}
function show(view){closeHistoryReceipt();if(typeof mfaView==='function')mfaView(view);if(view==='account-deletion'&&typeof loadDeletion==='function')loadDeletion();if(typeof loadWorkspaceView==='function')loadWorkspaceView(view);if(view==='planning'&&typeof loadPlanning==='function')loadPlanning();if(view==='reports'&&typeof loadReports==='function')loadReports();if(typeof loadExtensionView==='function')loadExtensionView(view);if(typeof loadAtmView==='function')loadAtmView(view);if(view!=='sessions'&&typeof clearPasswordChange==='function')clearPasswordChange();if(view!=='telegram'&&$('mini-mfa'))$('mini-mfa').value='';if(view!=='api-keys'&&$('key-secret')){$('key-mfa').value='';$('key-secret').hidden=true;$('key-secret').textContent='';}if(typeof accessView==='function')accessView(view);document.querySelectorAll('#dashboard [data-panel]').forEach(panel=>{
  const active=panel.dataset.panel===view,wasHidden=panel.hidden;
  panel.hidden=!active;
  if(active&&wasHidden&&!$('dashboard').hidden&&!['cards','card-detail'].includes(view))bankAnimate(panel,[{opacity:.76,transform:'translateY(7px)'},{opacity:1,transform:'none'}],230);
  if(!active)bankAnimations.get(panel)?.cancel();
});if(typeof loadEngagementView==='function')loadEngagementView(view);if(typeof loadInvestmentsView==='function')loadInvestmentsView(view);if(typeof loadSupportView==='function')loadSupportView(view);if(typeof loadManagementView==='function')loadManagementView(view);if(typeof loadMonetaryView==='function')loadMonetaryView(view);if(typeof loadEconomyView==='function')loadEconomyView(view);if(typeof loadFxView==='function')loadFxView(view);if(typeof loadProductView==='function')loadProductView(view);if(typeof loadNetworkView==='function')loadNetworkView(view);if(typeof loadRegulationView==='function')loadRegulationView(view);}
function row(parent,title,sub,amount,positive=false,currency=null,onOpen=null){const div=document.createElement(onOpen?'button':'div');div.className='row';if(onOpen){div.type='button';div.classList.add('bank-receipt-row');div.setAttribute('aria-haspopup','dialog');div.onclick=()=>onOpen(div);}const icon=document.createElement('span');icon.className='row-symbol';icon.setAttribute('aria-hidden','true');icon.textContent=title==='Стартовый грант'?'+':title==='Исходящий перевод'?'↗':title==='Входящий перевод'?'↙':title.slice(0,1).toUpperCase();const a=document.createElement(onOpen?'span':'div');a.className='row-info';const b=document.createElement('span');b.textContent=title;const sm=document.createElement('small');sm.textContent=sub;a.append(b,sm);const c=document.createElement('strong');if(currency)withCurrency(c,amount,currency);else if(amount?.nodeType)c.append(amount);else c.textContent=amount;if(positive)c.className='positive';div.append(icon,a,c);parent.append(div);return div;}
function historyLabel(x){const n=BigInt(x.amount_minor);
 if(x.receipt_kind==='card_transfer')return n>0n?'Входящий перевод по карте':'Исходящий перевод по карте';
 if(x.receipt_kind==='fast_pay'||x.receipt_kind==='velora_pay'){
  if(x.type==='payment_hold')return 'Резерв оплаты';
  if(x.type==='payment_release')return 'Освобождение резерва';
  if(x.type==='payment_refund'||x.type==='payment_partial_return')return 'Возврат покупки';
  if(x.type==='payment_chargeback')return 'Возврат по спору';
  return x.receipt_kind==='fast_pay'?'Оплата через Fast Pay':'Оплата через Velora Pay';
 }
 return ({admin_balance_credit:'Административное пополнение',admin_balance_debit:'Административное списание',currency_burn:'Сжигание виртуальной валюты',insurance_premium:'Страховая премия',insurance_payout:'Страховая выплата',share_distribution:'Выплата по долям',money_request:'Оплата запроса',grant:'Стартовый грант',daily_grant:'Ежедневный грант',rtgs:'Банковский перевод',company_fee:'Регистрация компании',company_capital:'Взнос в капитал',company_contribution:'Пополнение компании',company_payment:'Выплата компании',bank_application_fee:'Сбор за заявку банка',bank_capital_hold:'Резерв капитала',bank_collateral_hold:'Резерв залога',fx_hold:'Резерв заявки',fx_release:'Освобождение резерва',fx_trade:'Обмен валют',savings_open:'Открытие вклада',savings_close:'Возврат вклада',savings_interest:'Проценты по вкладу',loan_issue:'Выдача кредита',loan_principal:'Погашение долга',loan_interest:'Проценты по кредиту',cashback:'Кешбэк',atm_withdraw:'Снятие в виртуальный кошелёк',atm_deposit:'Возврат из виртуального кошелька',share_primary:'Первичное размещение долей',share_secondary:'Сделка с долями',shop_purchase:'Покупка в магазине',job_pay:'Оплата задания',payment_hold:'Резерв оплаты',payment_release:'Освобождение резерва',payment_refund:'Возврат покупки',payment_partial_return:'Частичный возврат покупки',payment_chargeback:'Возврат по спору',payment_capture:'Оплата',merchant_fee:'Подключение продавца',terminal_fee:'Подключение кассы',card_issuance:'Выпуск карты',payment_fee:'Комиссия за оплату',payment_fee_reversal:'Возврат комиссии',share_listing_fee:'Комиссия за размещение долей',bank_capital_release:'Возврат капитала',bank_collateral_release:'Возврат залога'})[x.type]||(x.type==='transfer'?(n>0n?'Входящий перевод':'Исходящий перевод'):'Операция по счёту');}
function homeTransactionIcon(row,item,amount){
 const badge=row?.querySelector('.row-symbol');if(!badge)return;
 const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path');
 svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('fill','none');svg.setAttribute('stroke','currentColor');svg.setAttribute('stroke-width','1.8');svg.setAttribute('stroke-linecap','round');svg.setAttribute('stroke-linejoin','round');svg.setAttribute('aria-hidden','true');
 const grants=['grant','daily_grant','cashback','job_pay'];
 path.setAttribute('d',item.type==='currency_burn'?'M12 22c-4 0-7-2.8-7-6.4 0-2.6 1.5-4.6 3.5-6.6-.1 2.3 1.8 3.3 1.8 3.3C11.9 9.8 13 6.2 12 2c4.2 3.6 7 8 7 13.2 0 4-3 6.8-7 6.8zM12 22c-1.6 0-3-1-3-2.7 0-1.4 1.2-2.9 3-4.6 1.8 1.7 3 3.2 3 4.6 0 1.7-1.4 2.7-3 2.7z':grants.includes(item.type)?'M12 5v14M5 12h14':amount>0n?'M18 6 6 18m0-8v8h8':'M6 18 18 6m-8 0h8v8');
 svg.append(path);badge.replaceChildren(svg);badge.dataset.direction=item.type==='currency_burn'?'burn':amount>0n?'in':'out';
}
function syncHomeAvatar(name){
 const avatar=document.querySelector('.vx-profile-user .vx-avatar');
 if(!avatar)return;
 const initial=[...String(name||'').trim()][0];
 if(initial)avatar.dataset.initial=initial.toLocaleUpperCase();else delete avatar.dataset.initial;
}
function renderHistory(id,items,clearFilters){
 const el=$(id);el.replaceChildren();el.classList.remove('empty');
 if(!items.length){
  el.classList.add('empty');
  if(!clearFilters){el.textContent='Операций пока нет.';return;}
  const text=document.createElement('p'),clear=document.createElement('button');
  text.setAttribute('role','status');text.textContent='Нет операций по этому запросу.';
  clear.type='button';clear.className='text-btn';clear.textContent='Сбросить поиск и фильтры';clear.onclick=clearFilters;
  el.append(text,clear);return;
 }
 let group='';
 for(const x of items){const n=BigInt(x.amount_minor);
  const day=new Intl.DateTimeFormat(window.VeloraI18n?.locale()||'ru-RU',{dateStyle:'long'}).format(new Date(x.created_at));
  if(id==='history'&&day!==group){group=day;const heading=document.createElement('h3');heading.className='history-day';heading.textContent=day;el.append(heading);}
  const onOpen=(id==='recent'||id==='history')?trigger=>openHistoryReceipt(x,trigger):null;
  const entry=row(el,historyLabel(x),dateLabel(x.created_at),(n>0n?'+':'')+money(x.amount_minor),n>0n,x.currency||'SIM:VLR',onOpen);
  if(onOpen){
   entry.dataset.entryId=String(x.id||'');entry.dataset.entryAccount=String(x.account_id||'');
   homeTransactionIcon(entry,x,n);
  }
 }
}
const historyReceiptDialog=$('bank-history-receipt');
let openReceiptRequest=null,receiptSource=null;
function resetHistoryReceipt(keepSource=false){
 openReceiptRequest=null;if(!keepSource)receiptSource=null;
 $('bank-receipt-content').hidden=true;$('bank-receipt-retry').hidden=true;
 for(const id of ['bank-receipt-amount','bank-receipt-fields'])$(id).replaceChildren();
 msg('bank-receipt-status');
}
const bankReceiptSheet=window.VeloraHistorySheet?.create(historyReceiptDialog,{
 onClose:()=>resetHistoryReceipt(),
 restoreFocus:()=>[...document.querySelectorAll('#recent button.bank-receipt-row,#history button.bank-receipt-row')]
  .find(el=>!el.closest('[hidden]')&&el.dataset.entryId===receiptSource?.id&&el.dataset.entryAccount===receiptSource?.account_id)||
  document.querySelector('[data-panel="history"]:not([hidden]) #history-search,[data-panel="overview"]:not([hidden]) #search'),
 onToggle:open=>{if(MINI_BANK){try{const back=window.Telegram?.WebApp?.BackButton;if(open||navDepth>0)back?.show();else back?.hide();}catch{}}}
});
function closeHistoryReceipt(){
 if(!historyReceiptDialog?.open)return;
 if(bankReceiptSheet)bankReceiptSheet.close({skipHistory:true,immediate:true});
 else historyReceiptDialog.close();
 resetHistoryReceipt(!!bankReceiptSheet);
}
function receiptField(label,value){
 if(typeof value!=='string'||!value.trim())return;
 const dt=document.createElement('dt'),dd=document.createElement('dd');
 dt.textContent=label;dd.textContent=value;
 $('bank-receipt-fields').append(dt,dd);
}
function renderHistoryReceipt(item,data){
 const entry=data||item;
 const {kind,counterparty_username,merchant_name,card_last_four,comment}=data?.details||{};
 const n=BigInt(entry.amount_minor),type=entry.event_type||item.type;
 $('bank-history-receipt-title').textContent={
  card_transfer:n>0n?'Входящий перевод по карте':'Исходящий перевод по карте',
  velora_pay:'Velora Pay',fast_pay:'Fast Pay',currency_burn:'Сжигание виртуальной валюты'
 }[kind]||historyLabel(item);
 const label=(n>0n?'+':'')+money(entry.amount_minor),currency=entry.currency||item.currency;
 if(currency)withCurrency($('bank-receipt-amount'),label,currency);
 else $('bank-receipt-amount').textContent=label;
 $('bank-receipt-fields').replaceChildren();
 receiptField('Дата и время',dateLabel(entry.created_at));
 receiptField('Банк',entry.bank||item.bank);
 if(kind==='card_transfer'){
  receiptField(n>0n?'Отправитель':'Получатель',counterparty_username);
  if(/^\d{4}$/.test(card_last_four||''))receiptField(n>0n?'Карта зачисления':'Карта получателя','•••• '+card_last_four);
 }else if(kind==='velora_pay'||kind==='fast_pay'){
  receiptField('Магазин',merchant_name);
  receiptField('Описание',comment);
  if(['payment_hold','payment_release','payment_refund','payment_partial_return','payment_chargeback'].includes(type))receiptField('Операция',historyLabel({...item,type,receipt_kind:kind}));
  if(kind==='velora_pay'&&/^\d{4}$/.test(card_last_four||''))receiptField('Карта оплаты','•••• '+card_last_four);
 }
 $('bank-receipt-content').hidden=false;
}
async function loadHistoryReceipt(item){
 if(!uuid().test(item.id)||!uuid().test(item.account_id))return;
 $('bank-receipt-retry').hidden=true;
 msg('bank-receipt-status','Загружаем реквизиты…');
 const request=openReceiptRequest={},e=epoch;
 const current=()=>openReceiptRequest===request&&historyReceiptDialog.open&&epoch===e&&!historyReceiptDialog.hasAttribute('data-sheet-closing');
 try{
  const data=await api('/receipts/'+encodeURIComponent(item.id)+'/'+encodeURIComponent(item.account_id));
  if(!current())return;
  if(data.journal_id!==item.id||data.account_id!==item.account_id)throw Error('receipt_unavailable');
  renderHistoryReceipt(item,data);
  msg('bank-receipt-status');
 }catch{
  if(current()){
   msg('bank-receipt-status','Не удалось загрузить дополнительные детали.',true);
   $('bank-receipt-retry').hidden=false;
  }
 }
}
function openHistoryReceipt(item,trigger){
 if(!token||historyReceiptDialog.open)return;
 resetHistoryReceipt();receiptSource=item;
 renderHistoryReceipt(item);
 if(bankReceiptSheet)bankReceiptSheet.open(trigger);
 else historyReceiptDialog.showModal();
 void loadHistoryReceipt(item);
}
$('bank-receipt-close').onclick=()=>bankReceiptSheet?bankReceiptSheet.close():closeHistoryReceipt();
$('bank-receipt-retry').onclick=()=>{if(receiptSource)void loadHistoryReceipt(receiptSource);};
if(!bankReceiptSheet)historyReceiptDialog.addEventListener('close',()=>resetHistoryReceipt());
let historyFilter='all',historyCursor=null,historyMoreRequest=null,historyPaged=false;
const validHistoryCursor=x=>typeof x==='string'&&x.length>0&&x.length<=1100?x:null;
const historyKey=x=>JSON.stringify([x.id,x.account_id]);
function mergeHistory(first,second){
 const seen=new Set();
 return [...first,...second].filter(x=>{const key=historyKey(x);if(seen.has(key))return false;seen.add(key);return true;});
}
function syncHistoryMore(){
 const button=$('history-more');if(!button)return;
 button.hidden=!historyCursor;button.disabled=!!historyMoreRequest;
 $('history-more-hint').hidden=!historyCursor;
}
function resetHistoryPages(){
 historyCursor=null;historyMoreRequest=null;historyPaged=false;
 if($('history-more-status'))msg('history-more-status');
 syncHistoryMore();
}
function acceptHistoryFirst(page){
 const items=page.items,existing=new Set(historyItems.map(historyKey));
 if((historyPaged||historyMoreRequest)&&items.some(row=>existing.has(historyKey(row))))historyItems=mergeHistory(items,historyItems);
 else{
  historyItems=items;resetHistoryPages();
  historyCursor=validHistoryCursor(page.next_cursor);
 }
 syncHistoryMore();filterHistory();renderFullHistory();
}
async function loadOlderHistory(){
 if(!token||!historyCursor||historyMoreRequest)return;
 const cursor=historyCursor,request=historyMoreRequest={},session=epoch;
 const current=()=>session===epoch&&historyMoreRequest===request&&cursor===historyCursor;
 const button=$('history-more'),focused=document.activeElement===button;
 msg('history-more-status','Загружаем операции…');syncHistoryMore();
 try{
  const page=await api('/history?before='+encodeURIComponent(cursor));
  if(!current())return;
  const previous=new Set(historyItems.map(historyKey));
  const added=page.items.filter(x=>!previous.has(historyKey(x)));
  historyItems=mergeHistory(historyItems,added);
  const next=validHistoryCursor(page.next_cursor);
  historyCursor=next!==cursor?next:null;historyPaged=true;
  renderFullHistory();filterHistory();
  msg('history-more-status',historyCursor?'Загружено операций: '+added.length:'Вся история загружена.');
  if(focused&&!historyCursor){
   const lastVisible=$('history').querySelector('.bank-receipt-row:last-child');
   (lastVisible||$('history-search')).focus({preventScroll:true});
  }
 }catch(error){if(current())msg('history-more-status',err(error),true);}
 finally{if(historyMoreRequest===request){historyMoreRequest=null;syncHistoryMore();}}
}
$('history-more')?.addEventListener('click',loadOlderHistory);
function historyMatches(x,term){
 if(!term)return true;
 const label=historyLabel(x),currency=(x.currency||'SIM:VLR').replace('SIM:','');
 const key=value=>String(value??'').toLocaleLowerCase().replace(/ё/g,'е').replace(/\s+/g,' ').trim();
 const query=key(term),amount=money(x.amount_minor),compactAmount=value=>String(value).replace(/\s/g,'').replace(/−/g,'-');
 const matches=[label,window.VeloraI18n?.t(label),x.type,x.created_at,dateLabel(x.created_at),currency,amount+' '+currency];
 if(matches.some(value=>key(value).includes(query)))return true;
 if(!/^[+−-]?[\d\s,.]+$/.test(query))return false;
 const plain=compactAmount(amount).replace(/([.,])(?=\d{3}(?:[.,]|$))/g,'');
 const numeric=compactAmount(query);
 return plain.includes(numeric)||plain.replace('.',',').includes(numeric)||plain.replace(',','.').includes(numeric);
}
function setHistoryFilter(kind){
 historyFilter=kind;
 document.querySelectorAll('[data-history-filter]').forEach(x=>x.setAttribute('aria-pressed',String(x.dataset.historyFilter===kind)));
 renderFullHistory();
}
function renderFullHistory(){
 const input=$('history-search'),term=input.value.trim();
 const totals=new Map();
 for(const x of historyItems){const key=x.currency||'SIM:VLR',n=BigInt(x.amount_minor),v=totals.get(key)||[0n,0n];if(n>0n)v[0]+=n;else v[1]-=n;totals.set(key,v);}
 const summary=$('history-summary');summary.replaceChildren();
 for(const [currency,[incoming,outgoing]] of totals){
  const item=document.createElement('div');item.className='history-total';
  const name=document.createElement('small');name.textContent=currency.replace('SIM:','');
  const pair=document.createElement('div');pair.className='vh-totals-pair';
  for(const [label,amount,kind] of [['Поступления',incoming,'in'],['Расходы',outgoing,'out']]){
    const cell=document.createElement('div'),caption=document.createElement('small'),value=document.createElement('strong');
    caption.textContent=label;value.textContent=(kind==='in'?'+':'−')+money(amount);if(kind==='in')value.className='positive';
    cell.append(caption,value);pair.append(cell);
  }
  const meter=document.createElement('progress');meter.className='vh-flow-meter';meter.max=100;meter.value=incoming+outgoing===0n?0:Number(incoming*100n/(incoming+outgoing));meter.setAttribute('aria-label','Доля поступлений в обороте');
  if(incoming+outgoing===0n)meter.hidden=true;
  item.append(name,pair,meter);summary.append(item);
 }
 if(!summary.children.length){const empty=document.createElement('p');empty.className='muted';empty.textContent='Операций пока нет.';summary.append(empty);}
 const rows=historyItems.filter(x=>{const n=BigInt(x.amount_minor);return (historyFilter==='all'||(historyFilter==='in'?n>0n:n<0n))&&historyMatches(x,term);});
 renderHistory('history',rows,(term||historyFilter!=='all')&&(()=>{input.value='';setHistoryFilter('all');input.focus();}));
}
$('history-search').addEventListener('input',renderFullHistory);
document.querySelectorAll('[data-history-filter]').forEach(b=>b.addEventListener('click',()=>setHistoryFilter(b.dataset.historyFilter)));
let contactsEpoch=-1,contactsLoaded=0,contactsBusy=false;
function renderHomeContacts(contacts){
 for(const id of ['home-contacts','payment-contacts']){
  const box=$(id);box.replaceChildren();
  if(!contacts.length){const p=document.createElement('p');p.className='muted';p.textContent='Нет сохранённых получателей.';box.append(p);continue;}
  for(const c of contacts){const b=document.createElement('button');b.type='button';b.className='contact-shortcut';const avatar=document.createElement('span');avatar.className='contact-avatar';avatar.textContent=c.label.trim().slice(0,2).toUpperCase();const label=document.createElement('span');label.textContent=c.label;b.append(avatar,label);b.onclick=()=>{if(pending){msg('status','Сначала завершите текущий перевод.',true);return;}openLegacyContact();};box.append(b);}
 }
}
function openLegacyContact(){show('payments');$('recipient').value='';msg('transfer-message','Этот контакт сохранён по старому реквизиту. Введите его номер карты.');$('recipient').focus();}
async function loadHomeContacts(){
 if(!token||contactsBusy||(contactsEpoch===epoch&&Date.now()-contactsLoaded<30000))return;
 contactsBusy=true;const e=epoch;
 try{const data=await api('/planning');if(e===epoch){renderHomeContacts(data.contacts||[]);contactsEpoch=e;contactsLoaded=Date.now();}}catch{if(e===epoch)for(const id of ['home-contacts','payment-contacts']){const el=$(id);el.textContent='Не удалось загрузить получателей.';}}finally{contactsBusy=false;}
}
function filterSection(id,selector,root,emptyId){
 const input=$(id);const apply=()=>{
  const q=input.value.trim().toLocaleLowerCase(),items=[...document.querySelectorAll(root+' '+selector)];
  for(const el of items)el.hidden=!!q&&!el.textContent.toLocaleLowerCase().includes(q);
  if(emptyId)$(emptyId).hidden=!q||items.some(el=>!el.hidden);
 };
 input.addEventListener('input',apply);return apply;
}
filterSection('payments-search','.vpay-service','[data-panel="payments"]','payments-search-empty');
filterSection('catalog-search','.network-entry','[data-panel="catalog"]');
$('catalog-search').addEventListener('input',()=>{
 const groups=[...document.querySelectorAll('[data-panel="catalog"] .vs-group')];
 for(const group of groups)group.hidden=![...group.querySelectorAll('.vs-entry')].some(b=>!b.hidden);
 $('catalog-empty').hidden=groups.some(g=>!g.hidden);
});
const filterInbox=filterSection('inbox-search','.inbox-item','#inbox-items');
new MutationObserver(filterInbox).observe($('inbox-items'),{childList:true});


/* Home currency rail: only real accounts from the authenticated /me response. */
const homeRail=$('home-balance-rail'),homeDots=$('home-balance-dots');
let homeWallets=[],homeSelected=null,homeSignature='';
function homeCurrency(a){return (a.currency||'SIM:VLR').replace(/^SIM:/,'');}
const currencySigns=Object.freeze({
  VLR:{path:'M4 4l8 16 8-16M7 10h10',name:'Велора'},
  NVA:{path:'M6 20V4l12 16V4M6 16l12-8',name:'Назар'},
  ELN:{path:'M18 4H7v16h11M5 10h11M5 14h9',name:'Элион'}
});
// Codes are still the textual and accessible value. Only the drawn mark replaces them.
function currencyMark(raw){
  const code=String(raw||'').replace(/^SIM:/,'');
  if(!Object.hasOwn(currencySigns,code))return document.createTextNode(code);
  const spec=currencySigns[code];
  const label=document.createElement('span');label.className='currency-mark';label.title=spec.name+' · '+code;label.dataset.currencyCode=code;
  label.setAttribute('role','img');label.setAttribute('aria-label',label.title);
  const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('focusable','false');svg.setAttribute('aria-hidden','true');
  path.setAttribute('d',spec.path);svg.append(path);
  const text=document.createElement('span');text.className='sr-only';text.textContent=code;
  label.append(svg,text);return label;
}
function withCurrency(target,amount,code){target.replaceChildren(document.createTextNode(amount+' '),currencyMark(code));}

// Aggregate only like currencies; the actual payment source remains account.
function groupHomeAccounts(accounts,primary){
  const groups=new Map();
  for(const a of accounts||[]){
    const currency=a.currency||'SIM:VLR';
    if(!groups.has(currency))groups.set(currency,{currency,balance:0n,reserved:0n,accounts:[]});
    const group=groups.get(currency);group.balance+=BigInt(a.balance_minor);
    group.reserved+=BigInt(a.reserved_minor||'0')+BigInt(a.fx_reserved_minor||'0');group.accounts.push(a);
  }
  const first=primary?.currency||'SIM:VLR';
  return [...groups.values()].sort((a,b)=>a.currency===b.currency?0:a.currency===first?-1:b.currency===first?1:a.currency.localeCompare(b.currency));
}
function updateHomeDots(){
  const slides=[...homeRail.children];if(!slides.length||!homeWallets.length||!homeRail.clientWidth)return;
  const left=homeRail.getBoundingClientRect().left;
  const nearest=slides.reduce((best,s)=>Math.abs(s.getBoundingClientRect().left-left)<Math.abs(best.getBoundingClientRect().left-left)?s:best,slides[0]);
  homeSelected=nearest.dataset.currency||null;
  [...homeDots.children].forEach((b,i)=>{const on=slides[i]===nearest;b.classList.toggle('on',on);b.setAttribute('aria-pressed',String(on));});
}
function goHomeCurrency(index){
  if(!homeWallets.length)return;index=Math.max(0,Math.min(index,homeWallets.length-1));
  homeSelected=homeWallets[index].currency;
  homeRail.scrollTo({left:homeRail.children[index].offsetLeft-homeRail.children[0].offsetLeft,behavior:matchMedia('(prefers-reduced-motion: reduce)').matches?'auto':'smooth'});
}
homeRail.addEventListener('scroll',updateHomeDots,{passive:true});
homeRail.addEventListener('keydown',e=>{if(e.target!==homeRail||!homeWallets.length)return;const index=Math.max(0,homeWallets.findIndex(g=>g.currency===homeSelected));const next=({ArrowLeft:index-1,ArrowRight:index+1,Home:0,End:homeWallets.length-1})[e.key];if(next===undefined)return;e.preventDefault();goHomeCurrency(next);});
function renderHomeWallets(accounts,primary){
  const next=groupHomeAccounts(accounts,primary),key=next.map(g=>g.currency).join('|'),previous=homeSelected,rebuilt=key!==homeSignature;
  homeWallets=next;homeSignature=key;
  const first=homeRail.children[0],details=$('home-account-list');details.replaceChildren();
  if(rebuilt){
    [...homeRail.children].slice(1).forEach(n=>n.remove());homeDots.replaceChildren();
    for(const g of next.slice(1)){
      const slide=document.createElement('div');slide.className='vx-balance-slide';
      const label=document.createElement('p');label.className='vx-eyebrow';
      const amount=document.createElement('div');amount.className='vx-amount';
      amount.append(document.createElement('span'),document.createElement('i'));
      const reserve=document.createElement('p');reserve.className='vx-reserved';
      const action=document.createElement('button');action.type='button';action.className='vx-pill';action.textContent='Счета';action.addEventListener('click',()=>show('details'));
      slide.append(label,amount,reserve,action);homeRail.append(slide);
    }
    for(const [index,g] of next.entries()){
      const btn=document.createElement('button');btn.type='button';btn.setAttribute('aria-label',homeCurrency(g));btn.setAttribute('aria-pressed','false');btn.addEventListener('click',()=>goHomeCurrency(index));homeDots.append(btn);
    }
  }
  const amount=$('balance');
  if(!next.length){first.dataset.currency='';first.querySelector('.vx-eyebrow').textContent='Личный счёт';amount.textContent='—';delete amount.dataset.minor;$('home-primary-currency').textContent='';$('reserved-balance').hidden=true;$('reserved-balance').textContent='';homeDots.hidden=true;homeSelected=null;homeRail.scrollLeft=0;return;}
  for(const [index,g] of next.entries()){
    const slide=homeRail.children[index],value=slide.querySelector('.vx-amount span'),reserve=slide.querySelector('.vx-reserved');
    slide.dataset.currency=g.currency;slide.querySelector('.vx-eyebrow').textContent=g.accounts.length>1?'Все счета в валюте':'Личный счёт';
    writeBalance(value,g.balance);slide.querySelector('.vx-amount i').replaceChildren(currencyMark(g.currency));reserve.hidden=g.reserved===0n;if(g.reserved===0n)reserve.textContent='';else withCurrency(reserve,'В резерве '+money(g.reserved),g.currency);
    for(const a of g.accounts)row(details,homeCurrency(g)+' · '+a.bank,a.id,money(a.balance_minor),false,g.currency);
  }
  homeDots.hidden=next.length<2;
  if(rebuilt){const index=Math.max(0,next.findIndex(g=>g.currency===previous));homeSelected=next[index].currency;homeRail.scrollLeft=homeRail.children[index].offsetLeft-first.offsetLeft;[...homeDots.children].forEach((btn,i)=>{btn.classList.toggle('on',i===index);btn.setAttribute('aria-pressed',String(i===index));});}
  updateHomeDots();
}
function resetHomeWallets(){renderHomeWallets([],null);}

async function refresh(opts={}){
  const current=epoch, sk=$('home-loading'), er=$('home-error');
  if(sk&&!opts.quiet&&!$('recent').children.length)sk.hidden=false;
  if(er&&!opts.quiet)er.hidden=true;
  const active=()=>current===epoch&&!!token;
  let homeFailed=false;
  function failed(e,primary){
    if(!active())return;
    if(e.message==='unauthorized'){reset();msg('auth-error',err(e),true);return;}
    if(primary){homeFailed=true;if(er)er.hidden=false;}
    msg('status',err(e),true);
  }
  const task=(request,render,primary=false)=>Promise.resolve(request).then(value=>{if(active())render(value)}).catch(e=>failed(e,primary));
  const balance=task(opts.me||api('/me'),m=>{syncTransferAccounts(m.accounts);if(typeof syncPlanningAccounts==='function')syncPlanningAccounts(m.accounts);if(typeof syncReportAccounts==='function')syncReportAccounts(m.accounts);account=m.accounts.find(a=>a.bank==='velora'&&(!a.currency||a.currency==='SIM:VLR'))||m.accounts[0];renderHomeWallets(m.accounts,account);setCurrentAccountUsername(m.username);$('who').textContent=m.username;if($('home-who'))$('home-who').textContent=m.username;syncHomeAvatar(m.username);$('account-id').textContent=account?.id||'—';},true);
  const recent=task(api('/history'),acceptHistoryFirst,true).finally(()=>{if(active()){if(sk)sk.hidden=true;$('recent').setAttribute('aria-busy','false')}});
  const catalog=task(api('/catalog'),c=>{syncTransferBankNames(c.institutions);$('currencies').replaceChildren();c.currencies.forEach(x=>row($('currencies'),x.name,'Виртуальная валюта',currencyMark(x.code)));$('institutions').replaceChildren();c.institutions.forEach(x=>row($('institutions'),x.name,({central_bank:'Центральный банк',commercial_bank:'Коммерческий банк',treasury:'Казначейство'})[x.kind],currencyMark(x.currency)));});
  const companies=task(Promise.all([api('/companies'),api('/companies/quote')]),([co,q])=>{renderCompanies(co.items,q);if(typeof syncCompanies==='function')syncCompanies(co.items);});
  await Promise.all([balance,recent,catalog,companies]);
  if(active()){if(er)er.hidden=!homeFailed;if(typeof refreshInboxBadge==='function')refreshInboxBadge();}
}
function reset(){if($('home-qr-dialog')?.open)$('home-qr-dialog').close();closeHistoryReceipt();setCurrentAccountUsername('');resetHomeWallets();clearSession();configureSecurity(false);delete $('balance').dataset.minor;$('balance').textContent='—';$('who').textContent='';if($('home-who'))$('home-who').textContent='';syncHomeAvatar('');$('account-id').textContent='';msg('profile-copy-message');$('reserved-balance').hidden=true;for(const id of ['recent','history','currencies','institutions'])$(id).replaceChildren();if(typeof resetMfa==='function')resetMfa();if(typeof resetDeletion==='function')resetDeletion();if(typeof resetWorkspace==='function')resetWorkspace();if(typeof resetPlanning==='function')resetPlanning();if(typeof resetReports==='function')resetReports();if(typeof resetExtensions==='function')resetExtensions();if(typeof resetAtm==='function')resetAtm();if(typeof resetAccess==='function')resetAccess();if(typeof resetEngagement==='function')resetEngagement();if(typeof resetInvestments==='function')resetInvestments();if(typeof resetSupport==='function')resetSupport();if(typeof resetManagement==='function')resetManagement();if(typeof resetMonetary==='function')resetMonetary();if(typeof resetEconomy==='function')resetEconomy();if(typeof resetFx==='function')resetFx();if(typeof resetRegulation==='function')resetRegulation();if(typeof resetNetwork==='function')resetNetwork();if(typeof resetProducts==='function')resetProducts();epoch++;token='';account=null;pending=null;busy=false;quote=null;formation=null;historyItems=[];resetHistoryPages();contactsEpoch=-1;contactsLoaded=0;historyFilter='all';for(const id of ['home-contacts','payment-contacts','history-summary'])$(id).replaceChildren();for(const id of ['history-search','payments-search','catalog-search','inbox-search']){$(id).value='';$(id).dispatchEvent(new Event('input'));}document.querySelectorAll('[data-history-filter]').forEach(x=>x.setAttribute('aria-pressed',String(x.dataset.historyFilter==='all')));$('search').value='';$('company-form').reset();$('company-form').hidden=false;$('company-confirm').hidden=true;$('company-review').disabled=true;$('company-send').disabled=false;$('company-cancel').disabled=false;msg('company-message');$('dashboard').hidden=true;$('auth').hidden=MINI_BANK;$('password').value='';$('login-mfa').value='';$('transfer-form').reset();$('transfer-form').removeAttribute('aria-busy');for(const id of ['recipient','sum','transfer-source'])$(id).removeAttribute('aria-invalid');syncTransferAccounts([]);$('payment-confirm-bank').replaceChildren();for(const id of ['payment-confirm-amount','payment-confirm-recipient','payment-confirm-fee','summary'])$(id).textContent='';$('review').disabled=false;$('confirm-box').hidden=true;$('transfer-form').hidden=false;$('cancel').disabled=false;$('send').disabled=false;msg('transfer-message');msg('status');registering=false;if(typeof authOpen==='function'){authOpen('welcome');authApplyLang();}if(typeof afterLogout==='function')afterLogout();if(MINI_BANK)miniGate('Сессия банка завершена. Вернитесь в Velora для входа.');}
let authScreen='welcome',authEmail='',authPassword='',authLang='ru';try{authLang=localStorage.getItem('velora-lang')||'ru'}catch{}
if(!['en','ru'].includes(authLang))authLang='ru';
const AUTH_I18N={
  en:{hero_title:'One app for all your money',create_account:'Create account',log_in:'Log in',welcome_foot:'Velora is a financial simulation. No real money, cards or bank accounts.',create_title:'Create your Velora account',create_sub:"Enter your email. We'll send you a confirmation code there.",email:'Email',continue:'Continue',have_account:'Already have a Velora account?',password_title:'Create a password',password_sub:'At least 12 characters. This password protects your web account.',password:'Password',verify_title:'Check your email',verify_sub:'We sent a 6-digit code. Enter it to finish creating your account.',code:'Confirmation code',confirm:'Confirm',login_title:'Log in to Velora',login_sub:'Enter the email linked to your account.',forgot:'Forgot password?',mfa_title:'Two-factor check',mfa_sub:'Enter the code from your authenticator app or a recovery code.',forgot_title:'Reset your password',forgot_sub:"We'll email you a code to set a new password.",send_code:'Send code',reset_title:'Choose a new password',reset_code_sub:'Enter the 6-digit code from your email to continue.',reset_sub:'Choose a new password with at least 12 characters.',new_password:'New password',save_password:'Save password',dev_code:'Development code:',reset_done:'Password updated. Log in with the new password.',invalid_email:'Enter a valid email address.',password_short:'Password must be at least 12 characters.',code_invalid:'The code is invalid or expired.',email_taken:'This email already has an account. Log in instead.',bad_login:'Wrong email or password.',sent:'If the address exists, a code has been sent.',rate:'Too many attempts. Try again later.'},
  ru:{hero_title:'Одно приложение для всех денег',create_account:'Создать аккаунт',log_in:'Войти',welcome_foot:'Velora — финансовая симуляция. Никаких настоящих денег, карт и счетов.',create_title:'Создайте аккаунт Velora',create_sub:'Введите email. Мы отправим на него код подтверждения.',email:'Эл. почта',continue:'Продолжить',have_account:'Уже есть аккаунт Velora?',password_title:'Придумайте пароль',password_sub:'Минимум 12 символов. Пароль защищает веб-аккаунт.',password:'Пароль',verify_title:'Проверьте почту',verify_sub:'Мы отправили 6-значный код. Введите его, чтобы завершить регистрацию.',code:'Код подтверждения',confirm:'Подтвердить',login_title:'Вход в Velora',login_sub:'Введите email, привязанный к аккаунту.',forgot:'Забыли пароль?',mfa_title:'Двухфакторная проверка',mfa_sub:'Введите код из приложения-аутентификатора или резервный код.',forgot_title:'Сброс пароля',forgot_sub:'Мы отправим код для установки нового пароля.',send_code:'Отправить код',reset_title:'Новый пароль',reset_code_sub:'Введите шестизначный код из письма, чтобы продолжить.',reset_sub:'Придумайте новый пароль длиной не менее 12 символов.',new_password:'Новый пароль',save_password:'Сохранить пароль',dev_code:'Код для разработки:',reset_done:'Пароль обновлён. Войдите с новым паролем.',invalid_email:'Введите корректный email.',password_short:'Пароль должен быть не короче 12 символов.',code_invalid:'Код неверен или истёк.',email_taken:'На этот email уже есть аккаунт. Войдите.',bad_login:'Неверный email или пароль.',sent:'Если адрес существует, код отправлен.',rate:'Слишком много попыток. Повторите позже.'}
};
const authT=k=>AUTH_I18N[authLang][k]||AUTH_I18N.en[k]||k;
function authApplyLang(){
  if($('auth-lang'))$('auth-lang').textContent=authLang==='en'?'RU':'EN';
  document.documentElement.lang=authLang;
  document.querySelectorAll('#auth [data-i18n]').forEach(el=>{el.textContent=authT(el.dataset.i18n)});
}
function authError(text){msg('auth-error',text||'',!!text)}
let authWorking=false,registerPassword='',verifyResendAt=0,resetResendAt=0;

Object.assign(AUTH_I18N.en,{resend:'Resend code',sent_again:'A new code has been requested.'});
Object.assign(AUTH_I18N.ru,{resend:'Отправить код повторно',sent_again:'Запрошен новый код.'});
function clearAuthSecrets(){registerPassword='';authPassword='';verifyResendAt=0;resetResendAt=0;for(const id of ['password','login-password','login-mfa','email-code','reset-code','reset-password'])$(id).value='';}
function syncResend(){for(const [id,deadline] of [['verify-resend',verifyResendAt],['reset-resend',resetResendAt]]){const btn=$(id),left=Math.max(0,Math.ceil((deadline-Date.now())/1000));btn.disabled=authWorking||left>0||(id==='verify-resend'&&!registerPassword);const label=authT('resend')+(left?' · '+left+' s':'');if(btn.textContent!==label)btn.textContent=label;}}
setInterval(()=>{if(!$('auth').hidden&&['verify','reset'].includes(authScreen))syncResend();},1000);
function syncAuthControls(){syncResend();const screen=document.querySelector('#auth .rev-screen.is-active');if(!screen)return;const b=screen.querySelector('[data-auth-action="register-email"],[data-auth-action="login-email"]');if(b){const value=screen.querySelector('input[type=email]').value.trim();b.disabled=authWorking||!(/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(value));}}
function authBusy(v){authWorking=v;document.querySelectorAll('#auth button:not(#auth-lang)').forEach(b=>b.disabled=v);syncAuthControls();}
const AUTH_ORDER={welcome:0,login:1,'login-password':2,mfa:3,forgot:1,reset:2,'reset-password':3,register:1,'register-password':2,verify:3};
function authOpen(screen){

  if(screen!=='verify'){registerPassword='';verifyResendAt=0;$('email-code').value='';}
  if(!['reset','reset-password'].includes(screen))resetResendAt=0;
  if(screen==='welcome')clearAuthSecrets();
  if(!['login-password','mfa'].includes(screen))authPassword='';
  if(screen==='reset-password'&&!/^\d{6}$/.test($('reset-code').value))screen='reset';
  if(!['reset','reset-password'].includes(screen))$('reset-code').value='';
  if(screen!=='reset-password')$('reset-password').value='';
  $('auth').dataset.dir=(AUTH_ORDER[screen]||0)<(AUTH_ORDER[authScreen]||0)?'back':'forward';
  authScreen=screen;$('auth').dataset.screen=screen;
  document.querySelectorAll('#auth .rev-screen').forEach(x=>x.classList.toggle('is-active',x.dataset.screen===screen));
  authError('');
  if(document.activeElement?.closest('#auth'))document.activeElement.blur();
  $('auth').querySelector('.rev-shell').scrollTop=0;syncAuthControls();
}
const MINI_BANK=document.body.classList.contains('mini-bank');
function miniContext(){
  if(!MINI_BANK)return null;
  try{
    const tg=window.Telegram?.WebApp;
    const handoff=JSON.parse(sessionStorage.getItem('velora.mini.handoff')||'null');
    const init=tg?.initData||handoff?.init_data;
    const id=JSON.parse(new URLSearchParams(init||'').get('user')||'null')?.id;
    if(!init||!Number.isSafeInteger(id)||id<1)return null;
    const namespace=encodeURIComponent(String(id)),key='velora.mini.session.'+namespace;
    if(localStorage.getItem('velora.mini.signed-out.'+namespace)==='1')return null;
    return {init,id,namespace,key,mini:null};
  }catch{return null;}
}
const MINI_CONTEXT=miniContext();
const SESSION_KEY=MINI_BANK?'velora.mini.bank.'+(MINI_CONTEXT?.namespace||'invalid'):'velora.web.session';
async function miniRequest(path,body,method='POST'){
  if(!MINI_CONTEXT)throw Error('unauthorized');
  const controller=new AbortController(),timeout=setTimeout(()=>controller.abort(),15000);let r,data;try{r=await fetch('/api/v1/mini/'+path,{method,headers:{'Authorization':'Bearer '+MINI_CONTEXT.mini,...(method==='POST'?{'Content-Type':'application/json'}:{})},...(method==='POST'?{body:JSON.stringify(body||{})}:{}),credentials:'omit',cache:'no-store',redirect:'error',signal:controller.signal});data=await r.json();}catch(e){throw Error(e instanceof SyntaxError?'database_error':'network_error');}finally{clearTimeout(timeout);}
  if(!r.ok)throw Error(data.error||'database_error');return data;
}
function miniGate(message,proof=false){
  if(!MINI_BANK)return;
  $('auth').hidden=true;$('dashboard').hidden=true;
  $('mini-bank-gate').hidden=false;$('mini-bank-proof').hidden=!proof;
  $('mini-bank-message').textContent=message;
  if(proof)$('mini-bank-code').focus();
}
async function restoreMiniBank(code){
  if(!MINI_CONTEXT){miniGate('Откройте Velora из Telegram.');return false;}
  let cached='';try{const saved=JSON.parse(await window.VeloraMiniStore.read(MINI_CONTEXT.key)||'null');if(!saved||!/^vmini_[a-f0-9]{64}$/.test(saved.token)||!Number.isSafeInteger(saved.deadline)||saved.deadline<=Date.now())throw Error('unauthorized');MINI_CONTEXT.mini=saved.token;cached=await window.VeloraMiniStore.read(SESSION_KEY)||'';}catch{miniGate('Сессия Telegram истекла. Вернитесь в Velora для входа.');return false;}
  try{
    const data=await miniRequest('bank-session',{init_data:MINI_CONTEXT.init,bank_token:cached||null,code:code||null});
    if(!/^[a-f0-9]{64}$/.test(data.token))throw Error('database_error');
    await authEnter(data);
    if(!token||$('dashboard').hidden)return false;
    $('mini-bank-gate').hidden=true;
    return true;
  }catch(e){
    if(e.message==='mfa_required'||e.message==='mfa_invalid'){miniGate(e.message==='mfa_invalid'?'Неверный код двухфакторной защиты.':'Подтвердите вход кодом двухфакторной защиты.',true);return false;}
    if(e.message==='unauthorized'||e.message==='forbidden'){await clearSession();if(e.message==='unauthorized'&&MINI_CONTEXT){await window.VeloraMiniStore.clear(MINI_CONTEXT.key);location.replace('/mini');return false;}}
    miniGate(e.message==='network_error'?'Нет соединения с сервером. Вернитесь в Velora и повторите вход.':err(e));
    return false;
  }
}
if(MINI_BANK){
  const tg=window.Telegram?.WebApp;try{tg?.ready?.();tg?.expand?.();}catch{}
  $('mini-bank-proof').onsubmit=async e=>{e.preventDefault();const input=$('mini-bank-code'),value=input.value.trim();if(!value)return;input.value='';const submit=e.currentTarget.querySelector('button');submit.disabled=true;try{await restoreMiniBank(value)}finally{submit.disabled=false}};
}
async function saveSession(value){if(MINI_BANK)return window.VeloraMiniStore.put(SESSION_KEY,value);try{localStorage.removeItem(SESSION_KEY)}catch{}try{sessionStorage.removeItem(SESSION_KEY)}catch{}}
function clearSession(){if(MINI_BANK)return window.VeloraMiniStore.clear(SESSION_KEY);try{localStorage.removeItem(SESSION_KEY)}catch{}try{sessionStorage.removeItem(SESSION_KEY)}catch{}}
async function authEnter(data){
  token=data.token;
  let me=data.me;
  if(!MINI_BANK&&token!=='cookie'){
    try{await api('/auth/browser/session','POST',{});token='cookie';me=await api('/me');}
    catch(e){token='';clearSession();authError(err(e));return false;}
  }
  try{me=me||await api('/me');}catch(e){token='';clearSession();if(MINI_BANK)miniGate(err(e));else authError(err(e));return false;}
  setCurrentAccountUsername(me.username);
  configureSecurity(me.telegram_only===true,me.email_verified===true);
  if(!MINI_BANK)logoutPending(false);
  await saveSession(token);epoch++;clearAuthSecrets();
  $('auth').hidden=true;$('dashboard').hidden=false;
  $('recent').setAttribute('aria-busy','true');
  const checkoutId=pendingCheckoutId(),staticLink=pendingFastPayLink();
  const requested=checkoutId||staticLink||fastPayLaunch?'checkout':location.pathname==='/atm'?'atm':location.pathname==='/merchant'?'network':location.hash.slice(1);show(VIEW_TITLES[requested]?requested:'overview',{replace:true});
  await refresh({me});
  if(fastPayLaunch&&homeQrPhone()&&typeof showFastPayScanner==='function')showFastPayScanner();
  if(staticLink&&typeof openStaticFastPay==='function'){
    try{
      const id=await openStaticFastPay(staticLink);
      try{sessionStorage.removeItem('velora.pending_fast_pay_link');sessionStorage.removeItem('velora.pending_checkout')}catch{}
      const target=new URL(location.href);target.searchParams.delete('fast-pay-link');target.searchParams.set('checkout',id);history.replaceState(null,'',target);
      document.body.classList.add('hosted-checkout');$('payment-id').value=id;
      await lookupCheckout(id,{byNumber:!MINI_BANK,scanned:MINI_BANK});
    }catch(error){msg('checkout-message',error.status===404?'Платёжная ссылка недоступна.':err(error),true);}
  }else if(checkoutId&&typeof lookupCheckout==='function'){document.body.classList.add('hosted-checkout');try{sessionStorage.removeItem('velora.pending_checkout')}catch{}$('payment-id').value=checkoutId;await lookupCheckout(checkoutId,{byNumber:!fastPayLaunch,scanned:fastPayLaunch});}
  if(typeof openRequestFragment==='function')openRequestFragment();
}
let oidcPending=false;
const LOGOUT_PENDING='velora.web.logout-pending';
function logoutPending(value){try{if(value===undefined)return localStorage.getItem(LOGOUT_PENDING)==='1';if(value)localStorage.setItem(LOGOUT_PENDING,'1');else localStorage.removeItem(LOGOUT_PENDING);}catch{}return false;}
async function finishOidc(code){
  oidcPending=true;
  try{
    await api('/auth/telegram/finish','POST',{code:code||null});
  }catch(e){
    token='';
    if(['mfa_required','mfa_invalid'].includes(e.message)){authOpen('mfa');authError(err(e));return false;}
    oidcPending=false;history.replaceState(null,'','/bank');authOpen('welcome');
    authError(e.status===401?'Подтверждение Telegram недоступно или истекло. Начните вход снова в этой вкладке.':err(e));
    return false;
  }
  // The one-time grant was consumed. Subsequent reads use the bank cookie.
  oidcPending=false;token='cookie';logoutPending(false);history.replaceState(null,'','/bank');
  let me;
  try{
    try{me=await api('/me');}
    catch(e){if(!['network_error','request_timeout'].includes(e.message))throw e;me=await api('/me');}
  }catch(e){
    token='';authOpen('welcome');
    authError(e.status===401?'Браузер не сохранил сессию банка. Повторите вход в этой вкладке.':'Telegram подтвердил вход. Обновите страницу банка, чтобы загрузить счёт.');
    return false;
  }
  return authEnter({token:'cookie',me});
}
async function restoreSession(){
  if(MINI_BANK)return restoreMiniBank();
  if(logoutPending()){try{await api('/auth/browser/logout','POST',{});logoutPending(false);}catch{authError('Не удалось завершить предыдущий выход. Обновите страницу для повторной попытки.');return false;}}
  const oidc=new URLSearchParams(location.search).get('telegram');
  if(oidc==='ready')return finishOidc();
  if(oidc==='error'){history.replaceState(null,'','/bank');authOpen('welcome');authError('Не удалось подтвердить вход через Telegram. Повторите вход в той же вкладке банка.');return false;}
  let saved='';try{saved=localStorage.getItem(SESSION_KEY)||sessionStorage.getItem(SESSION_KEY)||''}catch{}
  token=saved||'cookie';
  let me;try{me=await api('/me')}catch(e){token='';if(e.message==='unauthorized')clearSession();else msg('auth-error',err(e),true);return false;}
  await authEnter({token:token,me});return !!token;
}
window.addEventListener('load',async()=>{
  try{await restoreSession()}finally{if(window.__veloraHidePreloader)window.__veloraHidePreloader();}
},{once:true});
function authShowDev(id){const p=$(id);if(p){p.hidden=true;p.textContent='';}}
document.querySelectorAll('#auth [data-auth-go]').forEach(b=>b.onclick=()=>authOpen(b.dataset.authGo));
document.querySelectorAll('#auth [data-auth-action]').forEach(b=>b.onclick=async()=>{
  if(authWorking)return;const action=b.dataset.authAction;authError('');
  if(action==='resend'||action==='resend-reset'){
    const verify=action==='resend';if((verify&&(!registerPassword||Date.now()<verifyResendAt))||(!verify&&Date.now()<resetResendAt))return;
    authBusy(true);try{if(verify){await api('/auth/email/register','POST',{email:authEmail,password:registerPassword});verifyResendAt=Date.now()+60000;$('email-code').value='';}else{await api('/auth/email/forgot','POST',{email:authEmail});resetResendAt=Date.now()+60000;$('reset-code').value='';}authError(authT('sent_again'));$('auth-error').classList.remove('error');}catch(e){authError(e.message==='rate_limited'?authT('rate'):err(e));}finally{authBusy(false);}return;
  }
  if(action==='register-email'){
    const email=$('email').value.trim().toLowerCase();
    if(!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)){authError(authT('invalid_email'));return;}
    authEmail=email;authOpen('register-password');return;
  }
  if(action==='login-email'){
    const value=$('login-email').value.trim().toLowerCase();
    if(!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(value)){authError(authT('invalid_email'));return;}
    authEmail=value;$('login-user-label').textContent=value;$('forgot-email').value=value;authOpen('login-password');return;
  }
  if(action==='forgot'){
    const email=$('forgot-email').value.trim().toLowerCase();
    if(!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)){authError(authT('invalid_email'));return;}
    authBusy(true);
    try{const d=await api('/auth/email/forgot','POST',{email});authEmail=email;resetResendAt=Date.now()+60000;authShowDev('reset-dev');$('reset-code').value='';authOpen('reset');authError(authT('sent'));}
    catch(e){authError(e.message==='rate_limited'?authT('rate'):err(e));}
    finally{authBusy(false);}
  }
});
$('home-retry').onclick=()=>refresh();
$('auth-lang').onclick=()=>{if(window.VeloraI18n){window.VeloraI18n.toggle();authLang=window.VeloraI18n.lang();}else{authLang=authLang==='en'?'ru':'en';localStorage.setItem('velora-lang',authLang);}authApplyLang();syncAuthControls();};
$('auth-form').addEventListener('input',syncAuthControls);
$('auth-form').onsubmit=async e=>{
  e.preventDefault();if(authWorking)return;authError('');
  if(['register','login','forgot'].includes(authScreen)){document.querySelector('#auth .rev-screen.is-active [data-auth-action]')?.click();return;}
  const screen=authScreen;
  try{
    if(screen==='register-password'){
      const p=$('password').value;
      if(p.length<12){authError(authT('password_short'));return;}
      authBusy(true);
      const d=await api('/auth/email/register','POST',{email:authEmail,password:p});
      registerPassword=p;verifyResendAt=Date.now()+60000;$('password').value='';authShowDev('verify-dev');$('email-code').value='';authOpen('verify');return;
    }
    if(screen==='verify'){
      const code=$('email-code').value.trim();
      if(!/^\d{6}$/.test(code)){authError(authT('code_invalid'));return;}
      authBusy(true);
      const d=await api('/auth/email/verify','POST',{email:authEmail,code});
      if(d.login_required===true){registerPassword='';authPassword='';$('login-password').value='';authOpen('login-password');authError(authLang==='en'?'Email verified. Sign in with your password.':'Почта подтверждена. Войдите с паролем.');return;}
      await authEnter(d);return;
    }
    if(screen==='login-password'){
      const p=$('login-password').value;
      if(!p){authError(authT('bad_login'));return;}
      oidcPending=false;authPassword=p;authBusy(true);
      const d=await api('/auth/email/login','POST',{email:authEmail,password:p});
      await authEnter(d);return;
    }
    if(screen==='mfa'){
      const code=$('login-mfa').value.trim();
      if(!code){authError(authT('code_invalid'));return;}
      authBusy(true);if(oidcPending){await finishOidc(code);return;}
      const d=await api('/auth/email/login','POST',{email:authEmail,password:authPassword,code});
      await authEnter(d);return;
    }
    if(screen==='reset'){
      const code=$('reset-code').value.trim();
      if(!/^\d{6}$/.test(code)){authError(authT('code_invalid'));return;}
      // Do not consume the code on a UI-only step. The reset endpoint verifies
      // and consumes it atomically with the password update.
      $('reset-password').value='';authOpen('reset-password');return;
    }
    if(screen==='reset-password'){
      const code=$('reset-code').value.trim(),p=$('reset-password').value;
      if(!/^\d{6}$/.test(code)){authError(authT('code_invalid'));return;}
      if(p.length<12){authError(authT('password_short'));return;}
      authBusy(true);
      await api('/auth/email/reset','POST',{email:authEmail,code,password:p});
      $('login-email').value=authEmail;authOpen('login');$('login-password').value='';
      authError(authT('reset_done'));$('auth-error').classList.remove('error');
      return;
    }
  }catch(err0){
    if(err0.message==='mfa_required'){authOpen('mfa');authError(errors.mfa_required);}
    else if(err0.message==='mfa_invalid'){authOpen('mfa');authError(errors.mfa_invalid);}
    else if(err0.message==='email_unavailable'){authOpen('register');authError(authT('email_taken'));}
    else if(err0.message==='rate_limited'){authError(authT('rate'));}
    else if(screen==='verify'&&['invalid_action','unauthorized','password_incorrect'].includes(err0.message)){authError(authT('code_invalid'));}
    else if(screen==='reset-password'&&['invalid_action','unauthorized','password_incorrect'].includes(err0.message)){$('reset-code').value='';authOpen('reset');authError(authT('code_invalid'));}
    else if(['invalid_action','unauthorized','password_incorrect'].includes(err0.message)){authError(authT('bad_login'));}
    else authError(err(err0));
  }finally{authBusy(false);}
};
if($('auth')){authApplyLang();authOpen('welcome');}

$('logout').onclick=async()=>{
 if(busy)return;
 if(MINI_BANK){
   busy=true;
   if(MINI_CONTEXT){try{localStorage.setItem('velora.mini.signed-out.'+MINI_CONTEXT.namespace,'1');sessionStorage.removeItem('velora.mini.handoff')}catch{}await window.VeloraMiniStore.clear(MINI_CONTEXT.key);await clearSession();}
   try{await miniRequest('logout',{});reset();location.replace('/mini?view=read');}
   catch{try{await api('/auth/logout','POST')}catch{}reset();miniGate('Локальный выход выполнен. Серверная сессия может действовать до истечения срока.');}
   return;
 }
 logoutPending(true);try{await api('/auth/browser/logout','POST',{});logoutPending(false);}catch{reset();msg('auth-error','Не удалось подтвердить выход. Обновите страницу после восстановления соединения.',true);return}reset()
};
$('refresh').onclick=async()=>{const btn=$('refresh');btn.classList.remove('is-spinning');void btn.offsetWidth;btn.classList.add('is-spinning');setTimeout(()=>btn.classList.remove('is-spinning'),650);await refresh();const active=document.querySelector('[data-panel]:not([hidden])');if(active&&typeof loadNetworkView==='function')await loadNetworkView(active.dataset.panel);};document.querySelectorAll('[data-view],[data-go]').forEach(b=>b.onclick=()=>show(b.dataset.view||b.dataset.go));function applyTheme(dark){document.body.classList.toggle('dark',dark);const value=$('profile-theme-value');if(value)value.textContent=dark?'Тёмная':'Светлая';try{localStorage.setItem('velora-theme',dark?'dark':'light')}catch{}}
(()=>{let saved='';try{saved=localStorage.getItem('velora-theme')||''}catch{}applyTheme(saved?saved==='dark':true);})();
$('theme').onclick=()=>{const t=$('theme');t.classList.remove('is-spinning');void t.offsetWidth;t.classList.add('is-spinning');setTimeout(()=>t.classList.remove('is-spinning'),650);applyTheme(!document.body.classList.contains('dark'));};
function syncLangUI(){const b=$('lang-toggle');if(b&&window.VeloraI18n){b.textContent=window.VeloraI18n.lang()==='en'?'RU':'EN';if($('home-lang'))$('home-lang').textContent=b.textContent;if($('profile-lang-value'))$('profile-lang-value').textContent=window.VeloraI18n.lang()==='en'?'English':'Русский';}}
syncLangUI();
if($('lang-toggle'))$('lang-toggle').onclick=()=>{if(!window.VeloraI18n)return;window.VeloraI18n.toggle();syncLangUI();if(typeof syncNav==='function')syncNav(currentView);if(token)refresh();};
$('profile-theme')?.addEventListener('click',()=>$('theme').click());
$('profile-lang')?.addEventListener('click',()=>$('lang-toggle').click());
$('home-theme')?.addEventListener('click',()=>$('theme').click());
$('home-lang')?.addEventListener('click',()=>$('lang-toggle').click());
document.addEventListener('velora:lang',()=>{syncLangUI();if(token){if(typeof syncNav==='function')syncNav(currentView);refresh();}});
$('copy-account').onclick=async()=>{if(!account)return;try{await navigator.clipboard.writeText(account.id);msg('profile-copy-message','Идентификатор скопирован.')}catch{msg('profile-copy-message','Скопируйте идентификатор вручную.',true)}};
let transferAccounts=[],transferBankNames=new Map();
function knownBankName(id){return transferBankNames.get(id)||'';}
function transferBankName(a){return a.bank_name||knownBankName(a.bank)||a.bank;}
function syncTransferBankNames(institutions){
 transferBankNames=new Map(institutions.filter(i=>i.kind==='commercial_bank'&&i.name).map(i=>[i.id,i.name]));
 for(const option of $('transfer-source').options){
  const account=transferAccounts.find(a=>a.id===option.value);
  if(account)option.textContent=transferBankName(account)+' · '+homeCurrency(account);
 }
}
function transferSourceBalance(){
 const a=transferAccounts.find(a=>a.id===$('transfer-source').value);
 const currency=a?homeCurrency(a):'VLR';
 $('transfer-currency').replaceChildren(currencyMark(currency));
 if(a)withCurrency($('payment-balance'),money(a.balance_minor),currency);else $('payment-balance').textContent='—';
}
function syncTransferAccounts(items){
 transferAccounts=items;
 const select=$('transfer-source'),old=select.value;
 select.replaceChildren(...items.map(a=>{const o=document.createElement('option');o.value=a.id;o.textContent=transferBankName(a)+' · '+homeCurrency(a);return o;}));
 if(items.some(a=>a.id===old))select.value=old;
 transferSourceBalance();
}
function chooseTransferSource(id){if(transferAccounts.some(a=>a.id===id)){$('transfer-source').value=id;transferSourceBalance();}}
const burnDestination='00000000000000001';
function burnMinor(raw){
 const s=raw.trim().replace(',','.');
 if(!/^\d{1,17}(\.\d{1,2})?$/.test(s))return null;
 const [i,f='']=s.split('.'),n=BigInt(i)*100n+BigInt(f.padEnd(2,'0'));
 return n>0n&&n<=9223372036854775807n?String(n):null;
}
function transferReviewMode(burn){
 $('payment-confirm-amount-label').textContent=burn?'Сумма перевода':'Получатель получит';
 $('payment-confirm-bank-field').hidden=burn;
 $('payment-confirm-note').textContent=burn?'Средства будут списаны без возврата. Запрос действителен 5 минут.':'Проверьте карту и банк. Запрос действителен 5 минут.';
}
function confirmTransferOption(){
 if(!pending||pending.burn)return;
 const option=pending.options.find(x=>x.quote_id===$('payment-confirm-bank').value);
 pending.body=option?{quote_id:option.quote_id}:null;
 $('send').disabled=!option;
 $('summary').textContent=option?money(pending.amount)+' '+pending.currency+' → '+option.bank_name+' · •••• '+pending.last:'Выберите банк зачисления.';
}
$('transfer-source').onchange=transferSourceBalance;
$('payment-confirm-bank').onchange=confirmTransferOption;
for(const id of ['recipient','sum','transfer-source'])$(id).addEventListener('input',()=>{
 if($(id).getAttribute('aria-invalid')!=='true')return;
 $(id).removeAttribute('aria-invalid');msg('transfer-message');
});
$('transfer-form').onsubmit=async e=>{
 e.preventDefault();if(!account||busy||pending)return;
 const input=$('recipient').value,number=input.replace(/[ -]/g,''),n=(number===burnDestination?burnMinor:minor)($('sum').value),from_id=$('transfer-source').value;
 const invalid=!n?['sum','Введите сумму перевода.']:!/^0[0-9]{16}$/.test(number)?['recipient','Введите 17 цифр номера виртуальной карты Velora.']:!from_id?['transfer-source','Выберите счёт для списания.']:null;
 if(invalid){const [field,message]=invalid;$(field).setAttribute('aria-invalid','true');msg('transfer-message',message,true);$(field).focus();return;}
 if(!globalThis.crypto?.randomUUID){msg('transfer-message','Для перевода требуется HTTPS или localhost.',true);return;}
 const ep=epoch;busy=true;$('review').disabled=true;$('transfer-form').setAttribute('aria-busy','true');msg('transfer-message','Проверяем карту…');
 try{
  const r=await api('/transfers/quote','POST',{from_id,card_number:number,amount_minor:n});
  if(ep!==epoch)return;
  if($('recipient').value!==input||(number===burnDestination?burnMinor:minor)($('sum').value)!==n||$('transfer-source').value!==from_id){msg('transfer-message','Реквизиты изменились. Проверьте ещё раз.',true);return;}
  const burn=r.kind==='currency_burn';
  if(burn!==(number===burnDestination)||(burn?!uuid().test(r.quote_id):!r.options?.length))throw Error('recipient_unavailable');
  transferReviewMode(burn);
  pending={options:r.options,input,amount:r.amount_minor,currency:r.currency.replace(/^SIM:/,''),last:r.last_four,key:crypto.randomUUID(),attempted:false,body:null,burn};
  if(burn){
    pending.body={quote_id:r.quote_id,confirm_burn:true};
    $('send').disabled=false;
    $('payment-confirm-bank').replaceChildren();
    $('summary').textContent=money(pending.amount)+' '+pending.currency+' · без возврата';
  }else{
    const choices=r.options.map(x=>new Option(x.bank_name,x.quote_id));
    if(choices.length>1)choices.unshift(new Option('Выберите банк зачисления','',true,true));
    $('payment-confirm-bank').replaceChildren(...choices);
    $('payment-confirm-bank').disabled=false;
    confirmTransferOption();
  }
  withCurrency($('payment-confirm-amount'),money(pending.amount),pending.currency);
  $('payment-confirm-recipient').textContent='•••• '+(burn?number.slice(-4):pending.last);
  withCurrency($('payment-confirm-fee'),money(r.fee_minor),pending.currency);
  const source=transferAccounts.find(a=>a.id===from_id);
  $('payment-confirm-source').textContent=source?transferBankName(source)+' · '+homeCurrency(source):pending.currency;
  $('recipient').value='';$('transfer-form').hidden=true;$('confirm-box').hidden=false;msg('transfer-message');$('payment-confirm-heading').focus();
 }catch(error){if(ep===epoch){msg('transfer-message',err(error),true);}}
 finally{if(ep===epoch){busy=false;$('review').disabled=false;$('transfer-form').removeAttribute('aria-busy');}}
};
$('cancel').onclick=()=>{if(busy||pending?.attempted)return;if(pending)$('recipient').value=pending.input;pending=null;transferReviewMode(false);$('confirm-box').hidden=true;$('transfer-form').hidden=false;$('payment-confirm-bank').replaceChildren();$('recipient').focus();};
$('send').onclick=async()=>{
 if(!pending?.body||busy)return;
 const ep=epoch,p=pending;busy=true;p.attempted=true;$('send').disabled=true;$('cancel').disabled=true;$('payment-confirm-bank').disabled=true;
 try{
  const r=await api('/transfers','POST',p.body,p.key);
  if(ep!==epoch)return;
  if(p.burn&&r.status!=='burned')throw Error('database_error');
  msg('transfer-message',p.burn?'Сожжено '+money(r.amount_minor)+' '+p.currency+' · всего '+money(r.total_burned_minor)+' '+p.currency+'.':'Перевод проведён.');pending=null;transferReviewMode(false);$('confirm-box').hidden=true;$('transfer-form').hidden=false;$('transfer-form').reset();$('payment-confirm-bank').replaceChildren();transferSourceBalance();await refresh();
 }catch(e){
  if(ep!==epoch)return;
  msg('transfer-message',err(e),true);
  if(['currency_burn_disabled','insufficient_funds','insufficient_bank_reserves','recipient_unavailable','invalid_amount','account_not_found','license_unavailable'].includes(e.message)){
   p.attempted=false;$('cancel').disabled=false;
  }else if(e.message==='unauthorized'){reset();msg('auth-error','Сессия истекла. Проверьте историю после входа.',true);}
  else msg('transfer-message',err(e)+' Повтор использует тот же запрос. Перед новым переводом проверьте историю.',true);
 }finally{if(ep===epoch){busy=false;$('send').disabled=!!pending&&!pending.body;if(!pending)$('cancel').disabled=false;}}
};

function filterHistory(){
 const input=$('search'),term=input.value.trim();
 renderHistory('recent',historyItems.filter(x=>historyMatches(x,term)).slice(0,term?8:3),
   term&&(()=>{input.value='';filterHistory();input.focus();}));
}
$('search').addEventListener('input',filterHistory);
function renderCompanies(items,q){quote=q;const el=$('company-list');el.replaceChildren();if(!items.length){el.textContent='У вас пока нет компаний.';}else items.forEach(x=>row(el,x.name,'Активна · отдельный капитал',money(x.balance_minor)+' VLR'));const t=$('tariff');t.replaceChildren();row(t,'Регистрационный сбор','Не возвращается',money(q.fee_minor)+' VLR');row(t,'Капитал','Остаётся на счёте компании',money(q.capital_minor)+' VLR');row(t,'Всего к оплате','Из личного счёта',money(q.total_minor)+' VLR');$('company-review').disabled=false;}
$('company-form').onsubmit=e=>{e.preventDefault();if(!quote||!account||busy)return;if(!globalThis.crypto?.randomUUID){msg('company-message','Требуется HTTPS или localhost.',true);return;}const name=$('company-name').value.trim();if(name.length<3){msg('company-message',errors.invalid_company_name,true);return;}if(BigInt(account.balance_minor)<BigInt(quote.total_minor)){msg('company-message','Недостаточно средств для учреждения. Требуется '+money(quote.total_minor)+' VLR.',true);return;}formation={body:{name,tariff_version:quote.version},key:crypto.randomUUID(),attempted:false};$('company-summary').textContent=name+' · сбор '+money(quote.fee_minor)+' VLR · капитал '+money(quote.capital_minor)+' VLR · всего '+money(quote.total_minor)+' VLR';$('company-form').hidden=true;$('company-confirm').hidden=false;msg('company-message');};
$('company-cancel').onclick=()=>{if(busy||formation?.attempted)return;formation=null;$('company-confirm').hidden=true;$('company-form').hidden=false;};
$('company-send').onclick=async()=>{if(!formation||busy)return;busy=true;formation.attempted=true;$('company-send').disabled=true;$('company-cancel').disabled=true;try{const r=await api('/companies','POST',formation.body,formation.key);formation=null;$('company-confirm').hidden=true;$('company-form').hidden=false;$('company-form').reset();msg('company-message','Компания учреждена. ID: '+r.id);await refresh();}catch(e){if(e.message==='unauthorized'){reset();msg('auth-error','Сессия истекла. Проверьте список компаний после входа.',true);}else if(['insufficient_funds','company_name_taken','invalid_company_name','tariff_changed','account_not_found'].includes(e.message)){formation=null;$('company-form').hidden=false;$('company-confirm').hidden=true;msg('company-message',err(e),true);await refresh();}else{msg('company-message',err(e)+' Повтор использует тот же ключ. Проверьте список компаний перед новой заявкой.',true);}}finally{busy=false;$('company-send').disabled=false;if(!formation)$('company-cancel').disabled=false;}};
(()=>{
  const pre=$('velora-preloader');
  let hideTimer=null;
  const hidePre=()=>{if(window.VeloraIntro){window.VeloraIntro.finish();return;}clearTimeout(hideTimer);hideTimer=setTimeout(()=>{if(pre&&!pre.classList.contains('is-done'))pre.classList.add('is-done')},120)};
  window.__veloraHidePreloader=hidePre;
  // The session bootstrap owns the end of the preloader; no fixed-time auto-hide.
  const vv=window.visualViewport;
  if(vv){let raf=0,last=0;const syncVV=()=>{if(raf)return;raf=requestAnimationFrame(()=>{raf=0;const h=Math.round(vv.height);if(h===last)return;last=h;document.documentElement.style.setProperty('--vvh',h+'px');const open=window.innerHeight-h>140;document.body.classList.toggle('kb-open',open);const active=document.querySelector('#auth .rev-screen.is-active input:focus');if(open&&active)active.scrollIntoView({block:'nearest',behavior:'auto'});});};syncVV();vv.addEventListener('resize',syncVV,{passive:true});}
  window.addEventListener('pageshow',e=>{document.body.classList.remove('page-leaving');if(e.persisted){if(window.VeloraIntro)window.VeloraIntro.finish();else if(pre)pre.classList.add('is-done');}});
  document.addEventListener('pointerdown',e=>{
    const btn=e.target.closest('.primary,.soft,.button,.nav,.product,.tabs button,.icon-btn,.avatar');
    if(!btn||btn.disabled||btn.closest('#dashboard'))return;
    const r=btn.getBoundingClientRect(),d=Math.max(r.width,r.height),s=document.createElement('span');
    s.className='v-ripple';s.style.width=s.style.height=d+'px';
    s.style.left=(e.clientX-r.left-d/2)+'px';s.style.top=(e.clientY-r.top-d/2)+'px';
    btn.appendChild(s);s.addEventListener('animationend',()=>s.remove(),{once:true});
  });
  document.addEventListener('click',e=>{
    const a=e.target.closest('a[href]');
    if(!a||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey||a.target==='_blank'||a.hasAttribute('download'))return;
    const href=a.getAttribute('href');
    if(!href||href.startsWith('#')||href.startsWith('/api/')||!href.startsWith('/')||a.closest('#dashboard'))return;
    e.preventDefault();document.body.classList.add('page-leaving');
    setTimeout(()=>{location.href=a.href;},190);
  });
})();

/* ---- Grouped navigation: primary sections with sub-tabs and a back button ---- */
const NAV_GROUPS=[
 {root:'overview',label:'Главная',items:[['overview','Обзор'],['details','Счета']]},
 {root:'payments',label:'Платежи',items:[['payments','Новый перевод'],['templates','Шаблоны'],['requests','Запросы'],['checkout','Оплата счёта'],['settlements','Межбанк']]},
 {root:'cards',label:'Карты',items:[['cards','Карты'],['catalog','Сервисы'],['retail','Вклады и кредиты']]},
 {root:'history',label:'История',items:[['history','Операции'],['reports','Аналитика'],['planning','Бюджеты']]},
 {root:'profile',label:'Настройки',items:[['profile','Аккаунт'],['telegram','Telegram'],['sessions','Безопасность'],['notifications','Уведомления'],['support','Поддержка'],['account-deletion','Удаление аккаунта']]},
 {root:'economy',label:'Экономика',items:[['economy','Обзор'],['fx','Валютная биржа'],['business','Компании'],['monetary','Центральные банки']]}
];
const VIEW_TITLES={
  overview:'Главная',economy:'Экономика',history:'История',reports:'Аналитика',planning:'Бюджеты',notifications:'Уведомления',
  payments:'Новый перевод',templates:'Шаблоны',requests:'Запросы денег',checkout:'Оплата счёта',atm:'Банкоматы',settlements:'Межбанк',network:'Платёжная сеть',
  catalog:'Сервисы',fx:'Валютная биржа',retail:'Вклады и кредиты',jobs:'Работа',details:'Реквизиты',
  cards:'Карты','card-new':'Новая карта','card-detail':'Карта','bank-applications':'Заявки на банк',
  business:'Бизнес',banks:'Банки',progression:'Развитие',management:'Управление',monetary:'Центральные банки',regulator:'Регулятор',distributions:'Выплаты',investments:'Инвестиции',
  profile:'Настройки',telegram:'Telegram',sessions:'Сессии','api-keys':'API-ключи',support:'Поддержка','account-deletion':'Удаление аккаунта'
};
const VIEW_GROUP={'card-new':'cards','card-detail':'cards',atm:'payments',network:'payments','api-keys':'profile',
 investments:'economy',jobs:'economy',banks:'economy',management:'economy','bank-applications':'economy',
 regulator:'economy',progression:'economy',distributions:'economy'};
function navGroup(view){const root=VIEW_GROUP[view];if(root)return NAV_GROUPS.find(g=>g.root===root);return NAV_GROUPS.find(g=>g.items.some(x=>x[0]===view))||NAV_GROUPS[0]}
function syncNav(view){
  if(!$('subnav')||!$('view-title'))return;
  const group=navGroup(view);
  $('view-title').textContent=VIEW_TITLES[view]||'Главная';
  $('group-label').textContent=group.label;
  const nav=$('subnav');
  if(nav.dataset.group!==group.root){
    nav.dataset.group=group.root;nav.replaceChildren();
    for(const [id,label] of group.items){
      const b=document.createElement('button');b.type='button';b.textContent=label;b.dataset.go=id;
      b.addEventListener('click',()=>show(id));nav.append(b);
    }
  }
  for(const b of nav.children){const on=b.dataset.go===view;b.classList.toggle('active',on);if(on)b.setAttribute('aria-current','page');else b.removeAttribute('aria-current');}
  /* back visibility follows real navigation history */
  document.querySelectorAll('.nav[data-view]').forEach(b=>{const on=b.dataset.view===group.root;b.classList.toggle('active',on);if(on)b.setAttribute('aria-current','page');else b.removeAttribute('aria-current');});
}
let currentView='overview',navDepth=0,cardListScroll=0,cardRailScroll=0;
function afterLogout(){try{sessionStorage.removeItem('velora.pending_checkout')}catch{}navDepth=0;currentView='overview';try{history.replaceState(null,'',location.pathname);}catch{}const b=$('back-button');if(b)b.hidden=true;}
$('back-button').onclick=()=>{
  if(navDepth>0){history.back();return;}
  const group=navGroup(currentView);
  show(group.root);
};
if(MINI_BANK){try{window.Telegram?.WebApp?.BackButton?.onClick(()=>{if(bankReceiptSheet?.isOpen())bankReceiptSheet.close();else $('back-button').click();});}catch{}}
const legacyShow=show;
show=function(view,opts){
  opts=opts||{};
  const previous=currentView;
  const enteringCard=previous==='cards'&&view==='card-detail';
  const leavingCard=previous==='card-detail'&&view==='cards';
  const tile=(enteringCard||leavingCard)&&document.querySelector('#card-list [data-card-id="'+CSS.escape(activeCardId||'')+'"]');
  const stage=$('card-detail-card');
  const tileVisual=tile&&tile.querySelector('.card-preview');
  const origin=enteringCard&&tileVisual&&tileVisual.getBoundingClientRect();
  if(enteringCard){
    cardListScroll=MINI_BANK?document.body.scrollTop:window.scrollY;
    cardRailScroll=$('card-list').scrollLeft;
  }
  if(leavingCard)bankAnimations.get(stage)?.cancel();
  if(previous==='card-detail'&&view!=='card-detail'&&typeof closeCardDetails==='function')closeCardDetails();
  if(previous==='checkout'&&view!=='checkout'&&typeof clearCheckoutCardInput==='function')clearCheckoutCardInput();
  document.body.dataset.view=view;
  legacyShow(view);syncNav(view);
  if(token&&view!==previous){
    if(MINI_BANK)document.body.scrollTop=leavingCard?cardListScroll:0;
    else if(leavingCard||!opts.fromHistory)window.scrollTo({top:leavingCard?cardListScroll:0,behavior:'instant'});
  }
  if(leavingCard){
    // The cached rail already contains the selected card. Don't translate its
    // clipped tile from the detail panel, which makes it appear to regenerate.
    $('card-list').scrollTo({left:cardRailScroll,behavior:'instant'});
    if(typeof updateCardPager==='function')updateCardPager();
  }
  if(origin){
    const target=stage;
    const dest=target.getBoundingClientRect();
    if(dest.width&&dest.height&&origin.width&&origin.height){
      const dx=origin.x-dest.x+(origin.width-dest.width)/2;
      const dy=origin.y-dest.y+(origin.height-dest.height)/2;
      bankAnimate(target,[{transform:'translate('+dx+'px,'+dy+'px) scale('+origin.width/dest.width+','+origin.height/dest.height+')'},{transform:'none'}],245);
    }
  }
  if(tileVisual)(enteringCard?$('card-detail-back'):tile).focus({preventScroll:true});
  if(opts.fromHistory){navDepth=Math.max(0,navDepth-1);}
  else if(opts.replace){if(history.state?.view!==view)history.replaceState({view},'','#'+view);}
  else if(view!==previous||!history.state){history.pushState({view},'','#'+view);navDepth+=1;}
  currentView=view;
  if(token&&(view!==previous||opts.replace))api('/diagnostics/page','POST',{page:view}).catch(()=>{});
  if(view==='overview'||view==='payments')loadHomeContacts();
  if(view==='overview')requestAnimationFrame(updateHomeDots);
  if(MINI_BANK){try{const backButton=window.Telegram?.WebApp?.BackButton;if(navDepth>0)backButton?.show();else backButton?.hide();}catch{}}
  const back=$('back-button');if(back)back.hidden=navDepth===0;
};
window.addEventListener('popstate',e=>{
  if(!token)return;
  const view=(e.state&&e.state.view)||location.hash.slice(1)||'overview';
  show(VIEW_TITLES[view]?view:'overview',{fromHistory:true});
});
(function compactPanels(){
  /* The transfer form is the main task: keep it first, then compact the secondary actions. */
  const pay=document.querySelector('[data-panel="payments"]');
  if(pay){
    const transfer=[...pay.children].find(x=>!x.classList.contains('vpay-screen')&&x.querySelector&&x.querySelector('#transfer-form'));
    if(transfer){transfer.classList.add('transfer-primary');const tools=pay.querySelector('.section-tools');if(tools)tools.after(transfer);else pay.prepend(transfer);}
  }
  for(const panel of document.querySelectorAll('[data-panel]')){
    let run=[];
    const flush=()=>{
      if(run.length<2){run=[];return;}
      const title=document.createElement('p');title.className='quick-title';title.textContent=panel.dataset.panel==='payments'?'Способы оплаты':panel.dataset.panel==='catalog'?'Финансовые продукты':'Другие разделы';
      const wrap=document.createElement('div');wrap.className='quick-grid';
      run[0].before(title,wrap);
      for(const el of run)wrap.append(el);
      run=[];
    };
    for(const el of [...panel.children]){
      if(el.classList&&el.classList.contains('network-entry'))run.push(el);else flush();
    }
    flush();
  }
})();

document.addEventListener('visibilitychange',()=>{if(document.hidden||!token)return;refresh({quiet:true}).catch(()=>{});});

/* ---- quiet auto-refresh: manual "Обновить" text buttons are gone ---- */
(function quietRefresh(){
  const drop=()=>{for(const b of document.querySelectorAll('.text-btn'))if(b.textContent.trim()==='Обновить')b.remove();};
  window.addEventListener('load',drop);
  setInterval(async()=>{
    if(!token||document.hidden)return;
    const el=document.activeElement;
    if(el&&['INPUT','TEXTAREA','SELECT'].includes(el.tagName))return;
    try{await refresh();}catch{}
    if(typeof loadProductView==='function')await loadProductView(currentView);
    else if(typeof loadNetworkView==='function')await loadNetworkView(currentView);
    if(typeof refreshInboxBadge==='function')refreshInboxBadge();
  },45000);
})();

/* ---- Account deletion: seven-day frozen hold with cancel ---- */
function resetDeletion(){
  if($('deletion-form'))$('deletion-form').reset();
  if($('deletion-message'))msg('deletion-message');
  if($('deletion-mfa-label'))$('deletion-mfa-label').hidden=true;
  if($('deletion-cancel'))$('deletion-cancel').hidden=true;
  if($('deletion-state'))$('deletion-state').replaceChildren();
}
async function loadDeletion(){
  if(!token)return;
  const box=$('deletion-state');if(!box)return;
  try{
    const [state,mfa]=await Promise.all([api('/account/deletion'),api('/security/mfa')]);
    box.replaceChildren();
    const line=document.createElement('p');
    if(state.pending){
      line.className='deletion-hold';
      line.textContent='Аккаунт заморожен. Удаление запланировано на '+(state.due_at?dateLabel(state.due_at):'через 7 дней')+'. До этого момента его можно отменить.';
    }else{
      line.className='muted';
      line.textContent='Заявка на удаление не создана. Аккаунт активен.';
    }
    box.append(line);
    $('deletion-form').hidden=!!state.pending;
    $('deletion-cancel').hidden=!state.pending;
    const enabled=!!mfa.enabled;
    $('deletion-mfa-label').hidden=!enabled;
    $('deletion-mfa').required=enabled;
  }catch(error){msg('deletion-message',err(error),true)}
}
if($('deletion-form'))$('deletion-form').onsubmit=async e=>{
  e.preventDefault();
  if(busy||!token)return;
  const password=$('deletion-password').value,confirmation=$('deletion-confirm').value,code=$('deletion-mfa').value.trim();
  if(passwordless?!/^\d{6}$/.test(password):password.length<12){msg('deletion-message',passwordless?'Введите код из письма.':'Введите пароль веб-банка.',true);return;}
  const phrase='я согласен с удалением моего аккаунта';
  if(confirmation.trim().toLowerCase().replace(/\s+/g,' ')!==phrase){msg('deletion-message','Введите фразу подтверждения без ошибок.',true);return;}
  busy=true;$('deletion-submit').disabled=true;
  try{
    await api('/account/deletion','POST',{password,confirmation,code:code||undefined});
    $('deletion-form').reset();$('deletion-mfa').value='';
    msg('deletion-message','Аккаунт заморожен на 7 дней. Удаление можно отменить до истечения срока.');
    await loadDeletion();
  }catch(error){
    if(error.message==='mfa_required'||error.message==='mfa_invalid'){$('deletion-mfa-label').hidden=false;$('deletion-mfa').required=true;}
    msg('deletion-message',err(error),true);
  }finally{busy=false;$('deletion-submit').disabled=false;}
};
if($('deletion-cancel'))$('deletion-cancel').onclick=async()=>{
  if(busy||!token)return;busy=true;$('deletion-cancel').disabled=true;
  try{
    await api('/account/deletion/cancel','POST');
    msg('deletion-message','Удаление отменено. Аккаунт снова активен.');
    await loadDeletion();await refresh();
  }catch(error){msg('deletion-message',err(error),true);}
  finally{busy=false;$('deletion-cancel').disabled=false;}
};

function configureSecurity(mode,verified=false){
 const changed=passwordless!==mode;
 passwordless=mode;
 if(changed&&typeof clearPasswordChange==='function')clearPasswordChange();
 const fields=[['mfa-change-password','Текущий пароль'],['deletion-password','Пароль веб-банка'],['mini-password','Подтвердите пароль веб-банка']];
 for(const [id,label] of fields){const input=$(id),title=$(id+'-label');if(!input||!title)continue;const changed=(input.type==='text')!==mode;input.type=mode?'text':'password';input.autocomplete=mode?'one-time-code':'current-password';input.inputMode=mode?'numeric':'text';input.maxLength=mode?6:128;if(changed)input.value='';title.textContent=mode?'Код из письма':label;}
 document.querySelectorAll('[data-step-up]').forEach(b=>b.hidden=!mode);
 if($('password-change-form'))$('password-change-form').hidden=mode;
 if($('passwordless-note'))$('passwordless-note').hidden=!mode;
 if(typeof configurePasswordSetup==='function')configurePasswordSetup(mode,verified);
 if($('password-change-hint'))$('password-change-hint').hidden=mode;
 if(mode){$('mini-disable').hidden=true;$('telegram-unlink').hidden=true;}
}
document.querySelectorAll('[data-step-up]').forEach(b=>b.addEventListener('click',async()=>{
 if(!passwordless||!token)return;
 const e=epoch,purpose=b.dataset.stepUp,msgId=purpose.startsWith('mfa')?'mfa-message':purpose==='delete'?'deletion-message':'mini-settings-message';
 b.disabled=true;try{await api('/security/step-up','POST',{purpose});if(e===epoch)msg(msgId,'Код отправлен на подтверждённую почту. Действует 10 минут.');}
 catch(error){if(e===epoch)msg(msgId,err(error),true);}finally{b.disabled=false;}
}));

document.addEventListener('visibilitychange',()=>document.body.classList.toggle('app-background',document.hidden));

// A visual scrollbar only: the page keeps its native scroll container and input.
function installBankScrollIndicator(){
  const body=document.body,dashboard=$('dashboard'),mini=body.classList.contains('mini-bank');
  const desktop=matchMedia('(hover:hover) and (pointer:fine)');
  const port=mini?body:document.scrollingElement;
  if(!dashboard||!port||typeof ResizeObserver!=='function')return;
  const ns='http://www.w3.org/2000/svg',indicator=document.createElementNS(ns,'svg');
  const thumb=document.createElementNS(ns,'rect');
  indicator.classList.add('bank-scroll-indicator');
  indicator.setAttribute('aria-hidden','true');
  indicator.setAttribute('focusable','false');
  thumb.setAttribute('width','2');thumb.setAttribute('rx','1');thumb.setAttribute('visibility','hidden');
  indicator.append(thumb);body.append(indicator);
  let frame=0;
  function queue(){if(desktop.matches&&!frame)frame=requestAnimationFrame(draw);}
  function draw(){
    frame=0;
    const track=indicator.clientHeight,view=port.clientHeight,maximum=port.scrollHeight-view;
    if(!desktop.matches||dashboard.hidden||track<=0||maximum<1){
      thumb.setAttribute('visibility','hidden');return;
    }
    const height=Math.min(track,Math.max(18,track*view/(view+maximum)));
    const scroll=Math.max(0,Math.min(maximum,port.scrollTop));
    indicator.setAttribute('viewBox','0 0 2 '+track);
    thumb.setAttribute('height',String(height));
    thumb.setAttribute('y',String((track-height)*scroll/maximum));
    thumb.setAttribute('visibility','visible');
  }
  (mini?body:window).addEventListener('scroll',queue,{passive:true});
  window.addEventListener('resize',queue,{passive:true});
  desktop.addEventListener?.('change',queue);
  const layout=new ResizeObserver(queue);
  layout.observe(dashboard);layout.observe(port);
  new MutationObserver(queue).observe(dashboard,{attributes:true,attributeFilter:['hidden']});
  body.classList.add('bank-scroll-ready');queue();
}
installBankScrollIndicator();

function homeQrPhone(){
  const ua=navigator.userAgent;
  const phone=/iPhone|iPod/i.test(ua)||(/Android/i.test(ua)&&(navigator.userAgentData?.mobile??/Mobile/i.test(ua)));
  if(!phone)return false;
  if(!MINI_BANK)return true;
  const platform=window.Telegram?.WebApp?.platform;
  return ['android','android_x','ios','weba','webk','web'].includes(platform);
}
(function homeQrScanner(){
  const opener=$('home-fast-pay'),dialog=$('home-qr-dialog');
  if(!opener||!dialog||!homeQrPhone())return;
  opener.hidden=false;
  const file=$('home-qr-photo'),status=$('home-qr-status'),review=$('home-qr-review');
  const feedback=$('home-qr-feedback'),fallback=$('home-qr-fallback');
  const command=$('home-qr-command'),commandRoute=$('home-qr-command-route'),copy=$('home-qr-handoff');
  let serial=0,order='',nativeClose=null,photoRequest=null;
  const active=(n,e)=>!!token&&serial===n&&epoch===e&&!opener.closest('[data-panel]').hidden;
  function report(message='',manual=false){
    status.textContent=message;
    feedback.hidden=!message;
    fallback.hidden=!manual;
  }
  function stopWatchingNative(){
    if(!nativeClose)return;
    const {bridge,handler}=nativeClose;nativeClose=null;
    bridge.offEvent?.('scanQrPopupClosed',handler);
  }
  function clearReview(){
    order='';review.hidden=true;commandRoute.hidden=true;copy.hidden=true;
    const chat=$('home-qr-chat');chat.hidden=true;chat.removeAttribute('href');
    command.hidden=true;command.textContent='';
    $('home-qr-instructions').hidden=true;$('home-qr-copy-status').textContent='';
    $('home-qr-merchant').textContent='';$('home-qr-amount').textContent='';
  }
  async function openScanned(qr,n,e){
    if(!active(n,e))return;
    if(!qr){await openOrder(null,n,e);return;}
    if(!qr.staticLink){await openOrder(qr.id,n,e);return;}
    report('Проверяем платёжную ссылку…');
    try{const id=await openStaticFastPay(qr.id);if(active(n,e))await openOrder(id,n,e);}
    catch(error){if(active(n,e))report(error.status===404?'Платёжная ссылка недоступна.':err(error),true);}
  }
  async function openOrder(id,n,e){
    if(!active(n,e))return;
    if(!id){report('Это не QR Velora Fast Pay. Попробуйте ещё раз.',true);return;}
    if(MINI_BANK){
      report();show('checkout');$('payment-id').value=id;
      await lookupCheckout(id,{scanned:true});
      return;
    }
    report('Проверяем счёт…');
    try{
      const p=await api('/network/payments/'+id);
      if(!active(n,e))return;
      if(p.id!==id||p.status!=='pending'){report('Счёт недоступен для оплаты.',true);return;}
      if(!p.fast_pay){report('Fast Pay для этого счёта недоступен.',true);return;}
      order=id;$('home-qr-merchant').textContent=p.merchant;
      $('home-qr-amount').textContent=checkoutDisplayAmount(p);
      const chat=$('home-qr-chat');
      if(typeof p.fast_pay_chat==='string'){
        const link=new URL(p.fast_pay_chat,location.origin);
        if(link.origin==='https://t.me'&&!link.username&&!link.password&&!link.hash&&
           /^\/[A-Za-z0-9_]{5,32}$/.test(link.pathname)&&link.search==='?start=pay_'+id){
          chat.href=link.href;chat.hidden=false;
        }
      }
      commandRoute.hidden=!chat.hidden;
      review.hidden=false;report();
      dialog.showModal();
      $('home-qr-merchant').focus({preventScroll:true});
    }catch(error){if(active(n,e))report(err(error),true);}
  }
  function capture(){
    if(!token||dialog.open)return;
    stopWatchingNative();clearReview();report();
    const n=++serial,e=epoch,tg=window.Telegram?.WebApp;
    if(MINI_BANK){
      if(tg?.isVersionAtLeast?.('6.4')&&typeof tg.showScanQrPopup==='function'){
        const closed=()=>{
          if(nativeClose?.handler!==closed)return;
          stopWatchingNative();
          if(active(n,e)){serial++;report('Камера закрыта или недоступна. Попробуйте ещё раз.',true);}
        };
        try{
          if(typeof tg.onEvent==='function'){
            nativeClose={bridge:tg,handler:closed};tg.onEvent('scanQrPopupClosed',closed);
          }
          tg.showScanQrPopup({text:'Наведите камеру на QR Velora Fast Pay'},text=>{
            if(!active(n,e))return true;
            stopWatchingNative();
            void openScanned(decodeFastPayQr(text),n,e);
            return true;
          });
          return;
        }catch{stopWatchingNative();}
      }
      report('Сканер Telegram недоступен. Попробуйте обновить Telegram.',true);return;
    }
    if(!window.isSecureContext||typeof window.BarcodeDetector!=='function'||typeof createImageBitmap!=='function'){
      report('Этот браузер не поддерживает распознавание QR.',true);return;
    }
    photoRequest={n,e};
    try{file.value='';file.click();}
    catch{photoRequest=null;report('Не удалось открыть камеру. Попробуйте ещё раз.',true);}
  }
  file.oncancel=()=>{
    const request=photoRequest;photoRequest=null;
    if(request&&active(request.n,request.e))report('Съёмка отменена или камера недоступна. Попробуйте ещё раз.',true);
  };
  file.onchange=async()=>{
    const request=photoRequest;photoRequest=null;
    if(!request||!active(request.n,request.e))return;
    const {n,e}=request,photo=file.files?.[0];
    file.value='';
    if(!photo){report('Съёмка отменена. Попробуйте ещё раз.',true);return;}
    if(photo.size>20*1024*1024){report('Изображение слишком большое. Попробуйте ещё раз.',true);return;}
    let frame;
    try{
      report('Распознаём QR…');
      frame=await createImageBitmap(photo);
      const hits=await new BarcodeDetector({formats:['qr_code']}).detect(frame);
      if(!active(n,e))return;
      const hitsByCode=new Map();
      for(const hit of hits){const qr=decodeFastPayQr(hit.rawValue);if(qr)hitsByCode.set(qr.staticLink+':'+qr.id,qr);}
      const codes=[...hitsByCode.values()];
      if(codes.length===1)await openScanned(codes[0],n,e);
      else report('Нужен один QR Velora Fast Pay. Попробуйте ещё раз.',true);
    }catch{if(active(n,e))report('Не удалось прочитать QR. Попробуйте ещё раз.',true);}
    finally{frame?.close();}
  };
  opener.onclick=capture;
  fallback.addEventListener('click',()=>{serial++;report();});
  commandRoute.onclick=()=>{
    if(!order)return;
    command.textContent='/pay '+order;command.hidden=false;
    $('home-qr-instructions').hidden=false;copy.hidden=false;copy.focus();
  };
  copy.onclick=async()=>{
    if(!order)return;
    const value='/pay '+order;
    try{await navigator.clipboard.writeText(value);if(command.textContent===value)$('home-qr-copy-status').textContent='Команда скопирована.';}
    catch{if(command.textContent===value)$('home-qr-copy-status').textContent='Скопируйте команду вручную.';}
  };
  $('home-qr-close').onclick=()=>dialog.close();
  dialog.addEventListener('close',()=>{if(!dialog.open)clearReview();});
  window.addEventListener('pagehide',()=>{
    serial++;stopWatchingNative();photoRequest=null;report();
    if(dialog.open)dialog.close();
  });
})();
