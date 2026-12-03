'use strict';
let bankQuote=null,productCompanies=[],productPending={},productSeq=0,movementSeq=0,cardSeq=0,cardsCache=[],activeCardId=null;
Object.assign(errors,{card_not_found:'Карта не найдена.',card_limit:'Можно иметь не более пяти незакрытых карт.',card_version_changed:'Карта изменилась. Обновите список.',card_unavailable:'Карта закрыта, просрочена или недоступна.',license_unavailable:'Лицензия на выпуск недоступна.',company_not_found:'Компания не найдена.',application_not_found:'Заявка не найдена.',account_not_found:'Для этой валюты нет счёта. Откройте его в разделе «Банки».'});
function element(tag,text,cls){const n=document.createElement(tag);if(text!==undefined)n.textContent=text;if(cls)n.className=cls;return n;}
function action(text,fn){const b=element('button',text,'soft');b.type='button';b.onclick=fn;return b;}
const CARD_NETWORKS={
  velora:{label:'Velora Pay',currencies:[['SIM:VLR','VLR · Велор']],note:'Основная сеть Velora. Расчёты в VLR.'},
  nova:{label:'Nova Rail',currencies:[['SIM:NVA','NVA · Новара']],note:'Сеть Nova Rail. Нужен счёт в NVA.'},
  elion:{label:'Elion Link',currencies:[['SIM:ELN','ELN · Элион']],note:'Сеть Elion Link. Нужен счёт в ELN.'}
};
function resetProducts(){hideCardFace();productSeq++;movementSeq++;cardSeq++;bankQuote=null;productCompanies=[];productPending={};activeCardId=null;cardsCache=[];if($('card-pager')){$('card-pager').replaceChildren();$('card-pager').hidden=true;$('card-count').textContent='';$('card-list').setAttribute('aria-busy','false');}for(const id of ['card-list','card-detail-card','card-detail-meta','card-detail-actions','card-detail-history','bank-list','license-list','bank-tariff','company-movements','move-company']){const n=$(id);if(n)n.replaceChildren();}for(const id of ['card-message','card-new-message','card-detail-message','bank-message','move-message'])msg(id);for(const id of ['card-form','bank-form','company-move-form']){const n=$(id);if(n)n.reset();}if($('company-move-form'))$('company-move-form').hidden=true;if($('bank-review'))$('bank-review').disabled=true;if($('issue-card'))$('issue-card').disabled=false;if($('move-submit'))$('move-submit').disabled=false;if($('card-preview'))$('card-preview').className='card-preview azure';if($('move-recipient-label'))$('move-recipient-label').hidden=true;}
async function loadProductView(view){if(!token)return;if(view==='cards')await loadCards();if(view==='card-new')initCardNew();if(view==='card-detail')await loadCardDetail();if(view==='bank-applications')await loadBanks();if(view==='business'&&$('move-company').value)await loadMovements();}
async function mutate(path,body,button,message,withKey=true,formatError=err){if(busy)return false;const e=epoch;let key;const fingerprint=JSON.stringify([path,body]);if(withKey){if(productPending[message]&&productPending[message].fingerprint!==fingerprint){msg(message,'Есть операция с неизвестным результатом. Повторите исходный запрос или проверьте историю после нового входа.',true);return false;}if(!crypto?.randomUUID){msg(message,'Нужен HTTPS или localhost.',true);return false;}productPending[message]??={fingerprint,key:crypto.randomUUID()};key=productPending[message].key;}
 busy=true;button.disabled=true;try{await api(path,'POST',body,key);if(e!==epoch)return false;delete productPending[message];msg(message,'Операция выполнена.');return true;}catch(error){if(e!==epoch)return false;if(error.message==='unauthorized'){reset();msg('auth-error','Сессия истекла. Проверьте историю после входа.',true);return false;}if(!['network_error','database_error','rate_limited','busy'].includes(error.message))delete productPending[message];msg(message,formatError(error),true);return false;}finally{if(e===epoch){busy=false;button.disabled=false;}}}
function cardNumber(c){
  const raw=/^0[0-9]{16}$/.test(c.number||'')?c.number:'';
  const last=raw.slice(-4)||c.last_four||'••••';
  const masked='••••• •••• •••• '+last;
  const grouped=raw?raw.slice(0,5)+' '+raw.slice(5,9)+' '+raw.slice(9,13)+' '+last:masked;
  return {raw,grouped,masked,last};
}
function cardExpiry(iso){const dt=new Date(iso);if(Number.isNaN(dt.getTime()))return '—';return String(dt.getUTCMonth()+1).padStart(2,'0')+'/'+String(dt.getUTCFullYear()).slice(-2);}
function cardNetwork(id){return CARD_NETWORKS[id]||CARD_NETWORKS.velora;}
function cardStatus(c){return ({active:'Активна',frozen:'Заморожена',closed:'Закрыта'})[c.status]||c.status;}
function cardCurrency(c){return String(c.currency||'SIM:VLR').replace('SIM:','');}
function renderCopyIcon(btn,copied=false){
  const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('fill','none');svg.setAttribute('stroke','currentColor');svg.setAttribute('stroke-width','1.8');svg.setAttribute('stroke-linecap','round');svg.setAttribute('stroke-linejoin','round');svg.setAttribute('aria-hidden','true');
  if(copied){const check=document.createElementNS(ns,'path');check.setAttribute('d','m5 12 4 4L19 6');svg.append(check);}
  else{const rect=document.createElementNS(ns,'rect'),path=document.createElementNS(ns,'path');for(const [k,v] of Object.entries({x:'8',y:'8',width:'12',height:'12',rx:'2'}))rect.setAttribute(k,v);path.setAttribute('d','M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2');svg.append(rect,path);}
  btn.replaceChildren(svg);
}
const cardCopyTimers=new WeakMap();
async function copyCardField(btn,val,label){
  try{await navigator.clipboard.writeText(val);msg('card-detail-message',label+' скопирован.');}
  catch{msg('card-detail-message','Скопируйте '+label.toLowerCase()+' вручную.',true);return;}
  clearTimeout(cardCopyTimers.get(btn));
  renderCopyIcon(btn,true);btn.classList.add('is-copied');
  cardCopyTimers.set(btn,setTimeout(()=>{renderCopyIcon(btn);btn.classList.remove('is-copied');cardCopyTimers.delete(btn);},1400));
}
function cardCopyButton(label,val){
  const btn=element('button',undefined,'card-copy-btn');btn.type='button';
  btn.setAttribute('aria-label','Копировать: '+label);btn.title='Копировать: '+label;
  renderCopyIcon(btn);
  btn.onclick=e=>{e.stopPropagation();copyCardField(btn,val,label);};
  return btn;
}
function copyRow(label,displayVal,copyVal){
  const row=element('div',undefined,'card-copy-row'),info=element('div'),sm=element('small',label),cd=element('code',displayVal);
  info.append(sm,cd);row.append(info,cardCopyButton(label,copyVal));return row;
}
function holderName(){return currentAccountUsername||'—';}
function syncCardHolders(){
  document.querySelectorAll('[data-card-holder]').forEach(node=>{node.textContent=holderName();node.title=holderName();});
}
function cardHardware(){
  const row=element('div',undefined,'card-hardware');
  row.setAttribute('aria-hidden','true');
  row.innerHTML='<svg class="card-chip" viewBox="0 0 42 32" fill="none"><rect x=".5" y=".5" width="41" height="31" rx="6" fill="currentColor" stroke="#847149" stroke-width=".8"/><g stroke="#89754a" stroke-width=".8"><path d="M1 10h12l4 4v4l-4 4H1M41 10H29l-4 4v4l4 4h12M13 1v9m16-9v9M13 22v9m16-9v9"/><rect x="17" y="9" width="8" height="14" rx="2"/></g></svg><svg class="card-contactless" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><path d="M6 9a5 5 0 0 1 0 6M10 6a9 9 0 0 1 0 12M14 3a13 13 0 0 1 0 18"/></svg>';
  return row;
}
function cardIssuer(card){
  const declared=typeof card.bank_name==='string'?card.bank_name.trim():'';
  if(declared)return declared;
  const accounts=typeof transferAccounts!=='undefined'?transferAccounts:[];
  const account=accounts.find(a=>card.account_id?a.id===card.account_id:a.bank===card.bank&&a.currency===card.currency);
  const bank=typeof account?.bank_name==='string'?account.bank_name.trim():'';
  return bank||(typeof knownBankName==='function'?knownBankName(account?.bank||card.bank):'')||'Эмитент не указан';
}
function cardNetworkMark(id){
  const mark=element('span',undefined,'card-network-mark');
  if(id==='velora'){
    mark.innerHTML='<svg viewBox="0 0 30 24" fill="none" aria-hidden="true"><path d="M2 4h6l6 10L20 4h7L16 22h-5L2 4Z" fill="currentColor"/><path d="M25 14h4l-3.5 6h-4l3.5-6Z" fill="currentColor"/></svg>';
    mark.append(element('strong','Velora Pay'));
  }else if(CARD_NETWORKS[id])mark.append(element('strong',CARD_NETWORKS[id].label));
  else mark.append(element('strong','Виртуальная карта'));
  return mark;
}
function populateCardFront(v,c,preview=false){
  v.classList.add('card-realistic','velcard-face');
  const top=element('div',undefined,'card-front-top');
  const brand=element('b',cardIssuer(c),'card-issuer');
  brand.title=brand.textContent;
  const status=element('span',preview?'Образец':cardStatus(c),'card-status-pill');
  status.dataset.cardStatus=preview?'preview':c.status;
  top.append(brand,status);
  const pan=preview?'••••• •••• •••• ••••':cardNumber(c).masked;
  const readout=element('div',undefined,'card-readout');
  const hardware=cardHardware();
  hardware.append(element('span',cardCurrency(c),'card-currency-label'));
  readout.append(hardware,element('div',pan,'card-pan'));
  const bottom=element('div',undefined,'card-front-bottom'),info=element('div',undefined,'card-front-id'),end=element('div',undefined,'card-front-end');
  const holder=element('code',holderName(),'card-holder');holder.dataset.cardHolder='';holder.title=holderName();
  info.append(holder,element('small','SIMULATION ONLY','card-simulation-mark'));
  const expiry=element('div',undefined,'card-expiry');
  expiry.append(element('small','VALID THRU'),element('strong',preview?'—':cardExpiry(c.expires_at)));
  end.append(expiry,cardNetworkMark(c.network));
  bottom.append(info,end);
  v.append(top,readout,bottom);
  return v;
}
function flipCard(c,{interactive=true}={}){
  const theme=['azure','midnight','lilac'].includes(c.design)?c.design:'azure';
  const pan=cardNumber(c),exp=cardExpiry(c.expires_at),canReveal=interactive&&!!pan.raw;
  const wrap=element('div',undefined,'card-flip-wrap'),inner=element('div',undefined,'card-flip-inner card-single-side');
  inner.id='card-detail-face';
  let open=false,motion=null,revealSeq=0,revealTimer=null,codeTimer=null,codeControl=null,challenge=null,focusSeq=0;
  function showFace(){
    if(!open){
      const front=element('div',undefined,'card-preview card-face-front card-single-face '+theme);
      populateCardFront(front,c);
      const toggle=canReveal?element('button',undefined,'card-face-toggle'):null;
      if(toggle){
        toggle.type='button';
        toggle.setAttribute('aria-label','Показать реквизиты карты');
        toggle.setAttribute('aria-controls',inner.id);
        toggle.setAttribute('aria-expanded','false');
        toggle.onclick=()=>setOpen(true);
      }
      inner.replaceChildren(...(toggle?[front,toggle]:[front]));
      return;
    }
    const back=element('div',undefined,'card-preview card-single-face card-detail-reverse card-realistic-back '+theme);
    const heading=element('div',undefined,'card-reverse-head');
    heading.append(element('strong','Реквизиты VelCard','card-reverse-title'),element('small','SIMULATION ONLY','card-reverse-note'));
    back.append(heading,copyRow('Номер карты',pan.grouped,pan.raw));
    const footer=element('div',undefined,'card-reverse-footer');
    const code=element('div',undefined,'card-reverse-code');
    const value=element('strong',c.status==='active'?'•••':'Недоступен');
    value.setAttribute('aria-live','polite');
    code.append(element('small','CVV'),value);
    if(c.status==='active'){
      const button=element('button','Показать CVV','card-cvv-toggle');
      button.type='button';
      codeControl={value,button,shown:false};
      button.onclick=()=>codeControl.shown?clearCode():void beginCodeChallenge();
      code.append(button);
    }
    footer.append(copyRow('Срок',exp,exp),code);
    back.append(footer);
    inner.replaceChildren(back);
  }
  function clearCode(){
    clearTimeout(codeTimer);
    if(!codeControl)return;
    const {value,button}=codeControl;
    value.textContent='•••';
    button.textContent='Показать CVV';
    button.disabled=false;
    codeControl.shown=false;
  }
  function cancelChallenge(){
    ++revealSeq;
    if(challenge){
      const current=challenge;challenge=null;
      current.querySelector('form')?.reset();
      if(current.open)current.close();
      current.remove();
    }
  }
  function armDetailsTimeout(){
    clearTimeout(revealTimer);
    if(open)revealTimer=setTimeout(()=>setOpen(false,{animate:false}),30000);
  }
  async function beginCodeChallenge(){
    if(!open||!codeControl||challenge)return;
    const {value,button}=codeControl;
    const path='/cards/'+encodeURIComponent(c.id)+'/reveal';
    const seq=++revealSeq;
    clearTimeout(revealTimer);
    const dialog=element('dialog',undefined,'card-cvv-dialog');
    const title=element('h2','Показать CVV');
    title.id='card-cvv-dialog-title';
    dialog.setAttribute('aria-labelledby',title.id);
    const note=element('p','Проверяем способ подтверждения…','muted');
    note.setAttribute('role','status');
    const form=element('form');
    const label=element('label');
    label.hidden=true;
    const field=element('span');
    const credential=element('input');
    credential.required=true;
    credential.spellcheck=false;
    credential.autocapitalize='none';
    label.append(field,credential);
    const status=element('p',undefined,'message');
    status.setAttribute('role','status');
    const actions=element('div',undefined,'card-cvv-actions');
    const cancel=element('button','Отмена','soft');
    cancel.type='button';
    const confirmButton=element('button','Подтвердить','primary');
    confirmButton.type='submit';confirmButton.hidden=true;
    actions.append(cancel,confirmButton);
    form.append(label,status,actions);
    dialog.append(title,note,form);
    const active=()=>open&&wrap.isConnected&&seq===revealSeq&&challenge===dialog&&dialog.open;
    const finish=()=>{
      cancelChallenge();
      armDetailsTimeout();
      if(button.isConnected)button.focus({preventScroll:true});
    };
    const close=event=>{event?.preventDefault();if(active())finish();};
    cancel.onclick=close;
    dialog.addEventListener('cancel',close);
    dialog.addEventListener('close',()=>{if(challenge===dialog)finish();});
    challenge=dialog;
    document.body.append(dialog);
    try{dialog.showModal();}
    catch{finish();value.textContent='Недоступен';return;}
    const notices={
      forbidden:'Этот способ подтверждения недоступен. Проверьте настройки безопасности.',
      smtp_unavailable:'Не удалось отправить код на почту. Повторите позже.',
      mfa_unavailable:'Приложение-аутентификатор временно недоступно.',
      not_found:'Запрос недоступен или истёк. Откройте показ CVV заново.',
      rate_limited:'Слишком много попыток. Повторите позже.',
      request_timeout:'Сервер не ответил вовремя. Повторите позже.'
    };
    function fail(message){ status.classList.add('error');status.textContent=message; }
    try{
      const data=await api(path+'/challenge','POST',{});
      if(!active())return;
      const mode=data.method;
      if(typeof data.challenge_id!=='string'||!['password','totp','email'].includes(mode))throw new Error('not_found');
      const password=mode==='password';
      const descriptions={
        password:['Подтвердите действие паролем Velora.','Пароль веб-банка'],
        totp:['Введите свежий код из приложения-аутентификатора.','Код из приложения'],
        email:['Код отправлен на подтверждённую почту.','Код из письма']
      };
      [note.textContent,field.textContent]=descriptions[mode];
      credential.type=password?'password':'text';
      credential.autocomplete=password?'current-password':'one-time-code';
      credential.inputMode=password?'text':'numeric';credential.maxLength=password?128:6;
      if(!password)credential.pattern='[0-9]{6}';
      label.hidden=false;confirmButton.hidden=false;
      credential.focus();
      form.onsubmit=async event=>{
        event.preventDefault();
        if(!active()||confirmButton.disabled)return;
        confirmButton.disabled=true;status.textContent='';
        const focusAtSubmit=focusSeq;
        const result=api(path,'POST',{challenge_id:data.challenge_id,credential:credential.value});
        credential.value='';
        try{
          const {cvv}=await result;
          if(!active())return;
          if(!/^[0-9]{3}$/.test(cvv??''))throw new Error('not_found');
          finish();
          if(!open||!value.isConnected||focusSeq!==focusAtSubmit)return;
          value.textContent=cvv;
          button.textContent='Скрыть CVV';
          codeControl.shown=true;
          codeTimer=setTimeout(clearCode,20000);
        }catch(error){
          if(!active())return;
          const bad=error.message==='mfa_invalid'?'Код не подошёл. Введите новый код из приложения.':error.message==='password_incorrect'?
            (password?'Пароль не подошёл.':'Код не подошёл.'):null;
          fail(bad||notices[error.message]||'Не удалось показать CVV. Откройте показ заново.');
          if(bad){confirmButton.disabled=false;credential.focus();}
          else{label.hidden=true;confirmButton.hidden=true;cancel.focus();}
        }
      };
    }catch(error){
      if(active()){
        note.textContent='Не удалось подтвердить действие.';
        fail(notices[error.message]||'Откройте показ CVV заново.');
      }
    }
  }
  function setOpen(next,{animate=true,focus=true}={}){
    if(open===next||!canReveal)return;
    const hadFocus=inner.contains(document.activeElement);
    motion?.cancel();
    clearTimeout(revealTimer);
    cancelChallenge();
    clearCode();
    codeControl=null;
    open=next;
    // Keep only the visible side in the DOM. A positive scale at all times
    // means nested transforms and old WebViews cannot mirror or cull either face.
    showFace();
    if(open)armDetailsTimeout();
    const reveal=$('card-detail-reveal');
    if(reveal&&wrap.closest('#card-detail-card')){
      reveal.setAttribute('aria-expanded',String(open));
      reveal.textContent=open?'Скрыть реквизиты':'Реквизиты карты';
      if(focus&&hadFocus)reveal.focus({preventScroll:true});
    }
    const side=inner.querySelector('.card-single-face');
    if(animate&&typeof side.animate==='function'&&!matchMedia('(prefers-reduced-motion: reduce)').matches){
      motion=side.animate([{scale:'.84 1',opacity:.8},{scale:'1 1',opacity:1}],
        {duration:185,easing:'cubic-bezier(.2,.72,.24,1)'});
    }
  }
  wrap.toggleDetails=()=>setOpen(!open);
  wrap.hideDetails=()=>setOpen(false,{animate:false,focus:false});
  wrap.hideCode=()=>{focusSeq++;if(codeControl?.shown)clearCode();};
  inner.addEventListener('keydown',e=>{
    if(e.key==='Escape'&&open){e.preventDefault();e.stopPropagation();setOpen(false);}
  });
  showFace();wrap.append(inner);return wrap;
}
function closeCardDetails(){
  cardSeq++;
  const stage=$('card-detail-card'),current=stage.querySelector('.card-flip-wrap');
  current?.hideDetails();
}
function hideCardFace(){
  $('card-detail-card')?.querySelector('.card-flip-wrap')?.hideDetails();
}
window.addEventListener('pagehide',hideCardFace);
window.addEventListener('blur',()=>$('card-detail-card')?.querySelector('.card-flip-wrap')?.hideCode());
document.addEventListener('visibilitychange',()=>{if(document.hidden)hideCardFace();});
function cardVisual(c){
  const theme=['azure','midnight','lilac'].includes(c.design)?c.design:'azure';
  return populateCardFront(element('div',undefined,'card-preview card-tile-visual '+theme),c);
}
function previewCard(){
  const design=$('card-design').value,network=$('card-network').value;
  const c=element('div',undefined,'card-preview '+(['azure','midnight','lilac'].includes(design)?design:'azure'));
  c.id='card-preview';
  populateCardFront(c,{design,network,currency:$('card-currency').value,bank:$('card-bank').value},true);
  const old=$('card-preview');if(old)old.replaceWith(c);return c;
}
function syncCardCurrency(){
  const net=cardNetwork($('card-network').value),sel=$('card-currency'),old=sel.value;
  sel.replaceChildren();
  for(const [value,label] of net.currencies){const o=element('option',label);o.value=value;sel.append(o);}
  if([...sel.options].some(o=>o.value===old))sel.value=old;
  syncIssueBanks();
  previewCard();
}
function syncIssueBanks(){
  const sel=$('card-bank'),old=sel.value,currency=$('card-currency').value,network=$('card-network').value;
  const choices=transferAccounts.filter(a=>a.currency===currency&&(network==='velora'||a.bank==='velora'));
  sel.replaceChildren(...choices.map(a=>new Option(transferBankName(a),a.bank)));
  if(choices.some(a=>a.bank===old))sel.value=old;
  $('issue-card').disabled=!choices.length;
  syncMultiCurrencyOption();
  $('card-network-note').textContent=cardNetwork(network).note+(choices.length?'':' Сначала откройте счёт в этой валюте.');
}
function syncMultiCurrencyOption(){
  const allowed=$('card-bank').value==='velora'&&$('card-network').value==='velora'&&$('card-currency').value==='SIM:VLR';
  $('card-multicurrency-option').hidden=!allowed;$('card-multicurrency').disabled=!allowed;
  if(!allowed)$('card-multicurrency').checked=false;
}
function initCardNew(){
  if(!$('card-network').dataset.ready){
    $('card-network').dataset.ready='1';
    $('card-network').onchange=syncCardCurrency;
    $('card-bank').onchange=()=>{syncMultiCurrencyOption();previewCard();};
    $('card-design').onchange=previewCard;
    $('card-currency').onchange=()=>{syncIssueBanks();previewCard();};
  }
  syncCardCurrency();
}
function openCard(id){
  activeCardId=id;
  show('card-detail');
}
const cardList=$('card-list');
const cardMotion=matchMedia('(prefers-reduced-motion: reduce)');
let cardGesture=null,cardDragClick=false;
function cardTiles(){return [...cardList.querySelectorAll('.card-tile')];}
function cardOffset(tile){
  const rail=cardList.getBoundingClientRect(),card=tile.getBoundingClientRect();
  return getComputedStyle(cardList).direction==='rtl'?card.right-rail.right:card.left-rail.left;
}
function nearestCard(tiles){
  return tiles.reduce((nearest,tile,index)=>Math.abs(cardOffset(tile))<Math.abs(cardOffset(tiles[nearest]))?index:nearest,0);
}
function scrollToCard(tile){
  if(tile)cardList.scrollTo({left:cardList.scrollLeft+cardOffset(tile),behavior:cardMotion.matches?'instant':'smooth'});
}
function updateCardPager(){
  const pager=$('card-pager'),tiles=cardTiles(),count=$('card-count'),index=nearestCard(tiles);
  const label=tiles.length?(index+1)+' / '+tiles.length:'';
  if(count.textContent!==label)count.textContent=label;
  for(const [i,b] of [...pager.querySelectorAll('.vc-dot')].entries())b.setAttribute('aria-pressed',String(i===index));
  const prev=pager.querySelector('.vc-pager-prev'),next=pager.querySelector('.vc-pager-next');
  if(prev)prev.setAttribute('aria-disabled',String(index===0));
  if(next)next.setAttribute('aria-disabled',String(index>=tiles.length-1));
}
function renderCardPager(){
  const pager=$('card-pager'),tiles=cardTiles();
  cardList.classList.toggle('has-multiple-cards',tiles.length>1);
  pager.replaceChildren();pager.hidden=tiles.length<2;
  if(tiles.length<2){updateCardPager();return;}
  function arrow(label,step,icon,cls){
    const b=element('button',icon,'vc-pager-arrow '+cls);b.type='button';b.setAttribute('aria-label',label);
    b.onclick=()=>scrollToCard(tiles[nearestCard(tiles)+step]);
    return b;
  }
  pager.append(arrow('Предыдущая карта',-1,'‹','vc-pager-prev'));
  for(const [i,tile] of tiles.entries()){
    const b=element('button',undefined,'vc-dot');b.type='button';b.setAttribute('aria-label','Карта '+(i+1));b.setAttribute('aria-pressed','false');
    b.onclick=()=>scrollToCard(tile);
    pager.append(b);
  }
  pager.append(arrow('Следующая карта',1,'›','vc-pager-next'));
  updateCardPager();
}
cardList.addEventListener('scroll',updateCardPager,{passive:true});
cardList.addEventListener('keydown',e=>{
  if(e.target!==cardList&&!e.target.closest('.card-tile')||e.ctrlKey||e.altKey||e.metaKey||e.shiftKey)return;
  if(!['ArrowLeft','ArrowRight','Home','End'].includes(e.key))return;
  const tiles=cardTiles();if(tiles.length<2)return;
  const step=(e.key==='ArrowRight'?1:-1)*(getComputedStyle(cardList).direction==='rtl'?-1:1);
  const i=e.key==='Home'?0:e.key==='End'?tiles.length-1:nearestCard(tiles)+step;
  const tile=tiles[Math.max(0,Math.min(tiles.length-1,i))];
  e.preventDefault();
  if(e.target!==cardList)tile.focus({preventScroll:true});
  scrollToCard(tile);
});
cardList.addEventListener('pointerdown',e=>{
  cardDragClick=false;
  if(e.pointerType!=='mouse'||!e.isPrimary||e.button!==0||e.ctrlKey||!e.target.closest('.card-tile')||cardList.scrollWidth<=cardList.clientWidth)return;
  cardGesture={id:e.pointerId,x:e.clientX,y:e.clientY,left:cardList.scrollLeft,dragging:false};
});
window.addEventListener('pointermove',e=>{
  const drag=cardGesture;if(!drag||e.pointerId!==drag.id)return;
  const dx=e.clientX-drag.x,dy=e.clientY-drag.y;
  if(!drag.dragging){
    if(Math.abs(dy)>10&&Math.abs(dy)>Math.abs(dx)){cardGesture=null;return;}
    if(Math.abs(dx)<7||Math.abs(dx)<Math.abs(dy))return;
    drag.dragging=true;
    cardDragClick=true;
    cardList.classList.add('is-card-dragging');
    cardList.setPointerCapture(e.pointerId);
  }
  cardList.scrollLeft=drag.left-dx;
  e.preventDefault();
});
function finishCardGesture(e){
  const drag=cardGesture;if(!drag||(e?.pointerId!==undefined&&e.pointerId!==drag.id))return;
  cardGesture=null;
  if(!drag.dragging)return;
  const tiles=cardTiles();
  const destination=tiles[nearestCard(tiles)];
  cardList.classList.remove('is-card-dragging');
  if(cardList.hasPointerCapture(drag.id))cardList.releasePointerCapture(drag.id);
  scrollToCard(destination);
}
window.addEventListener('pointerup',finishCardGesture);
window.addEventListener('pointercancel',finishCardGesture);
window.addEventListener('blur',finishCardGesture);
cardList.addEventListener('lostpointercapture',finishCardGesture);
cardList.addEventListener('dragstart',e=>{if(cardGesture)e.preventDefault();});
cardList.addEventListener('click',e=>{
  if(!cardDragClick||e.detail===0)return;
  cardDragClick=false;
  e.preventDefault();e.stopImmediatePropagation();
},true);
async function loadCards(){
  const e=epoch,s=++productSeq,list=$('card-list');
  list.setAttribute('aria-busy','true');
  if(!list.children.length)list.append(element('p','Загрузка…','muted vc-loading'));
  try{
    const r=await api('/cards');if(e!==epoch||s!==productSeq)return;
    const items=r.items||[];
    if(list.querySelector('.card-tile')&&JSON.stringify(items)===JSON.stringify(cardsCache))return;
    cardsCache=items;
    const previous=list.scrollLeft;list.replaceChildren();
    if(!cardsCache.length){
      const empty=element('div',undefined,'card-empty');
      const art=element('div',undefined,'vc-empty-deck');art.setAttribute('aria-hidden','true');
      for(let index=0;index<4;index++){
        const card=element('div',undefined,'vc-empty-gold');card.dataset.layer=String(index);
        const hardware=cardHardware();card.append(element('b','velora.'),hardware,element('small','VIRTUAL · SIMULATION'));art.append(card);
      }
      empty.append(art,element('h3','Управляйте покупками с виртуальными картами'),element('p','Выпустите карту для оплаты внутри Velora. Только виртуальные средства.','muted'));
      list.append(empty);
    }else{
      for(const c of cardsCache){
        const b=element('button',undefined,'card-tile');b.type='button';b.setAttribute('aria-label','Открыть карту ···· '+cardNumber(c).last+' · '+cardIssuer(c)+' · '+cardCurrency(c));
        b.dataset.cardId=c.id;
        b.append(cardVisual(c));
        b.onclick=()=>openCard(c.id);
        list.append(b);
      }
    }
    list.scrollLeft=previous;renderCardPager();
  }catch(error){if(e===epoch&&s===productSeq){list.querySelector('.vc-loading')?.remove();msg('card-message',err(error),true);}}
  finally{if(e===epoch&&s===productSeq)list.setAttribute('aria-busy','false');}
}
function styleCardAction(button,kind){
  const paths={transfer:'M4 7h15m-4-4 4 4-4 4M20 17H5m4-4-4 4 4 4',freeze:'M12 3v18M4 7l16 10M4 17 20 7M9 5l3 3 3-3M9 19l3-3 3 3',unfreeze:'M12 3v18M4 7l16 10M4 17 20 7M9 5l3 3 3-3M9 19l3-3 3 3',close:'m6 6 12 12M18 6 6 18'};
  const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path'),badge=element('span',undefined,'vc-action-icon');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('fill','none');svg.setAttribute('stroke','currentColor');svg.setAttribute('stroke-width','1.8');svg.setAttribute('stroke-linecap','round');svg.setAttribute('stroke-linejoin','round');svg.setAttribute('aria-hidden','true');
  path.setAttribute('d',paths[kind]);svg.append(path);badge.append(svg);badge.setAttribute('aria-hidden','true');button.dataset.cardAction=kind;button.prepend(badge);return button;
}
async function loadCardDetail(){
  if(!activeCardId){show('cards');return;}
  const e=epoch,s=++cardSeq;
  const cached=cardsCache.find(card=>card.id===activeCardId);
  hideCardFace();
  const stage=$('card-detail-card');
  if(cached){
    $('card-detail-title').textContent='Карта ···· '+cardNumber(cached).last;
    stage.replaceChildren(flipCard(cached,{interactive:false}));
  }else stage.replaceChildren(element('p','Загрузка…','muted'));
  const reveal=$('card-detail-reveal');reveal.hidden=false;reveal.disabled=true;reveal.onclick=null;reveal.textContent='Реквизиты карты';reveal.setAttribute('aria-expanded','false');reveal.setAttribute('aria-controls','card-detail-face');
  $('card-detail-meta').replaceChildren();$('card-detail-actions').replaceChildren();$('card-detail-history').replaceChildren();msg('card-detail-message');
  try{
    const r=await api('/cards/'+activeCardId);if(e!==epoch||s!==cardSeq)return;
    const c=r.card;
    $('card-detail-title').textContent='Карта ···· '+cardNumber(c).last;
    const card=flipCard(c);
    stage.replaceChildren(card);
    reveal.disabled=!cardNumber(c).raw;
    reveal.onclick=card.toggleDetails;
    reveal.onkeydown=event=>{
      if(event.key==='Escape'&&reveal.getAttribute('aria-expanded')==='true'){
        event.preventDefault();event.stopPropagation();card.hideDetails();
      }
    };
    const meta=$('card-detail-meta');
    for(const [label,value] of [['Банк-эмитент',cardIssuer(c)],['Держатель карты',holderName()],['Платёжная система',cardNetwork(c.network).label],['Валюта',c.multicurrency?'Мультивалютное зачисление':cardCurrency(c)+' · '+cardNetwork(c.network).label],['Статус',cardStatus(c)],['Действует до',new Date(c.expires_at).toLocaleDateString(window.VeloraI18n?window.VeloraI18n.locale():'ru-RU')]]){
      const row=element('div',undefined,'card-meta-row');row.append(element('span',label),element('strong',value));meta.append(row);
    }
    const idRow=element('div',undefined,'card-meta-row card-meta-wide');idRow.append(element('span','ID карты'),element('code',c.identifier));
    const copyId=cardCopyButton('ID карты',c.identifier);idRow.append(copyId);meta.append(idRow);
    const acts=$('card-detail-actions');
    const transfer=action('Перевести',()=>{if(!pending)chooseTransferSource(c.account_id);show('payments');});acts.append(styleCardAction(transfer,'transfer'));
    if(c.status!=='closed'){
      const toggle=action(c.status==='active'?'Заморозить':'Разморозить',async()=>{if(await mutate('/cards/'+c.id+'/status',{status:c.status==='active'?'frozen':'active',version:c.version},toggle,'card-detail-message',false)){await loadCardDetail();await loadCards();}});
      acts.append(styleCardAction(toggle,c.status==='active'?'freeze':'unfreeze'));
      const close=action('Закрыть карту',async()=>{if(!confirm('Закрыть карту навсегда?'))return;if(await mutate('/cards/'+c.id+'/status',{status:'closed',version:c.version},close,'card-detail-message',false)){await loadCardDetail();await loadCards();}});
      acts.append(styleCardAction(close,'close'));
    }
    const hist=$('card-detail-history');
    if(!r.history.length)hist.append(element('p','Операций по счёту карты пока нет.','muted'));
    else for(const x of r.history){
      const n=BigInt(x.amount_minor);
      const sign=n>0n?'+':'';
      const cur=String(x.currency||'SIM:VLR').replace('SIM:','');
      const total=sign+money(x.amount_minor)+' '+cur;
      const label=({transfer:'Перевод',rtgs:'Банковский перевод',grant:'Стартовый грант',daily_grant:'Ежедневный грант',shop_purchase:'Покупка',fx_trade:'Обмен валют',cashback:'Кешбэк',atm_withdraw:'Снятие',atm_deposit:'Возврат'})[x.type]||x.type;
      row(hist,label,dateLabel(x.created_at),total,n>0n);if(typeof homeTransactionIcon==='function')homeTransactionIcon(hist.lastElementChild,x,n);
    }
  }catch(error){if(e===epoch&&s===cardSeq)msg('card-detail-message',err(error),true);}
}
if($('card-new-open'))$('card-new-open').onclick=()=>show('card-new');
if($('card-new-cancel'))$('card-new-cancel').onclick=()=>show('cards');
if($('card-detail-back'))$('card-detail-back').onclick=()=>show('cards');
if($('card-form'))$('card-form').onsubmit=async e=>{
  e.preventDefault();
  const body={design:$('card-design').value,network:$('card-network').value,currency:$('card-currency').value,bank:$('card-bank').value,multicurrency:$('card-multicurrency').checked};
  if(await mutate('/cards',body,$('issue-card'),'card-new-message')){msg('card-message','Карта выпущена.');show('cards');await loadCards();}
};
function syncCompanies(items){productCompanies=items;const sel=$('move-company'),old=sel.value;sel.replaceChildren();for(const c of items){const o=element('option',c.name+' · '+money(c.balance_minor)+' VLR');o.value=c.id;sel.append(o);}if(items.some(c=>c.id===old))sel.value=old;$('company-move-form').hidden=!items.length;if(!items.length)$('company-movements').replaceChildren();else if(!$('company-move-form').closest('section').hidden)loadMovements();}
$('move-direction').onchange=()=>{$('move-recipient-label').hidden=$('move-direction').value!=='payment';};$('move-company').onchange=loadMovements;
async function loadMovements(){const id=$('move-company').value,e=epoch,s=++movementSeq;if(!id)return;try{const r=await api('/companies/'+id+'/movements');if(e!==epoch||s!==movementSeq)return;const list=$('company-movements');list.replaceChildren(element('h3','Операции компании'));if(!r.items.length)list.append(element('p','Нет операций после учреждения.','muted'));for(const x of r.items)row(list,x.direction==='contribution'?'Взнос':'Выплата',dateLabel(x.created_at),(x.direction==='contribution'?'+':'−')+money(x.amount_minor)+' VLR',x.direction==='contribution');}catch(error){if(e===epoch&&s===movementSeq)msg('move-message',err(error),true);}}
$('company-move-form').onsubmit=async e=>{e.preventDefault();if(!account||busy)return;const direction=$('move-direction').value,amount=minor($('move-amount').value),id=$('move-company').value,counterparty=direction==='contribution'?account.id:$('move-recipient').value.trim();if(!amount||!uuid().test(counterparty)||!id){msg('move-message','Проверьте сумму и реквизиты.',true);return;}if(!confirm((direction==='contribution'?'Внести ':'Выплатить ')+money(amount)+' VLR?'))return;if(await mutate('/companies/'+id+'/movements',{direction,counterparty,amount_minor:amount},$('move-submit'),'move-message')){$('move-amount').value='';await refresh();await loadMovements();}};
async function loadBanks(){const e=epoch,s=++productSeq;try{const [q,r,l]=await Promise.all([api('/bank-applications/quote'),api('/bank-applications'),api('/licenses')]);if(e!==epoch||s!==productSeq)return;bankQuote=q;const tariff=$('bank-tariff');tariff.replaceChildren();for(const [title,sub,v] of [['Сбор','Не возвращается',q.fee_minor],['Капитал','Резервируется',q.capital_minor],['Залог','Резервируется',q.collateral_minor],['Всего','Из личного счёта',q.total_minor]])row(tariff,title,sub,money(v)+' VLR');$('bank-review').disabled=false;const list=$('bank-list');list.replaceChildren();if(!r.items.length)list.append(element('p','Заявок пока нет.','muted'));for(const a of r.items){const box=element('div',undefined,'application-item');box.append(element('h3',a.name),element('p',({cancelled:'Отменена · капитал и залог возвращены',rejected:'Отклонена · капитал и залог возвращены',active:'Банк активен · капитал внесён, залог удерживается',under_review:'На рассмотрении · средства зарезервированы'})[a.status],'muted'),element('p','Капитал '+money(a.capital_minor)+' · залог '+money(a.collateral_minor)+' VLR'));if(a.decision_reason)box.append(element('p','Решение: '+a.decision_reason,'muted'));if(a.status==='under_review'){const b=action('Отменить заявку',async()=>{if(!confirm('Вернуть капитал и залог? Сбор не возвращается.'))return;if(await mutate('/bank-applications/'+a.id+'/cancel',undefined,b,'bank-message',false)){await refresh();await loadBanks();}});box.append(b);}list.append(box);}const licenses=$('license-list');licenses.replaceChildren();for(const x of l.items)row(licenses,({card_issuance:'Выпуск карт',deposit:'Депозиты',acquiring:'Эквайринг'})[x.kind]||x.kind,x.institution_id,({active:'Активна',suspended:'Приостановлена',revoked:'Отозвана'})[x.status]);}catch(error){if(e===epoch&&s===productSeq)msg('bank-message',err(error),true);}}
$('bank-form').onsubmit=async e=>{e.preventDefault();if(!bankQuote||busy)return;const name=$('bank-name').value.trim();if(!confirm('Подать заявку «'+name+'»? Всего '+money(bankQuote.total_minor)+' VLR. Сбор не возвращается.'))return;if(await mutate('/bank-applications',{name,tariff_version:bankQuote.version},$('bank-review'),'bank-message')){$('bank-name').value='';await refresh();await loadBanks();}};
