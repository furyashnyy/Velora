'use strict';
let bankQuote=null, productCompanies=[], productPending={}, productSeq=0, movementSeq=0;
Object.assign(errors,{card_not_found:'Карта не найдена.',card_limit:'Можно иметь не более пяти незакрытых карт.',card_version_changed:'Карта изменилась. Обновите список.',card_unavailable:'Карта закрыта, просрочена или недоступна.',license_unavailable:'Лицензия на выпуск недоступна.',company_not_found:'Компания не найдена.',application_not_found:'Заявка не найдена.'});
function element(tag,text,cls){const n=document.createElement(tag);if(text!==undefined)n.textContent=text;if(cls)n.className=cls;return n;}
function action(text,fn){const b=element('button',text,'soft');b.type='button';b.onclick=fn;return b;}
function resetProducts(){productSeq++;movementSeq++;bankQuote=null;productCompanies=[];productPending={};for(const id of ['card-list','bank-list','license-list','bank-tariff','company-movements','move-company'])$(id).replaceChildren();for(const id of ['card-message','bank-message','move-message'])msg(id);for(const id of ['card-form','bank-form','company-move-form'])$(id).reset();$('company-move-form').hidden=true;$('bank-review').disabled=true;$('issue-card').disabled=false;$('move-submit').disabled=false;$('card-preview').className='card-preview azure';$('move-recipient-label').hidden=true;}
async function loadProductView(view){if(!token)return;if(view==='cards')await loadCards();if(view==='bank-applications')await loadBanks();if(view==='business'&&$('move-company').value)await loadMovements();}
async function mutate(path,body,button,message,withKey=true){if(busy)return false;const e=epoch;let key;const fingerprint=JSON.stringify([path,body]);if(withKey){if(productPending[message]&&productPending[message].fingerprint!==fingerprint){msg(message,'Есть операция с неизвестным результатом. Повторите исходный запрос или проверьте историю после нового входа.',true);return false;}if(!crypto?.randomUUID){msg(message,'Нужен HTTPS или localhost.',true);return false;}productPending[message]??={fingerprint,key:crypto.randomUUID()};key=productPending[message].key;}
 busy=true;button.disabled=true;try{await api(path,'POST',body,key);if(e!==epoch)return false;delete productPending[message];msg(message,'Операция выполнена.');return true;}catch(error){if(e!==epoch)return false;if(error.message==='unauthorized'){reset();msg('auth-error','Сессия истекла. Проверьте историю после входа.',true);return false;}if(!['network_error','database_error','rate_limited','busy'].includes(error.message))delete productPending[message];msg(message,err(error),true);return false;}finally{if(e===epoch){busy=false;button.disabled=false;}}}
function fictiPan17(seed){
  const s=String(seed||'velora-sim'),d=[];let h=2166136261;
  for(let i=0;i<s.length;i++){h^=s.charCodeAt(i);h=Math.imul(h,16777619);}
  for(let i=0;i<16;i++){h^=i+1;h=Math.imul(h,16777619);d.push((h>>>0)%10);}
  let luhnSum=0;
  for(let i=0;i<16;i++){let v=d[i];if(i%2===1){v*=2;if(v>9)v-=9;}luhnSum+=v;}
  const L=(10-(luhnSum%10))%10,C=(L+5)%10;
  d.push(C);
  const raw=d.join(''),grouped=raw.slice(0,5)+' '+raw.slice(5,9)+' '+raw.slice(9,13)+' '+raw.slice(13,17);
  const masked=raw.slice(0,5)+' •••• •••• '+raw.slice(13,17);
  const sum17=d.reduce((a,b)=>a+b,0);
  const cvv=String((sum17*3+7)%100000).padStart(5,'0');
  return {raw,grouped,masked,cvv};
}
function cardExpiry(iso){const dt=new Date(iso);if(Number.isNaN(dt.getTime()))return '12/29';return String(dt.getUTCMonth()+1).padStart(2,'0')+'/'+String(dt.getUTCFullYear()).slice(-2);}
async function copyCardField(btn,val,label){
  try{await navigator.clipboard.writeText(val);msg('card-message',label+' скопирован.');}
  catch{msg('card-message','Скопируйте '+label.toLowerCase()+' вручную.',true);}
  const prev=btn.textContent;btn.textContent='Готово ✓';btn.classList.add('is-copied');
  setTimeout(()=>{btn.textContent=prev;btn.classList.remove('is-copied');},1400);
}
function copyRow(label,displayVal,copyVal){
  const row=element('div',undefined,'card-copy-row'),info=element('div'),sm=element('small',label),cd=element('code',displayVal);
  info.append(sm,cd);
  const btn=element('button','Копировать','card-copy-btn');btn.type='button';
  btn.onclick=e=>{e.stopPropagation();copyCardField(btn,copyVal,label);};
  row.append(info,btn);return row;
}
function flipCard(c,onStatus){
  const theme=['azure','midnight','lilac'].includes(c.design)?c.design:'azure';
  const pan=fictiPan17(c.identifier||c.id),exp=cardExpiry(c.expires_at);
  const statusText=({active:'Активна',frozen:'Заморожена',closed:'Закрыта'})[c.status]||c.status;
  const wrap=element('div',undefined,'card-flip-wrap'),inner=element('div',undefined,'card-flip-inner');
  inner.tabIndex=0;inner.setAttribute('role','button');inner.setAttribute('aria-expanded','false');
  inner.setAttribute('aria-label','Открыть данные карты');
  const front=element('div',undefined,'card-preview card-face-front '+theme);
  const fTop=element('div',undefined,'card-front-top');
  fTop.append(element('b','velora.'),element('span',statusText,'card-status-pill'));
  const fBot=element('div',undefined,'card-front-bottom');
  fBot.append(element('small','FictiPAN-17 · НЕ НАСТОЯЩИЕ ДЕНЬГИ'),element('span','Открыть →','card-hint'));
  front.append(fTop,element('div',pan.masked,'card-pan'),fBot);
  const back=element('div',undefined,'card-preview card-face-back '+theme);
  const bHead=element('div',undefined,'card-back-head');
  const bClose=element('button','Свернуть ✕','card-back-close');bClose.type='button';
  bHead.append(element('small','FictiPAN-17 · НЕ НАСТОЯЩАЯ КАРТА'),bClose);
  const grid=element('div',undefined,'card-copy-grid');
  grid.append(copyRow('Срок',exp,exp),copyRow('CVV (5)',pan.cvv,pan.cvv));
  const foot=element('div',undefined,'card-back-foot');
  foot.append(element('small',statusText,'card-back-status'));
  if(c.status!=='closed'&&typeof onStatus==='function'){
    const actions=element('div',undefined,'card-back-actions');
    for(const [label,status] of [[c.status==='active'?'Заморозить':'Разморозить',c.status==='active'?'frozen':'active'],['Закрыть','closed']]){
      const b=element('button',label,'card-back-btn');b.type='button';
      b.onclick=e=>{e.stopPropagation();onStatus(status,b);};
      actions.append(b);
    }
    foot.append(actions);
  }
  back.append(bHead,copyRow('Номер карты',pan.grouped,pan.raw),grid,copyRow('ID карты',c.identifier,c.identifier),foot);
  const setOpen=open=>{wrap.classList.toggle('is-flipped',open);inner.setAttribute('aria-expanded',String(open));};
  inner.onclick=e=>{if(e.target.closest('button'))return;setOpen(!wrap.classList.contains('is-flipped'));};
  inner.onkeydown=e=>{if(e.target!==inner)return;if(e.key==='Enter'||e.key===' '){e.preventDefault();setOpen(!wrap.classList.contains('is-flipped'));}};
  bClose.onclick=e=>{e.stopPropagation();setOpen(false);inner.focus();};
  inner.append(front,back);wrap.append(inner);return wrap;
}
function preview(design){const c=element('div',undefined,'card-preview '+(['azure','midnight','lilac'].includes(design)?design:'azure'));c.append(element('b','velora.'),element('span','VIRTUAL · SIMULATION'),element('strong','FictiPAN-17'),element('small','НЕ НАСТОЯЩИЕ ДЕНЬГИ'));return c;}
async function loadCards(){const e=epoch,s=++productSeq;try{const r=await api('/cards');if(e!==epoch||s!==productSeq)return;const list=$('card-list');list.replaceChildren();if(!r.items.length){list.append(element('p','У вас пока нет карт.','muted'));return;}for(const c of r.items){const box=element('div',undefined,'card-item');box.append(flipCard(c,async(status,btn)=>{if(status==='closed'&&!confirm('Закрыть карту навсегда?'))return;await mutate('/cards/'+c.id+'/status',{status,version:c.version},btn,'card-message',false);if(e===epoch)await loadCards();}));list.append(box);}}catch(error){if(e===epoch&&s===productSeq)msg('card-message',err(error),true);}}
$('reload-cards').onclick=loadCards;$('card-design').onchange=()=>{$('card-preview').className='card-preview '+$('card-design').value;};$('card-form').onsubmit=async e=>{e.preventDefault();if(await mutate('/cards',{design:$('card-design').value},$('issue-card'),'card-message'))await loadCards();};
function syncCompanies(items){productCompanies=items;const sel=$('move-company'),old=sel.value;sel.replaceChildren();for(const c of items){const o=element('option',c.name+' · '+money(c.balance_minor)+' VLR');o.value=c.id;sel.append(o);}if(items.some(c=>c.id===old))sel.value=old;$('company-move-form').hidden=!items.length;if(!items.length)$('company-movements').replaceChildren();else if(!$('company-move-form').closest('section').hidden)loadMovements();}
$('move-direction').onchange=()=>{$('move-recipient-label').hidden=$('move-direction').value!=='payment';};$('move-company').onchange=loadMovements;
async function loadMovements(){const id=$('move-company').value,e=epoch,s=++movementSeq;if(!id)return;try{const r=await api('/companies/'+id+'/movements');if(e!==epoch||s!==movementSeq)return;const list=$('company-movements');list.replaceChildren(element('h3','Операции компании'));if(!r.items.length)list.append(element('p','Нет операций после учреждения.','muted'));for(const x of r.items)row(list,x.direction==='contribution'?'Взнос':'Выплата',dateLabel(x.created_at),(x.direction==='contribution'?'+':'−')+money(x.amount_minor)+' VLR',x.direction==='contribution');}catch(error){if(e===epoch&&s===movementSeq)msg('move-message',err(error),true);}}
$('company-move-form').onsubmit=async e=>{e.preventDefault();if(!account||busy)return;const direction=$('move-direction').value,amount=minor($('move-amount').value),id=$('move-company').value,counterparty=direction==='contribution'?account.id:$('move-recipient').value.trim();if(!amount||!uuid().test(counterparty)||!id){msg('move-message','Проверьте сумму и реквизиты.',true);return;}if(!confirm((direction==='contribution'?'Внести ':'Выплатить ')+money(amount)+' VLR?'))return;if(await mutate('/companies/'+id+'/movements',{direction,counterparty,amount_minor:amount},$('move-submit'),'move-message')){$('move-amount').value='';await refresh();await loadMovements();}};
async function loadBanks(){const e=epoch,s=++productSeq;try{const [q,r,l]=await Promise.all([api('/bank-applications/quote'),api('/bank-applications'),api('/licenses')]);if(e!==epoch||s!==productSeq)return;bankQuote=q;const tariff=$('bank-tariff');tariff.replaceChildren();for(const [title,sub,v] of [['Сбор','Не возвращается',q.fee_minor],['Капитал','Резервируется',q.capital_minor],['Залог','Резервируется',q.collateral_minor],['Всего','Из личного счёта',q.total_minor]])row(tariff,title,sub,money(v)+' VLR');$('bank-review').disabled=false;const list=$('bank-list');list.replaceChildren();if(!r.items.length)list.append(element('p','Заявок пока нет.','muted'));for(const a of r.items){const box=element('div',undefined,'application-item');box.append(element('h3',a.name),element('p',({cancelled:'Отменена · капитал и залог возвращены',rejected:'Отклонена · капитал и залог возвращены',active:'Банк активен · капитал внесён, залог удерживается',under_review:'На рассмотрении · средства зарезервированы'})[a.status],'muted'),element('p','Капитал '+money(a.capital_minor)+' · залог '+money(a.collateral_minor)+' VLR'));if(a.decision_reason)box.append(element('p','Решение: '+a.decision_reason,'muted'));if(a.status==='under_review'){const b=action('Отменить заявку',async()=>{if(!confirm('Вернуть капитал и залог? Сбор не возвращается.'))return;if(await mutate('/bank-applications/'+a.id+'/cancel',undefined,b,'bank-message',false)){await refresh();await loadBanks();}});box.append(b);}list.append(box);}const licenses=$('license-list');licenses.replaceChildren();for(const x of l.items)row(licenses,({card_issuance:'Выпуск карт',deposit:'Депозиты',acquiring:'Эквайринг'})[x.kind]||x.kind,x.institution_id,({active:'Активна',suspended:'Приостановлена',revoked:'Отозвана'})[x.status]);}catch(error){if(e===epoch&&s===productSeq)msg('bank-message',err(error),true);}}
$('bank-form').onsubmit=async e=>{e.preventDefault();if(!bankQuote||busy)return;const name=$('bank-name').value.trim();if(!confirm('Подать заявку «'+name+'»? Всего '+money(bankQuote.total_minor)+' VLR. Сбор не возвращается.'))return;if(await mutate('/bank-applications',{name,tariff_version:bankQuote.version},$('bank-review'),'bank-message')){$('bank-name').value='';await refresh();await loadBanks();}};
