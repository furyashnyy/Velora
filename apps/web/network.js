'use strict';
let networkQuote=null, reviewedPayment=null, networkSeq=0, lookupSeq=0, checkoutByNumber=false;
Object.assign(errors,{merchant_not_found:'Торговая точка недоступна.',terminal_not_found:'Терминал недоступен.',payment_not_found:'Счёт не найден или недоступен.',merchant_exists:'Компания уже подключена.',terminal_limit:'Достигнут лимит терминалов.',payment_unavailable:'Состояние счёта изменилось или срок истёк.',state_changed:'Состояние счёта изменилось или срок истёк.',not_found:'Счёт не найден, уже оплачен или просрочен.',card_unavailable:'Эта карта недоступна. Выберите активную VelCard с вашего счёта VLR.',card_authorization_disabled:'Банк, выпустивший карту, не разрешает авторизацию. Выберите VelCard другого банка.',insufficient_bank_reserves:'Банку-эмитенту не хватает средств для расчёта. Выберите другую карту или повторите позже.',invalid_payment:'Проверьте сумму и назначение.',invalid_name:'Некорректное название.',invalid_action:'Недопустимое действие.'});
const paymentLabels={pending:'Ожидает оплаты',authorized:'Средства в резерве',captured:'Оплачено',cancelled:'Отменён',expired:'Срок истёк',refunded:'Возвращён'};
function checkoutHold(p){
  const verification=p.verification_only===true, authorization=p.card_authorization===true, seconds=p.authorization_hold_seconds;
  const timed=Number.isInteger(seconds)&&seconds>=60&&seconds<=3600;
  const duration=timed?Math.floor(seconds/60)+' мин'+(seconds%60?' '+seconds%60+' с':''):'';
  const date=Number.isSafeInteger(p.hold_expires_at)&&p.hold_expires_at>0?new Date(p.hold_expires_at*1000):null;
  const cutoff=date&&!Number.isNaN(date.getTime())?date:null;
  return {verification,authorization,active:verification||authorization||timed,duration,cutoff};
}
function checkoutSettledAmount(p){
  const n=p.captured_amount_minor;
  return typeof n==='string'&&typeof p.amount_minor==='string'&&/^[0-9]{1,13}$/.test(n)&&/^[0-9]{1,13}$/.test(p.amount_minor)&&BigInt(n)>0n&&BigInt(n)<=BigInt(p.amount_minor)?n:null;
}
function checkoutDisplayAmount(p){
  const authorization=p.card_authorization===true;
  const settled=authorization&&['captured','refunded'].includes(p.status);
  const amount=settled?checkoutSettledAmount(p):p.amount_minor;
  return amount==null?'':(authorization&&!settled?'До ':'')+money(amount)+' VLR';
}
function checkoutPaymentTitle(p){
  const hold=checkoutHold(p);
  if(hold.active&&['expired','cancelled'].includes(p.status)&&hold.cutoff)return 'Резерв снят';
  if(hold.authorization&&p.status==='pending')return 'Ожидает подтверждения карты';
  if(hold.authorization&&p.status==='authorized')return 'Карта авторизована · средства в резерве';
  if(hold.authorization&&['captured','refunded'].includes(p.status))return !checkoutSettledAmount(p)?'Сумма списания недоступна':p.status==='captured'?'Списано':'Средства возвращены';
  if(hold.verification&&p.status==='authorized')return 'Карта подтверждена · средства в резерве';
  if(hold.verification&&p.status==='pending')return 'Ожидает подтверждения карты';
  if(hold.verification&&p.status==='expired')return 'Срок проверки истёк';
  if(hold.verification&&p.status==='cancelled')return 'Проверка отменена';
  if(hold.verification&&['captured','refunded'].includes(p.status))return 'Статус проверки недоступен';
  return paymentLabels[p.status]||p.status;
}
function checkoutScreenTitle(p){$('checkout-screen-title').textContent=p?.verification_only===true?'Проверка карты':p?.card_authorization===true?'Авторизация карты':'Оплата счёта';}
function checkoutReviewHold(p){
  const hold=checkoutHold(p), box=$('checkout-review-hold');
  box.hidden=!hold.active;
  $('checkout-review-note').textContent=hold.active?'Комиссия 0 VLR.':'Средства будут зарезервированы до списания продавцом или отмены. Комиссия 0 VLR.';
  $('authorize-button').textContent=hold.verification?'Подтвердить проверку карты':hold.authorization?'Подтвердить авторизацию':'Подтвердить резервирование';
  $('checkout-review-hold-title').textContent=hold.verification?'Проверка карты без оплаты':hold.authorization?'Максимальная сумма списания':'Временный резерв';
  const wait=hold.duration?' на '+hold.duration:'';
  $('checkout-review-hold-note').textContent=hold.verification?
    'Средства будут зарезервированы'+wait+', затем резерв снимется автоматически. Продавец не может списать средства.':
    hold.authorization?'Сумма будет зарезервирована'+wait+'. Сейчас списания не будет. Продавец сможет списать не больше максимума; неиспользованная сумма станет снова доступна.'+(!hold.duration?' Срок резерва задаёт банк, выпустивший карту.':''):
    'Средства будут зарезервированы'+wait+'. Если продавец их не спишет, резерв снимется автоматически.';
}
function checkoutConsent(p){
  const amount=money(p.amount_minor)+' VLR', hold=checkoutHold(p);
  const duration=hold.duration?' на '+hold.duration:'';
  if(hold.verification)return 'Подтвердить проверку карты для '+p.merchant+'? '+amount+' будут зарезервированы'+duration+'. Продавец не может списать средства. Резерв снимется автоматически.';
  if(hold.authorization)return 'Подтвердить авторизацию карты для '+p.merchant+'? До '+amount+' будет зарезервировано'+duration+'. Списания сейчас не будет. Продавец сможет списать не больше этой суммы. Неиспользованный остаток станет снова доступен.';
  if(hold.active)return 'Зарезервировать '+amount+' для '+p.merchant+duration+'? Продавец может списать средства, пока действует резерв. Если списания не будет, резерв снимется автоматически.';
  return 'Зарезервировать '+amount+' для '+p.merchant+'?';
}
function checkoutFeedbackNote(p){
  const hold=checkoutHold(p);
  if(hold.active){
    if(['expired','cancelled'].includes(p.status)&&hold.cutoff)
      return hold.verification?'Средства разблокированы. Оплаты не было.':'Средства разблокированы. Продавец их не списал.';
    if(hold.verification&&['expired','cancelled'].includes(p.status))return 'Проверка карты не завершена.';
    if(hold.verification&&['captured','refunded'].includes(p.status))return 'Проверьте статус счёта.';
    if(hold.authorization&&['captured','refunded'].includes(p.status)){
      const settled=checkoutSettledAmount(p);
      if(!settled)return 'Обновите статус счёта, чтобы проверить фактически списанную сумму.';
      if(p.status==='refunded')return 'Возвращена фактически списанная сумма.';
      return BigInt(settled)<BigInt(p.amount_minor)?'Неиспользованная часть резерва освобождена.':'Списана вся сумма резерва.';
    }
    if(p.status==='authorized'){
      const expiry=hold.cutoff?'Резерв до '+dateLabel(hold.cutoff)+'. ':'';
      if(hold.cutoff&&hold.cutoff.getTime()<=Date.now())
        return expiry+'Проверьте статус, чтобы узнать, освобождены ли средства.';
      return expiry+(hold.verification?'Продавец не может списать средства. Резерв снимется автоматически.':
        hold.authorization?'Списания пока не было. Спишется не больше максимума; неиспользованная сумма станет снова доступна.':
        'Если продавец не спишет средства, резерв снимется автоматически.');
    }
  }
  return p.status==='authorized'?'Продавец ещё должен списать резерв.':p.status==='captured'?'Оплата завершена.':'Проверьте состояние операции.';
}
function fillOptions(id,items){const s=$(id);const prev=s.value;s.replaceChildren();if(!items.length){const o=element('option','Нет доступных вариантов');o.value='';s.append(o);}for(const [v,t] of items){const o=element('option',t);o.value=v;s.append(o);}if(items.some(x=>x[0]===prev))s.value=prev;}
function resetNetwork(){networkSeq++;lookupSeq++;networkQuote=null;reviewedPayment=null;checkoutScreenTitle();setCheckoutCardMode(false);$('payment-review').hidden=true;$('payment-feedback').hidden=true;for(const id of ['merchant-form','terminal-form','invoice-form','lookup-payment','authorize-payment'])$(id).reset();for(const id of ['merchant-company','terminal-merchant','invoice-terminal','payment-card','buyer-payments','merchant-payments'])$(id).replaceChildren();for(const id of ['network-message','invoice-message','checkout-message'])msg(id);for(const id of ['merchant-submit','terminal-submit','invoice-submit','authorize-button'])$(id).disabled=true;}
async function loadNetworkView(view){if(!token||!['checkout','network'].includes(view))return;const e=epoch,s=++networkSeq;try{const p=await api('/network/payments');if(e!==epoch||s!==networkSeq)return;renderPayments('buyer-payments',p.items.filter(x=>x.is_buyer),false);renderPayments('merchant-payments',p.items.filter(x=>x.is_merchant),true);if(view==='network'){const [q,m,c]=await Promise.all([api('/network/quote'),api('/network/merchants'),api('/companies')]);if(e!==epoch||s!==networkSeq)return;networkQuote=q;fillOptions('merchant-company',c.items.filter(x=>!m.items.some(y=>y.company_id===x.id)).map(x=>[x.id,x.name+' · '+money(x.balance_minor)+' VLR']));fillOptions('terminal-merchant',m.items.map(x=>[x.id,x.name]));fillOptions('invoice-terminal',m.items.flatMap(x=>x.terminals.map(t=>[t.id,x.name+' · '+t.name])));$('merchant-submit').textContent='Подключить · '+money(q.merchant_fee_minor)+' VLR';$('terminal-submit').textContent='Зарегистрировать · '+money(q.terminal_fee_minor)+' VLR';$('merchant-submit').disabled=!$('merchant-company').value;$('terminal-submit').disabled=!$('terminal-merchant').value;$('invoice-submit').disabled=!$('invoice-terminal').value;}}catch(error){if(e===epoch&&s===networkSeq)msg(view==='network'?'network-message':'checkout-message',err(error),true);}}
function renderPayments(id,items,merchant){const el=$(id);el.replaceChildren();if(!items.length){el.append(element('p','Платежей пока нет.','muted'));return;}for(const p of items){const box=element('article',undefined,'payment-record');row(box,merchant?p.description:p.merchant,merchant&&p.card_authorization!==true?(paymentLabels[p.status]||p.status):checkoutPaymentTitle(p),checkoutDisplayAmount(p));box.append(element('small',merchant?p.merchant+' · '+p.terminal:p.description),element('code',p.id));const controls=element('div',undefined,'card-controls');const message=merchant?'invoice-message':'checkout-message';if(merchant&&p.status==='pending'){controls.append(action('Скопировать ID',async()=>{try{await navigator.clipboard.writeText(p.id);msg(message,'ID скопирован.');}catch{msg(message,'Скопируйте ID вручную.',true);}}),action('Ссылка на оплату',async()=>{const link=new URL(p.checkout_url||'/pay/'+p.id,location.origin).href;try{await navigator.clipboard.writeText(link);msg(message,'Ссылка скопирована.');}catch{msg(message,link);}}));}const commands=[],hold=checkoutHold(p);if(merchant&&p.status==='authorized'&&hold.authorization)box.append(element('p','Укажите итоговую сумму в Velora Merchant.','muted'));if(merchant&&p.status==='authorized'&&!hold.verification&&!hold.authorization&&(!hold.active||hold.cutoff?.getTime()>Date.now()))commands.push(['capture','Списать']);if(merchant&&p.status==='captured'&&(!hold.authorization||checkoutSettledAmount(p)))commands.push(['refund','Вернуть']);if((merchant&&['pending','authorized'].includes(p.status))||(!merchant&&p.status==='authorized'))commands.push(['cancel','Отменить']);for(const [cmd,label] of commands){const b=action(label,async()=>{if(!confirm(label+' '+checkoutDisplayAmount(p)+'?'))return;if(await mutate('/network/payments/'+p.id+'/'+cmd,undefined,b,message,false)){await refresh();await loadNetworkView(merchant?'network':'checkout');}});controls.append(b);}box.append(controls);el.append(box);}}
$('merchant-form').onsubmit=async e=>{e.preventDefault();if(!networkQuote||!$('merchant-company').value)return;if(!confirm('Подключить торговую точку? С компании будет списано '+money(networkQuote.merchant_fee_minor)+' VLR.'))return;if(await mutate('/network/merchants',{company_id:$('merchant-company').value,tariff_version:networkQuote.version},$('merchant-submit'),'network-message')){await refresh();await loadNetworkView('network');}};
$('terminal-form').onsubmit=async e=>{e.preventDefault();if(!networkQuote||!$('terminal-merchant').value)return;if(!confirm('Зарегистрировать терминал? С компании будет списано '+money(networkQuote.terminal_fee_minor)+' VLR.'))return;if(await mutate('/network/terminals',{merchant_id:$('terminal-merchant').value,tariff_version:networkQuote.version,name:$('terminal-name').value.trim()},$('terminal-submit'),'network-message')){$('terminal-name').value='';await refresh();await loadNetworkView('network');}};
$('invoice-form').onsubmit=async e=>{e.preventDefault();const n=minor($('invoice-amount').value);if(!n||!$('invoice-terminal').value){msg('invoice-message','Проверьте терминал и сумму.',true);return;}if(await mutate('/network/payments',{terminal_id:$('invoice-terminal').value,description:$('invoice-description').value.trim(),amount_minor:n},$('invoice-submit'),'invoice-message')){$('invoice-description').value='';$('invoice-amount').value='';await loadNetworkView('network');}};
let scannedMiniInvoice=null;
async function lookupCheckout(id,{byNumber=false,scanned=false}={}){scannedMiniInvoice=MINI_BANK&&scanned?id:null;const ep=epoch,s=++lookupSeq;reviewedPayment=null;checkoutScreenTitle();setCheckoutCardMode(byNumber);$('payment-review').hidden=true;$('payment-feedback').hidden=true;if(!uuid().test(id)){msg('checkout-message','Проверьте номер счёта.',true);return;}try{const [p,c]=await Promise.all([api('/network/payments/'+id),api('/cards')]);if(ep!==epoch||s!==lookupSeq)return;if(scanned&&p.fast_pay===false&&p.status==='pending'){msg('checkout-message','Fast Pay для этого счёта недоступен.',true);return;}if(p.status!=='pending'){showPaymentFeedback(p);msg('checkout-message',checkoutHold(p).active?'':paymentLabels[p.status]||p.status);return;}reviewedPayment=p;checkoutScreenTitle(p);checkoutReviewHold(p);$('checkout-merchant').textContent=p.merchant+' · '+p.terminal;$('checkout-amount').textContent=checkoutDisplayAmount(p);$('checkout-description').textContent=p.description;$('checkout-expiry').textContent='До '+dateLabel(p.expires_at);fillOptions('payment-card',c.items.filter(x=>x.status==='active'&&x.currency==='SIM:VLR'&&x.network==='velora'&&new Date(x.expires_at)>new Date()).map(x=>[x.id,(x.bank_name?.trim()||'VelCard')+' · •••• '+x.last_four]));$('payment-review').hidden=false;setCheckoutCardMode(byNumber);msg('checkout-message',byNumber||$('payment-card').value?'':'Сначала выпустите или разморозьте виртуальную карту.');}catch(error){if(ep===epoch&&s===lookupSeq)msg('checkout-message',err(error),true);}}
$('lookup-payment').onsubmit=e=>{e.preventDefault();lookupCheckout($('payment-id').value.trim());};
$('payment-id').oninput=()=>{lookupSeq++;reviewedPayment=null;checkoutScreenTitle();setCheckoutCardMode(false);$('payment-review').hidden=true;$('payment-feedback').hidden=true;};
function showPaymentFeedback(p){
 checkoutScreenTitle(p);
 const box=$('payment-feedback');box.hidden=false;box.dataset.state=p.status;const back=$('payment-return');back.hidden=true;back.textContent='Вернуться к продавцу';back.removeAttribute('href');if(p.return_url&&p.is_buyer){try{const u=new URL(p.return_url);if(u.protocol==='https:'&&!u.username&&!u.password){u.searchParams.set('velora_payment_id',p.id);back.href=u.href;back.hidden=false;}}catch{}}if(back.hidden&&p.checkout_url&&p.is_buyer&&uuid().test(p.id)){try{const u=new URL(p.checkout_url,location.origin);if((u.origin===location.origin||u.protocol==='https:')&&!u.username&&!u.password&&!u.search&&!u.hash&&(u.pathname==='/pay/'+p.id||u.pathname==='/'+p.id)){back.href=u.href;back.textContent='Вернуться к счёту';back.hidden=false;}}catch{}}$('payment-feedback-refresh').hidden=!p.id;$('payment-feedback-refresh').onclick=()=>lookupCheckout(p.id);
 $('payment-feedback-title').textContent=checkoutPaymentTitle(p);
 $('payment-feedback-amount').textContent=checkoutDisplayAmount(p);
 $('payment-feedback-note').textContent=checkoutFeedbackNote(p);
 box.classList.remove('pay-enter');void box.offsetWidth;box.classList.add('pay-enter');
}
function setCheckoutCardMode(byNumber) {
  checkoutByNumber=byNumber;
  $('payment-card-mode').hidden=!!scannedMiniInvoice;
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
  if(!confirm(checkoutConsent(p)))return;
  const typed=checkoutByNumber,ep=epoch,btn=$('authorize-button'),suffix=typed?'/authorize-card':MINI_BANK&&(fastPayLaunch||p.id===scannedMiniInvoice)?'/authorize-fast-pay':'/authorize';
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
function decodeFastPayQr(text){
  const dynamic=fastPayPaymentId(text);
  if(dynamic)return {id:dynamic,staticLink:false};
  if(typeof text!=='string'||text.length>300)return null;
  let id=text.match(/^velora-fast-pay-link:v1:([a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})$/)?.[1];
  if(!id){
    // Decode the identifier only. Never fetch, navigate to, or trust the
    // scanned origin. The signed-in bank resolves it from its own database.
    try{
      const link=new URL(text);
      if(link.protocol!=='https:'||link.username||link.password||link.search||link.hash)return null;
      id=link.pathname.match(/^\/(?:pay\/)?fast\/([a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})$/)?.[1];
    }catch{return null;}
  }
  return id?{id,staticLink:true}:null;
}
function openStaticFastPay(id,key=crypto.randomUUID()){
  if(!uuid().test(id))return Promise.reject(new Error('invalid_payment'));
  return api('/network/fast-pay-links/'+id+'/intent','POST',undefined,key).then(data=>{
    if(typeof data.id!=='string'||!uuid().test(data.id))throw new Error('invalid_payment');
    return data.id;
  });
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
        const qr=decodeFastPayQr(text);
        if(!qr){status.textContent='Это не QR Velora Fast Pay. Попробуйте ещё раз.';return true;}
        status.textContent='Проверяем счёт…';
        (qr.staticLink?openStaticFastPay(qr.id):Promise.resolve(qr.id)).then(id=>{
          if(!token||ep!==epoch)return;
          $('payment-id').value=id;
          status.textContent='';
          return lookupCheckout(id,{scanned:true});
        }).catch(error=>{if(token&&ep===epoch)status.textContent=error.status===404?'Платёжная ссылка недоступна.':err(error);});
        return true;
      });
    }catch{status.textContent='Не удалось открыть сканер. Введите номер счёта вручную.';}
  };
}
