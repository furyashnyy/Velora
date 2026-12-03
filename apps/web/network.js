'use strict';
let networkQuote=null, reviewedPayment=null, networkSeq=0, lookupSeq=0, checkoutByNumber=false;
Object.assign(errors,{merchant_not_found:'Торговая точка недоступна.',terminal_not_found:'Терминал недоступен.',payment_not_found:'Счёт не найден или недоступен.',merchant_exists:'Компания уже подключена.',terminal_limit:'Достигнут лимит терминалов.',payment_unavailable:'Состояние счёта изменилось или срок истёк.',state_changed:'Состояние счёта изменилось или срок истёк.',not_found:'Счёт не найден, уже оплачен или просрочен.',card_unavailable:'Подходит только активная VelCard с вашего счёта VLR.',invalid_payment:'Проверьте сумму и назначение.',invalid_name:'Некорректное название.',invalid_action:'Недопустимое действие.'});
const paymentLabels={pending:'Ожидает оплаты',authorized:'Средства в резерве',captured:'Оплачено',cancelled:'Отменён',expired:'Срок истёк',refunded:'Возвращён'};
function fillOptions(id,items){const s=$(id);const prev=s.value;s.replaceChildren();if(!items.length){const o=element('option','Нет доступных вариантов');o.value='';s.append(o);}for(const [v,t] of items){const o=element('option',t);o.value=v;s.append(o);}if(items.some(x=>x[0]===prev))s.value=prev;}
function resetNetwork(){networkSeq++;lookupSeq++;networkQuote=null;reviewedPayment=null;setCheckoutCardMode(false);$('payment-review').hidden=true;$('payment-feedback').hidden=true;for(const id of ['merchant-form','terminal-form','invoice-form','lookup-payment','authorize-payment'])$(id).reset();for(const id of ['merchant-company','terminal-merchant','invoice-terminal','payment-card','buyer-payments','merchant-payments'])$(id).replaceChildren();for(const id of ['network-message','invoice-message','checkout-message'])msg(id);for(const id of ['merchant-submit','terminal-submit','invoice-submit','authorize-button'])$(id).disabled=true;}
async function loadNetworkView(view){if(!token||!['checkout','network'].includes(view))return;const e=epoch,s=++networkSeq;try{const p=await api('/network/payments');if(e!==epoch||s!==networkSeq)return;renderPayments('buyer-payments',p.items.filter(x=>x.is_buyer),false);renderPayments('merchant-payments',p.items.filter(x=>x.is_merchant),true);if(view==='network'){const [q,m,c]=await Promise.all([api('/network/quote'),api('/network/merchants'),api('/companies')]);if(e!==epoch||s!==networkSeq)return;networkQuote=q;fillOptions('merchant-company',c.items.filter(x=>!m.items.some(y=>y.company_id===x.id)).map(x=>[x.id,x.name+' · '+money(x.balance_minor)+' VLR']));fillOptions('terminal-merchant',m.items.map(x=>[x.id,x.name]));fillOptions('invoice-terminal',m.items.flatMap(x=>x.terminals.map(t=>[t.id,x.name+' · '+t.name])));$('merchant-submit').textContent='Подключить · '+money(q.merchant_fee_minor)+' VLR';$('terminal-submit').textContent='Зарегистрировать · '+money(q.terminal_fee_minor)+' VLR';$('merchant-submit').disabled=!$('merchant-company').value;$('terminal-submit').disabled=!$('terminal-merchant').value;$('invoice-submit').disabled=!$('invoice-terminal').value;}}catch(error){if(e===epoch&&s===networkSeq)msg(view==='network'?'network-message':'checkout-message',err(error),true);}}
function renderPayments(id,items,merchant){const el=$(id);el.replaceChildren();if(!items.length){el.append(element('p','Платежей пока нет.','muted'));return;}for(const p of items){const box=element('article',undefined,'payment-record');row(box,merchant?p.description:p.merchant,paymentLabels[p.status]||p.status,money(p.amount_minor)+' VLR');box.append(element('small',merchant?p.merchant+' · '+p.terminal:p.description),element('code',p.id));const controls=element('div',undefined,'card-controls');const message=merchant?'invoice-message':'checkout-message';if(merchant&&p.status==='pending'){controls.append(action('Скопировать ID',async()=>{try{await navigator.clipboard.writeText(p.id);msg(message,'ID скопирован.');}catch{msg(message,'Скопируйте ID вручную.',true);}}),action('Ссылка на оплату',async()=>{const link=new URL(p.checkout_url||'/pay/'+p.id,location.origin).href;try{await navigator.clipboard.writeText(link);msg(message,'Ссылка скопирована.');}catch{msg(message,link);}}));}const commands=[];if(merchant&&p.status==='authorized')commands.push(['capture','Списать']);if(merchant&&p.status==='captured')commands.push(['refund','Вернуть']);if((merchant&&['pending','authorized'].includes(p.status))||(!merchant&&p.status==='authorized'))commands.push(['cancel','Отменить']);for(const [cmd,label] of commands){const b=action(label,async()=>{if(!confirm(label+' '+money(p.amount_minor)+' VLR?'))return;if(await mutate('/network/payments/'+p.id+'/'+cmd,undefined,b,message,false)){await refresh();await loadNetworkView(merchant?'network':'checkout');}});controls.append(b);}box.append(controls);el.append(box);}}
$('merchant-form').onsubmit=async e=>{e.preventDefault();if(!networkQuote||!$('merchant-company').value)return;if(!confirm('Подключить торговую точку? С компании будет списано '+money(networkQuote.merchant_fee_minor)+' VLR.'))return;if(await mutate('/network/merchants',{company_id:$('merchant-company').value,tariff_version:networkQuote.version},$('merchant-submit'),'network-message')){await refresh();await loadNetworkView('network');}};
$('terminal-form').onsubmit=async e=>{e.preventDefault();if(!networkQuote||!$('terminal-merchant').value)return;if(!confirm('Зарегистрировать терминал? С компании будет списано '+money(networkQuote.terminal_fee_minor)+' VLR.'))return;if(await mutate('/network/terminals',{merchant_id:$('terminal-merchant').value,tariff_version:networkQuote.version,name:$('terminal-name').value.trim()},$('terminal-submit'),'network-message')){$('terminal-name').value='';await refresh();await loadNetworkView('network');}};
$('invoice-form').onsubmit=async e=>{e.preventDefault();const n=minor($('invoice-amount').value);if(!n||!$('invoice-terminal').value){msg('invoice-message','Проверьте терминал и сумму.',true);return;}if(await mutate('/network/payments',{terminal_id:$('invoice-terminal').value,description:$('invoice-description').value.trim(),amount_minor:n},$('invoice-submit'),'invoice-message')){$('invoice-description').value='';$('invoice-amount').value='';await loadNetworkView('network');}};
async function lookupCheckout(id,{byNumber=false}={}){const ep=epoch,s=++lookupSeq;reviewedPayment=null;setCheckoutCardMode(byNumber);$('payment-review').hidden=true;$('payment-feedback').hidden=true;if(!uuid().test(id)){msg('checkout-message','Проверьте номер счёта.',true);return;}try{const [p,c]=await Promise.all([api('/network/payments/'+id),api('/cards')]);if(ep!==epoch||s!==lookupSeq)return;if(p.status!=='pending'){showPaymentFeedback(p);msg('checkout-message',paymentLabels[p.status]||p.status);return;}reviewedPayment=p;$('checkout-merchant').textContent=p.merchant+' · '+p.terminal;$('checkout-amount').textContent=money(p.amount_minor)+' VLR';$('checkout-description').textContent=p.description;$('checkout-expiry').textContent='До '+dateLabel(p.expires_at);fillOptions('payment-card',c.items.filter(x=>x.status==='active'&&x.currency==='SIM:VLR'&&x.bank==='velora'&&new Date(x.expires_at)>new Date()).map(x=>[x.id,'VelCard · •••• '+x.last_four]));$('payment-review').hidden=false;setCheckoutCardMode(byNumber);msg('checkout-message',byNumber||$('payment-card').value?'':'Сначала выпустите или разморозьте виртуальную карту.');}catch(error){if(ep===epoch&&s===lookupSeq)msg('checkout-message',err(error),true);}}
$('lookup-payment').onsubmit=e=>{e.preventDefault();lookupCheckout($('payment-id').value.trim());};
$('payment-id').oninput=()=>{lookupSeq++;reviewedPayment=null;setCheckoutCardMode(false);$('payment-review').hidden=true;$('payment-feedback').hidden=true;};
function showPaymentFeedback(p){
 const box=$('payment-feedback');box.hidden=false;box.dataset.state=p.status;const back=$('payment-return');back.hidden=true;back.textContent='Вернуться к продавцу';back.removeAttribute('href');if(p.return_url&&p.is_buyer){try{const u=new URL(p.return_url);if(u.protocol==='https:'&&!u.username&&!u.password){u.searchParams.set('velora_payment_id',p.id);back.href=u.href;back.hidden=false;}}catch{}}if(back.hidden&&p.checkout_url&&p.is_buyer&&uuid().test(p.id)){try{const u=new URL(p.checkout_url,location.origin);if((u.origin===location.origin||u.protocol==='https:')&&!u.username&&!u.password&&!u.search&&!u.hash&&(u.pathname==='/pay/'+p.id||u.pathname==='/'+p.id)){back.href=u.href;back.textContent='Вернуться к счёту';back.hidden=false;}}catch{}}$('payment-feedback-refresh').hidden=!p.id;$('payment-feedback-refresh').onclick=()=>lookupCheckout(p.id);
 $('payment-feedback-title').textContent=paymentLabels[p.status]||p.status;
 $('payment-feedback-amount').textContent=p.amount_minor===undefined?'':money(p.amount_minor)+' VLR';
 $('payment-feedback-note').textContent=p.status==='authorized'?'Продавец ещё должен списать резерв.':p.status==='captured'?'Оплата завершена.':'Проверьте состояние операции.';
 box.classList.remove('pay-enter');void box.offsetWidth;box.classList.add('pay-enter');
}
function setCheckoutCardMode(byNumber) {
  checkoutByNumber=byNumber;
  $('payment-number').required=byNumber;
  $('payment-cvv').required=byNumber;
  $('payment-number-label').hidden=!byNumber;
  $('payment-cvv-label').hidden=!byNumber;
  $('payment-number-hint').hidden=!byNumber;
  $('payment-saved-label').hidden=byNumber;
  $('payment-card').required=!byNumber;
  $('payment-card-mode').textContent=byNumber?'Выбрать сохранённую VelCard':'Ввести реквизиты VelCard';
  clearCheckoutCardInput();
}
function clearCheckoutCardInput(){
  $('payment-number').value='';
  $('payment-cvv').value='';
  syncCheckoutCard();
}
function syncCheckoutCard(){
  const raw=$('payment-number').value;
  $('authorize-button').disabled=checkoutByNumber?
    !/^0[0-9]{16}$/.test(raw.replace(/[ -]/g,''))||!/^[0-9]{3}$/.test($('payment-cvv').value):!$('payment-card').value;
}
$('payment-card-mode').onclick=()=>{setCheckoutCardMode(!checkoutByNumber);if(checkoutByNumber)$('payment-number').focus();};
$('payment-number').oninput=syncCheckoutCard;
$('payment-cvv').oninput=syncCheckoutCard;
$('payment-card').onchange=syncCheckoutCard;
window.addEventListener('pagehide',clearCheckoutCardInput);
document.addEventListener('visibilitychange',()=>{if(document.hidden)clearCheckoutCardInput();});
$('authorize-payment').onsubmit=async e=>{
  e.preventDefault();
  const p=reviewedPayment,number=$('payment-number').value,cvv=$('payment-cvv').value,card=$('payment-card').value;
  syncCheckoutCard();
  if(!p||$('authorize-button').disabled)return;
  if(!confirm('Зарезервировать '+money(p.amount_minor)+' VLR для '+p.merchant+'?'))return;
  const typed=checkoutByNumber,ep=epoch,btn=$('authorize-button'),suffix=typed?'/authorize-card':MINI_BANK&&fastPayLaunch?'/authorize-fast-pay':'/authorize';
  const params=typed?{card_number:number,amount_minor:p.amount_minor,cvv}:{card_id:card,amount_minor:p.amount_minor};
  $('payment-number').value='';$('payment-cvv').value='';
  btn.classList.add('pay-processing');
  try{
    if(await mutate('/network/payments/'+p.id+suffix,params,btn,'checkout-message',false,
      error=>typed&&error.message==='payment_unavailable'?'Проверьте реквизиты виртуальной карты и состояние счёта.':err(error))&&ep===epoch){
      reviewedPayment=null;$('payment-review').hidden=true;$('payment-id').value='';
      try{const confirmed=await api('/network/payments/'+p.id);if(ep===epoch)showPaymentFeedback(confirmed);}
      catch{if(ep===epoch)msg('checkout-message','Запрос выполнен. Проверьте статус в истории покупок.');}
      if(ep===epoch){await refresh();await loadNetworkView('checkout');}
    }
  }finally{btn.classList.remove('pay-processing');syncCheckoutCard();}
};

// Use the Telegram native camera bridge. Do not follow scanned URLs or send arbitrary QR content.
function fastPayPaymentId(text){
  if(typeof text!=='string')return null;
  return text.match(/^velora-fast-pay:v1:([a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})$/)?.[1]||null;
}
function showFastPayScanner(){
  if(!MINI_BANK||!token)return;
  const box=$('fast-pay-scanner'), button=$('fast-pay-scan'), status=$('fast-pay-scan-status'), tg=window.Telegram?.WebApp;
  box.hidden=false;
  if(typeof tg?.showScanQrPopup!=='function'||!tg.isVersionAtLeast?.('6.4')){
    button.disabled=true;status.textContent='На этом устройстве сканер недоступен. Обновите Telegram или введите номер счёта.';return;
  }
  button.disabled=false;
  status.textContent='';
  button.onclick=()=>{
    if(!token)return;
    const ep=epoch;
    status.textContent='';
    try{
      tg.showScanQrPopup({text:'Наведите камеру на QR Velora Fast Pay'},text=>{
        if(!token||ep!==epoch)return true;
        const id=fastPayPaymentId(text);
        if(!id){status.textContent='Это не QR Velora Fast Pay. Попробуйте ещё раз.';return true;}
        status.textContent='Проверяем счёт…';
        $('payment-id').value=id;
        lookupCheckout(id).finally(()=>{if(ep===epoch)status.textContent='';});
        return true;
      });
    }catch{status.textContent='Не удалось открыть сканер. Введите номер счёта вручную.';}
  };
}
