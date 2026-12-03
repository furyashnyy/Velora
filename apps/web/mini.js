'use strict';
(async () => {
 const $=id=>document.getElementById(id), tg=window.Telegram?.WebApp;
 let token=null,deadline=0,expiry=null,view='home',generation=0,busy=false,recovering=false,adminSection='overview';
 let initData=tg?.initData||'';
 if(!initData){try{initData=JSON.parse(sessionStorage.getItem('velora.mini.handoff')||'null')?.init_data||''}catch{}}
 let telegramId='';try{const id=JSON.parse(new URLSearchParams(initData).get('user')||'null')?.id;if(Number.isSafeInteger(id)&&id>0)telegramId=String(id);}catch{}
 const namespace=encodeURIComponent(telegramId);
 const STORE='velora.mini.session.'+namespace, SIGNED_OUT='velora.mini.signed-out.'+namespace;
 const requestedView=new URLSearchParams(location.search).get('view');
 const adminMode=requestedView==='admin', fastPayMode=requestedView==='fast-pay';
 let userPage=0,userQuery='',selectedUser=null,auditPage=0,bankPage=0,bankQuery='',selectedBank=null,applicationPage=0,ticketPage=0,ticketQuery='',selectedTicket=null,renderedAdminKey='';
 let userStatus='all',ticketStatus='all',applicationStatus='all',auditKind='all',auditQuery='';
 const adminUserFilters=[['all','Все'],['active','Активные'],['suspended','Заблокированы'],['unverified','Почта не подтверждена'],['pending_deletion','Ожидают удаления'],['deleted','Удалённые']];
 const adminTicketFilters=[['all','Все'],['unassigned','Без исполнителя'],['open','Открытые'],['closed','Закрытые']];
 const adminApplicationFilters=[['all','Все'],['under_review','На рассмотрении'],['active','Одобренные'],['rejected','Отклонённые'],['cancelled','Отменённые']];
 const adminAuditFilters=[['all','Все'],['user','Пользователи'],['bank','Банки'],['system','Система']];
 const adminTitles={overview:'Обзор',users:'Пользователи',banks:'Банки',finance:'Финансы',jobs:'Система',audit:'Журнал действий',schema:'Система',applications:'Заявки на банки',bankCreate:'Создание банка',catalog:'Продукты и тарифы','payment-tariffs':'Тарифы платежей',support:'Поддержка'};
 const adminDescriptions={overview:'Состояние финансовой платформы',users:'Аккаунты и управление доступом',banks:'Банки, лицензии и продукты',finance:'Деньги и операции по валютам',jobs:'Фоновые задачи и обслуживание',audit:'Кто и что изменил',schema:'Версия и состояние базы данных',applications:'Проверка заявок и решений',bankCreate:'Регистрация с капиталом и резервами',catalog:'Действующие условия финансовых продуктов','payment-tariffs':'Комиссии продавца для Fast Pay и оплаты картой',support:'Обращения клиентов и ответы'};
 const licenseNames={active:'Действует',suspended:'Приостановлена',revoked:'Отозвана'};
 const licenseKinds={deposit:'Приём депозитов',card_issuance:'Выпуск карт',banking:'Банковская деятельность',settlement:'Расчёты',lending:'Кредитование',payment:'Платежи',acquiring:'Эквайринг',fx:'Обмен валют'};
 const roleNames={analyst:'Аналитик',product_manager:'Менеджер продуктов'};
 const staffNames={active:'Активен',invited:'Приглашён',revoked:'Отозван',declined:'Отказался'};
 const auditNames={edit_user:'Изменение профиля',edit_bank:'Изменение банка',edit_staff:'Изменение сотрудника',edit_product:'Изменение продукта',edit_policy:'Изменение денежной политики',edit_license:'Изменение лицензии',balance:'Корректировка баланса',create_bank:'Создание банка',review_bank:'Решение по заявке',catalog:'Изменение продукта или тарифа',card:'Изменение статуса карты',role:'Изменение игровой роли',support:'Действие поддержки',system_request:'Запрошено обслуживание',system_completed:'Обслуживание выполнено'};
 const countValue=v=>String(v??'—');
 const optionalMoney=(v,c)=>typeof v==='string'?amount(v,c):'—';
 const majorInput=v=>{const n=BigInt(v);return String(n/100n)+'.'+String(n%100n).padStart(2,'0');};
 const minorInput=v=>{const s=v.trim().replace(',','.');if(!/^\d{1,17}(?:\.\d{1,2})?$/.test(s))return null;const [whole,fraction='']=s.split('.');return String(BigInt(whole)*100n+BigInt(fraction.padEnd(2,'0')));};
 const adminLabels={revoke_sessions:'Завершить все сессии',revoke_mini:'Завершить сессии Mini App',revoke_keys:'Отозвать API-ключи',revoke_all:'Отозвать все доступы',suspend:'Заблокировать аккаунт',unsuspend:'Разблокировать аккаунт'};
 const fullBank=document.body.dataset.fullBank==='true';
 function scheduleExpiry(){clearTimeout(expiry);const remain=deadline-Date.now();if(remain<=0){end(messages.unauthorized);return;}expiry=setTimeout(scheduleExpiry,Math.min(remain,2147483647));}
 function signedOut(){try{return localStorage.getItem(SIGNED_OUT)==='1'}catch{return false}}
 function setSignedOut(value){try{if(value)localStorage.setItem(SIGNED_OUT,'1');else localStorage.removeItem(SIGNED_OUT)}catch{}}
 async function persist(){if(!token||!telegramId)return false;return window.VeloraMiniStore.put(STORE,JSON.stringify({token,deadline,view}));}
 async function forget(){try{sessionStorage.removeItem('velora.mini.handoff')}catch{}await Promise.all([window.VeloraMiniStore.clear(STORE),window.VeloraMiniStore.clear('velora.mini.bank.'+namespace)]);}
 async function stored(){if(!telegramId)return null;try{const s=JSON.parse(await window.VeloraMiniStore.read(STORE)||'null');if(s&&/^vmini_[a-f0-9]{64}$/.test(s.token)&&Number.isSafeInteger(s.deadline)&&s.deadline>Date.now()&&s.deadline<=Date.now()+2592000000)return s}catch{}return null}
 const titles={home:'Счета',history:'История операций',notifications:'Уведомления',cards:'Виртуальные карты',admin:'Админ-панель'};
 const names={admin_balance_credit:'Административное пополнение',admin_balance_debit:'Административное списание',transfer:'Перевод',grant:'Стартовый грант',daily_grant:'Ежедневный грант',rtgs:'Межбанковский перевод',payment_hold:'Резерв оплаты',payment_capture:'Оплата',payment_refund:'Возврат',shop_purchase:'Покупка',cashback:'Кешбэк',fx_trade:'Валютная сделка',support_reply:'Ответ поддержки',money_requested:'Запрос денег',money_request_paid:'Запрос оплачен'};
 const messages={smtp_unavailable:'Сервис отправки почты временно недоступен. Повторите позже.',email_verification_required:'Подтвердите адрес электронной почты.',unauthorized:'Сессия или данные входа истекли. Закройте Mini App и откройте снова.',mini_not_enabled:'Доступ не включён. В веб-банке откройте профиль → Telegram и разрешите Mini App.',mini_not_linked:'Этот Telegram не привязан к аккаунту Velora. Привяжите его в веб-банке: Профиль → Telegram.',mini_disabled:'Mini App не настроен сервером.',mini_replay:'Этот запуск уже использован. Закройте Mini App и откройте снова.',rate_limited:'Слишком много попыток. Попробуйте позже.',duplicate:'Этот Telegram уже привязан к аккаунту Velora. Войдите в него.',username_unavailable:'Это имя уже занято. Выберите другое.',invalid_action:'Имя: 3–32 латинских строчных символа, цифры или _.',database_error:'Сервис временно недоступен.'};
 Object.assign(messages,{ separate_reviewer_required:'Создатель банка и администратор, утверждающий заявку, должны быть разными пользователями.',card_unavailable:'Карта закрыта, истекла или ограничена лицензией.',invalid_reason:'Укажите причину от 5 до 500 символов.',invalid_amount:'Введите допустимую сумму с точностью до двух знаков.',insufficient_funds:'Недостаточно средств.',insufficient_bank_reserves:'Недостаточно резервов банка.',reserve_mapping_missing:'Для этой валюты и банка не настроены резервы.',tariff_changed:'Тариф изменился. Обновите данные.',idempotency_conflict:'Этот запрос уже использован для другой операции.',limit:'Достигнут лимит.',invalid_policy:'Проверьте ставки: депозитная не выше ключевой, кредитная не ниже ключевой, все значения от 0 до 100%. Причина — от 5 до 500 символов.',invalid_username:'Имя: от 3 до 32 строчных латинских букв, цифр или _.',invalid_bank_name:'Название: от 3 до 64 символов.',bank_name_unavailable:'Банк с таким названием уже существует или ожидает регистрации.',invalid_license:'Этот статус лицензии нельзя изменить.',email_required:'Удаление email не разрешено. Укажите новый адрес.',account_suspended:'Аккаунт заблокирован администратором.',forbidden:'Ваш Telegram ID не имеет административного доступа.',protected_admin:'Нельзя отзывать доступ другого администратора.',not_found:'Аккаунт не найден.',confirmation_required:'Подтвердите действие.',email_unavailable:'Этот адрес уже привязан к другому аккаунту.',request_timeout:'Сервер не ответил вовремя. Повторите запрос.',network_error:'Не удалось связаться с сервером.',invalid_response:'Сервер вернул некорректный ответ.',state_changed:'Состояние изменилось. Повторите запрос.',server_error:'Ошибка сервера.',invalid_email:'Введите корректный email.'});
 const say=e=>(messages[e.message]||'Ошибка запроса.')+(typeof e.requestId==='string'&&/^[a-f0-9-]{36}$/i.test(e.requestId)?' · ID: '+e.requestId:'');
 const pageEvent=page=>{if(token)request('page-event',{page}).catch(()=>{});};
 Object.assign(auditNames,{owner_recovery_issued:'Выпущен резервный код входа',owner_recovery_used:'Вход по резервному коду'});
 function renderAdminRecovery(box){
  const card=node('section',null,'admin-recovery-card');
  card.append(node('h3','Резервный вход'),node('p','Одноразовый код на 30 секунд для твоего подтверждённого аккаунта. Работает без почты.','muted'));
  const button=adminButton('Создать код',async()=>{
   if(busy||button.disabled)return;
   button.disabled=true;const start=performance.now();out.replaceChildren();status.textContent='';
   try{
    const d=await request('admin/recovery',{confirm:true});
    if(!card.isConnected)return;
    if(!/^V-[a-f0-9]{24}$/.test(d.code)||d.expires_in!==30)throw Error('invalid_response');
    adminCopyList(out,[['Резервный код',d.code]]);
    const update=()=>{
     if(!card.isConnected){out.replaceChildren();return;}
     const left=Math.max(0,Math.ceil((start+30000-performance.now())/1000));
     if(!left){out.replaceChildren();status.textContent='Код истёк.';button.disabled=false;return;}
     status.textContent='Осталось '+left+' с. В браузере выбери «Войти с резервным кодом».';
     setTimeout(update,250);
    };
    update();
   }catch(e){if(card.isConnected){status.textContent=say(e);button.disabled=false;}}
  },'secondary');
  const out=node('div'),status=node('p',null,'muted');
  status.setAttribute('role','status');
  card.append(button,out,status);box.append(card);
 }

 const node=(tag,text,cls)=>{const x=document.createElement(tag);if(text!=null)x.textContent=String(text);if(cls)x.className=cls;return x;};
 const locale=()=>window.VeloraI18n?window.VeloraI18n.locale():'ru-RU';
 const date=s=>{const d=new Date(s);return Number.isNaN(d.getTime())?'Дата недоступна':d.toLocaleString(locale());};
 const code=s=>String(s||'').replace(/^SIM:/,'');
 const amount=(n,c)=>{if(typeof n!=='string'||! /^-?\d{1,40}$/.test(n))throw Error('invalid_amount');const v=BigInt(n),a=v<0n?-v:v;const en=locale()==='en-US';return (v<0n?'−':'')+(a/100n).toLocaleString(locale())+(en?'.':',')+String(a%100n).padStart(2,'0')+' '+code(c);};
 function lock(v){busy=v;for(const b of document.querySelectorAll('button:not(#theme):not(#close)'))b.disabled=v||b.dataset.permanentDisabled==='1';}
 async function request(path,body,credential=token){
  const controller=new AbortController(),timeout=setTimeout(()=>controller.abort(),(path==="email"||path.startsWith("admin/users/"))&&body!==undefined?35000:15000);
  const options={cache:'no-store',credentials:'omit',headers:{'Accept':'application/json'},redirect:'error',signal:controller.signal};
  if(credential)options.headers.Authorization='Bearer '+credential;
  if(body!==undefined){options.method='POST';options.headers['Content-Type']='application/json';options.body=JSON.stringify(body);}
  try{
   const r=await fetch('/api/v1/mini/'+path,options);let d;const id=r.headers?.get?.('x-request-id')||'';
   try{d=await r.json()}catch{const e=Error('invalid_response');e.requestId=id;throw e;}
   if(!r.ok){const e=Error(d.error||'server_error');e.requestId=id;throw e;}return d;
  }catch(e){if(e.name==='AbortError')throw Error('request_timeout');if(e instanceof TypeError)throw Error('network_error');throw e;}finally{clearTimeout(timeout);}
 }
 function end(message){
  ++generation;token=null;adminSection='overview';deadline=0;clearTimeout(expiry);if(!adminMode)forget();
  document.querySelectorAll('#navigation [data-view]').forEach(b=>{b.hidden=b.id==='admin-nav';});
  $('admin-nav').hidden=true;$('navigation').classList.remove('has-admin');
  $('content').replaceChildren();$('welcome').textContent='Личный кабинет';$('message').textContent='';$('freshness').textContent='';$('signed').hidden=true;$('navigation').hidden=true;view='home';
  const gate=$('email-gate');if(gate)gate.hidden=true;
  $('entry').hidden=false;$('connect').hidden=adminMode||!initData;$('register-box').hidden=true;$('register-label').hidden=true;$('open-web').hidden=true;$('close').hidden=!tg;$('entry-status').textContent=message;document.body.classList.add('entry-mode');lock(false);
 }
 function theme(dark){document.body.classList.toggle('dark',dark);try{tg?.setHeaderColor?.(dark?'#10141c':'#f1f3f7');tg?.setBackgroundColor?.(dark?'#10141c':'#f1f3f7');}catch{}}
 let storedTheme=null;try{storedTheme=localStorage.getItem('velora-theme')}catch{}theme(storedTheme!=='light');$('theme').onclick=()=>{const dark=!document.body.classList.contains('dark');theme(dark);try{localStorage.setItem('velora-theme',dark?'dark':'light')}catch{}};
 function row(title,detail,sum,sign){const r=node('div',null,'row'),l=node('div');l.append(node('strong',title),node('small',detail));r.append(l);if(sum)r.append(node('span',sum,'amount '+(sign||'')));return r;}
 function render(d){const box=$('content');box.replaceChildren();if(d.simulation!==true)throw Error('invalid_response');
  if(view==='home'){
   $('welcome').textContent='Личный кабинет · '+d.username;
   for(const a of d.accounts||[]){const item=node('div',null,'account');item.append(node('div',code(a.currency)+' · '+a.bank,'label'),node('div',amount(a.balance_minor,a.currency),'balance'));box.append(item);}
   box.append(row('Непрочитанные уведомления','Перейдите в раздел уведомлений',String(d.unread??0)));
  }else if(view==='history'){
   for(const a of d.items||[])box.append(row(names[a.kind]||a.kind,date(a.created_at)+' · '+a.bank,amount(a.amount_minor,a.currency),BigInt(a.amount_minor)<0n?'negative':'positive'));
  }else if(view==='notifications'){
   box.append(node('p',String(d.unread??0)+' непрочитанных · последние 30 дней','muted'));
   for(const a of d.items||[])box.append(row((a.read?'':'Новое · ')+(names[a.kind]||a.kind),date(a.created_at),a.amount_minor==null?'':amount(a.amount_minor,a.currency)));
  }else if(view==='cards'){
   const designs={azure:'Azure',midnight:'Midnight',lilac:'Lilac'},statuses={active:'Активна',frozen:'Заморожена',closed:'Закрыта'};
   for(const a of d.items||[])box.append(row('Velora '+(designs[a.design]||a.design),(statuses[a.status]||a.status)+' · до '+date(a.expires_at)));
  }
  if(!box.children.length)box.append(node('p','Нет данных.','muted'));
  $('freshness').textContent='Данные на '+date(d.as_of);
 }
 function adminButton(label,fn,cls='secondary'){
  const b=node('button',label,cls);b.type='button';b.onclick=fn;return b;
 }
 let adminFieldId=0;
 function adminField(form,label,value,opts={}){
  if(opts.options){
   const group=node('fieldset',null,'admin-choice-group');
   group.append(node('legend',label));
   const options=node('div',null,'admin-choices'),name='admin-choice-'+(++adminFieldId);
   for(const [key,text] of opts.options){
    const option=node('label'),input=node('input');input.type='radio';input.name=name;
    input.value=key;input.checked=String(value??'')===key;input.required=opts.required!==false;
    input.disabled=opts.disabled===true;
    option.append(input,node('span',text));options.append(option);
   }
   group.append(options);if(opts.help)group.append(node('small',opts.help));form.append(group);
   return {get value(){return options.querySelector('input:checked')?.value??'';}};
  }
  const wrap=node('label',null,'admin-field');wrap.append(node('span',label));
  const input=node('input');input.type=opts.type||'text';if(opts.maxLength)input.maxLength=opts.maxLength;
  if(opts.min!==undefined)input.min=String(opts.min);if(opts.max!==undefined)input.max=String(opts.max);
  if(opts.step!==undefined)input.step=String(opts.step);
  input.value=value??'';input.required=opts.required!==false;input.disabled=opts.disabled===true;
  wrap.append(input);if(opts.help)wrap.append(node('small',opts.help));form.append(wrap);return input;
 }
 function adminForm(box,title,description,inline=false,actionLabel=title){
  const form=node('form',null,'admin-form');
  const section=node(inline?'section':'dialog',null,inline?'admin-editor-inline':'admin-editor');
  const heading=node('h3',title,'admin-editor-title');heading.id='admin-editor-'+(++adminFieldId);
  section.setAttribute('aria-labelledby',heading.id);
  const header=node('header',null,'admin-editor-head');
  header.append(heading);section.append(header,form);
  if(description)form.append(node('p',description,'muted'));
  if(!inline){
   section.dataset.adminEditor='';
   const close=adminButton('Закрыть',()=>section.close(),'secondary admin-editor-close');header.append(close);
   section.addEventListener('cancel',e=>{if(busy)e.preventDefault();});
   box.append(adminActionRow(actionLabel,'Открыть форму',()=>{if(!busy)section.showModal();}));
   const alert=node('p',null,'admin-editor-alert');alert.setAttribute('role','alert');form.append(alert);
  }
  box.append(section);return form;
 }
 function adminNotice(message){
  const alert=document.querySelector('dialog[data-admin-editor][open] .admin-editor-alert');
  if(alert)alert.textContent=message;
  else $('message').textContent=message;
 }
 const adminDetailSelection=new Map();
 function adminDetailPanels(box,key,items){
  const tabs=node('div',null,'admin-detail-tabs');
  tabs.setAttribute('role','tablist');tabs.setAttribute('aria-label','Разделы карточки');
  const panels=node('div',null,'admin-detail-panels'),views={},buttons=[];
  const set=(index,focus=false)=>{
   const chosen=items[index][0];adminDetailSelection.delete(key);adminDetailSelection.set(key,chosen);
   if(adminDetailSelection.size>64)adminDetailSelection.delete(adminDetailSelection.keys().next().value);
   for(let i=0;i<items.length;i++){
    const active=i===index;buttons[i].setAttribute('aria-selected',String(active));buttons[i].tabIndex=active?0:-1;
    views[items[i][0]].hidden=!active;
   }
   if(focus)buttons[index].focus();
  };
  items.forEach(([id,label],i)=>{
   const b=adminButton(label,()=>set(i),'admin-detail-tab');buttons.push(b);
   b.id='detail-tab-'+id;b.setAttribute('role','tab');b.setAttribute('aria-controls','detail-panel-'+id);
   b.onkeydown=e=>{
    const goal=({ArrowLeft:(i+items.length-1)%items.length,ArrowRight:(i+1)%items.length,Home:0,End:items.length-1})[e.key];
    if(goal==null)return;e.preventDefault();set(goal,true);
   };
   const panel=node('section',null,'admin-detail-panel');panel.id='detail-panel-'+id;
   panel.setAttribute('role','tabpanel');panel.setAttribute('aria-labelledby',b.id);panel.tabIndex=0;
   tabs.append(b);panels.append(panel);views[id]=panel;
  });
  box.append(tabs,panels);
  set(Math.max(0,items.findIndex(([id])=>id===adminDetailSelection.get(key))));return views;
 }
 function adminCopyList(box,items){
  const list=node('dl',null,'admin-copy-list');
  const status=node('p',null,'admin-copy-status');status.setAttribute('role','status');
  for(const [label,value] of items){
   const item=node('div',null,'admin-copy-row'),name=node('dt',label),data=node('dd');
   if(value==null||value==='')data.append(node('span','Не указан'));
   else{
    const code=node('span',String(value),'admin-copy-value');
    const fallback=node('input',null,'admin-copy-fallback');fallback.hidden=true;fallback.readOnly=true;
    fallback.value=String(value);fallback.setAttribute('aria-label',label+' для ручного копирования');
    const copy=adminButton('',async()=>{
     try{await navigator.clipboard.writeText(String(value));if(!list.isConnected)return;fallback.hidden=true;status.textContent=label+': скопировано.';}
     catch{if(!list.isConnected)return;fallback.hidden=false;fallback.focus({preventScroll:true});fallback.select();status.textContent='Скопируйте выделенный текст вручную.';}
    },'admin-copy-button');
    copy.setAttribute('aria-label','Копировать: '+label);copy.title='Копировать: '+label;
    copy.append(adminIcon('copy'));data.append(code,copy,fallback);
   }
   item.append(name,data);list.append(item);
  }
  box.append(list,status);
 }
 function saveForm(form,label,fn){
  const submit=node('button',label,'primary admin-save');submit.type='submit';form.append(submit);
  form.onsubmit=e=>{e.preventDefault();if(!busy){const alert=form.querySelector('.admin-editor-alert');if(alert)alert.textContent='';fn();}};
 }
 async function confirmAdmin(question){
  return new Promise(resolve=>{if(typeof tg?.showConfirm==='function'){try{tg.showConfirm(question,resolve);return}catch{}}resolve(window.confirm(question));});
 }
 async function adminSave(path,payload,question){
  if(busy||!token||view!=='admin')return;
  const before=generation;
  if(!await confirmAdmin(question)||busy||generation!==before||!token)return;
  lock(true);
  try{
   const d=await request(path,{...payload,confirm:true});
   if(path==='admin/banks'&&d.institution_id){adminSection='banks';selectedBank=d.institution_id;}
   await load('admin');
   $('message').textContent=d.email_changed?(d.telegram_only?'Адрес изменён. Пользователь должен подтвердить его в Mini App.':d.email_sent?'Адрес изменён. Код подтверждения отправлен.':'Адрес изменён, но письмо не отправлено. Пользователь может повторно запросить код при регистрации с текущим паролем.'):'Изменения сохранены.';
  }catch(e){adminNotice(say(e));}
  finally{lock(false);}
 }
 const adminIcons={
  overview:'M3 3h7v7H3z M14 3h7v4h-7z M3 14h7v7H3z M14 11h7v10h-7z',
  users:'M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2 M13 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0 M22 21v-2a4 4 0 0 0-3-4 M16 3a4 4 0 0 1 0 8',
  banks:'m2 9 10-6 10 6 M3 9h18 M5 10v8 M12 10v8 M19 10v8 M3 21h18',
  finance:'M3 3v18h18 M7 16l5-5 3 3 6-7',
  jobs:'M3 6h18 M3 12h18 M3 18h18 M8 4v4 M16 10v4 M10 16v4',
  audit:'M5 3h14v18H5z M9 8h6 M9 12h6 M9 16h6',
  copy:'M8 8h12v12H8z M16 8V4H4v12h4',
  refresh:'M20 7v5h-5 M4 17v-5h5 M6 7a7 7 0 0 1 12-1l2 3 M4 15l2 3a7 7 0 0 0 12-1'
 };
 function adminIcon(name){
  const n='http://www.w3.org/2000/svg',svg=document.createElementNS(n,'svg'),path=document.createElementNS(n,'path');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');path.setAttribute('d',adminIcons[name]);svg.append(path);return svg;
 }
 function adminGo(id,reset){
  if(busy)return;
  selectedUser=null;selectedBank=null;selectedTicket=null;adminSection=id;
  if(reset)reset();
  load('admin');
 }
 function adminNav(box){
  const nav=node('div',null,'admin-tabs');nav.setAttribute('role','navigation');nav.setAttribute('aria-label','Разделы управления');
  for(const [id,label] of [['overview','Обзор'],['users','Пользователи'],['banks','Банки'],['finance','Финансы'],['jobs','Система'],['audit','Журнал']]){
   const active=adminSection===id||id==='jobs'&&['schema','support'].includes(adminSection)||id==='banks'&&['applications','bankCreate'].includes(adminSection)||id==='finance'&&adminSection==='catalog';
   const b=adminButton('',()=>{if(adminSection!==id||selectedUser||selectedBank||selectedTicket)adminGo(id);},'admin-tab');
   b.append(adminIcon(id),node('span',label));
   if(active)b.setAttribute('aria-current','page');
   nav.append(b);
  }box.append(nav);
 }
 function adminFilter(box,label,items,value,change){
  const group=node('div',null,'admin-filter');group.setAttribute('role','group');group.setAttribute('aria-label',label);
  for(const [key,text] of items){
   const b=adminButton(text,()=>{if(!busy&&value!==key)change(key);},'admin-filter-chip');
   b.setAttribute('aria-pressed',String(value===key));group.append(b);
  }
  box.append(group);
 }
 function adminQuickLink(label,count,detail,go){
  const b=adminButton('',go,'admin-quick-link'),data=node('span',null,'admin-identity');
  data.append(node('strong',label),node('small',detail));b.append(data,node('span',countValue(count),'admin-queue-count'),node('span','›','admin-chevron'));return b;
 }
 function adminAuditSnapshot(box,items){
  // Include only non-identifying summary fields. Never export actor IDs, names, targets,
  // search queries, reasons or raw request/result payloads.
  const snapshot=JSON.stringify(items.map(e=>({time:e.created_at,action:e.action,target_kind:e.target_kind})),null,2);
  const wrap=node('div',null,'admin-audit-export');
  const copy=adminButton('Скопировать сводку страницы',async()=>{
   try{
    await navigator.clipboard.writeText(snapshot);
    if(wrap.isConnected)notice.textContent='Сводка скопирована.';
   }catch{
    if(!wrap.isConnected)return;
    fallback.hidden=false;fallback.focus({preventScroll:true});fallback.select();
    notice.textContent='Копирование недоступно. Скопируйте выделенный текст вручную.';
   }
  },'secondary');
  const notice=node('p','Без имён, идентификаторов и причин. Только записи текущей страницы.','admin-audit-export-note');
  notice.setAttribute('role','status');
  const fallback=node('textarea');fallback.hidden=true;fallback.readOnly=true;fallback.rows=5;
  fallback.setAttribute('aria-label','Сводка записей');fallback.value=snapshot;
  wrap.append(copy,notice,fallback);box.append(wrap);
 }
 function adminShowTargetAudit(kind,id){
  adminGo('audit',()=>{auditKind=kind;auditQuery=id;auditPage=0;});
 }
 function adminAuditRow(event){
  const e=event,block=node('details',null,'admin-audit-event'),summary=node('summary');
  const label=adminLabels[e.action]||auditNames[e.action]||e.action;
  const target=(e.target_kind==='bank'?'Банк · ':e.target_kind==='system'?'Система · ':'@')+e.username;
  const identity=node('span',null,'admin-identity');
  identity.append(node('strong',label),node('small',target+' · '+date(e.created_at)));
  summary.append(identity,node('span','›','admin-chevron'));
  const info=node('div',null,'admin-audit-details');
  info.append(row('Администратор',null,e.actor));
  if(e.target_id)info.append(row('Объект',e.target_id));
  const why=e.fields?.reason||e.fields?.request?.reason;
  if(why)info.append(row('Причина',why));
  if(e.source===0)for(const [k,name] of [['sessions','Сессии банка'],['mini_sessions','Сессии Mini App'],['api_keys','Ключи API']])info.append(row(name,null,countValue(e.fields?.[k]??0)));
  const result=e.fields?.result;
  if(e.action==='system_completed'&&result){
   const counts=[['Обработано задач',Array.isArray(result.ran)?result.ran.length:null],['Истёкшие сессии',result.sessions],['Обезличенные аккаунты',result.accounts]];
   for(const [name,value] of counts)if(value!=null)info.append(row(name,null,countValue(value)));
  }
  if(e.fields?.result?.status)info.append(row('Результат',null,({open:'Обращение открыто',closed:'Обращение закрыто',active:'Активен',frozen:'Заморожен',approved:'Одобрено',rejected:'Отклонено'})[e.fields.result.status]||e.fields.result.status));
  if(e.action==='support'&&e.fields?.request?.ticket_id)info.append(adminButton('Открыть обращение',()=>adminGo('support',()=>{selectedTicket=e.fields.request.ticket_id;}),'secondary admin-audit-link'));
  if(e.target_kind==='user'&&e.target_id)info.append(adminButton('Открыть профиль',()=>adminGo('users',()=>{selectedUser=e.target_id;}),'secondary admin-audit-link'));
  if(e.target_kind==='bank'&&e.target_id&&e.action!=='review_bank')info.append(adminButton('Открыть банк',()=>adminGo('banks',()=>{selectedBank=e.target_id;}),'secondary admin-audit-link'));
  block.append(summary,info);return block;
 }
 function adminPager(box,page,total,size,change){
  const pager=node('div',null,'admin-pagination');const prev=adminButton('Назад',()=>change(page-1));prev.dataset.permanentDisabled=page===0?'1':'0';
  const next=adminButton('Далее',()=>change(page+1));next.dataset.permanentDisabled=(page+1)*size>=total?'1':'0';
  pager.append(prev,node('span','Стр. '+(page+1)+' из '+Math.max(1,Math.ceil(total/size)),'muted'),next);box.append(pager);
 }
 function adminSearch(box,query,placeholder,change){
  const form=node('form',null,'admin-search');const input=node('input');input.type='search';input.placeholder=placeholder;input.setAttribute('aria-label',placeholder);input.maxLength=128;input.value=query;
  const search=node('button','Найти','primary');search.type='submit';form.append(input,search);form.onsubmit=e=>{e.preventDefault();change(input.value.trim());};box.append(form);
 }
 function adminMetricList(box,title,items){
  if(title)box.append(node('h2',title,'admin-section-title'));
  const list=node('div',null,'admin-list');
  for(const [label,value,description] of items)list.append(row(label,description||'',countValue(value)));
  box.append(list);
 }
 function adminKpis(box,items){
  const grid=node('div',null,'admin-kpis');
  for(const [label,value] of items){const item=node('div',null,'admin-kpi');item.append(node('small',label),node('strong',value??'—'));grid.append(item);}box.append(grid);
 }
 function adminActionRow(label,description,fn,danger=false){
  const b=adminButton('',fn,'admin-operation'+(danger?' admin-danger':''));const text=node('span',null,'admin-identity');text.append(node('strong',label),node('small',description));b.append(text,node('span','›','admin-chevron'));return b;
 }
 function renderAdmin(d){
  const content=$('content');content.replaceChildren();
  const userDetail=adminSection==='users'&&selectedUser!==null,tariffs=adminSection==='payment-tariffs';
  if(!userDetail&&!tariffs)adminNav(content);
  let box=node('section',null,'admin-workspace'+(userDetail||tariffs?' admin-focus-workspace':''));content.append(box);
  if(userDetail)box.append(adminButton('‹ Назад к списку',()=>{selectedUser=null;load('admin')},'admin-back admin-filled-back'));
  if(tariffs)box.append(adminButton('‹ Финансы',()=>adminGo('finance'),'admin-back admin-filled-back'));
  const heading=node('div',null,'admin-section-head');const title=node('div'),h2=node('h2',userDetail?'Управление пользователем':adminTitles[adminSection]);h2.tabIndex=-1;
  title.append(h2);if(!userDetail)title.append(node('p',adminDescriptions[adminSection],'muted'));
  heading.append(title);if(!userDetail){const refresh=adminButton('',()=>load('admin'),'admin-refresh');refresh.setAttribute('aria-label','Обновить данные');refresh.title='Обновить данные';refresh.append(adminIcon('refresh'));heading.append(refresh);}box.append(heading);
  const status=u=>u.deleted?'Удалён':u.suspended?'Заблокирован':u.deletion_due_at?'Ожидает удаления':u.email_verified?'Активен':'Почта не подтверждена';
  if(adminSection==='overview'){
   const hero=node('div',null,'admin-hero');hero.append(node('span','Всего на счетах клиентов · VLR','admin-eyebrow'),node('strong',amount(d.deposits_minor,'SIM:VLR'),'admin-total'),node('span','Виртуальные средства · версия '+d.version,'admin-version'));box.append(hero);
   adminKpis(box,[['Пользователи',d.users],['Сессии банка',d.sessions],['Счета',d.accounts],['Карты',d.cards]]);
   if(d.recovery_available===true&&typeof renderAdminRecovery==='function')renderAdminRecovery(box);
   box.append(node('h3','Очередь работы','admin-section-title'));
   const queue=node('div',null,'admin-list admin-queue');
   queue.append(
    adminQuickLink('Заявки на регистрацию банков',d.bank_reviews,'На рассмотрении',()=>adminGo('applications',()=>{applicationStatus='under_review';applicationPage=0;})),
    adminQuickLink('Обращения клиентов',d.support_queue,'Открытые, без исполнителя',()=>adminGo('support',()=>{ticketStatus='unassigned';ticketPage=0;ticketQuery='';})),
    adminQuickLink('Аккаунты на удаление',d.pending_deletion,'Клиенты запросили удаление',()=>adminGo('users',()=>{userStatus='pending_deletion';userPage=0;userQuery='';})),
    adminQuickLink('Заблокированные аккаунты',d.suspended,'Вход запрещён администратором',()=>adminGo('users',()=>{userStatus='suspended';userPage=0;userQuery='';}))
   );box.append(queue);
   adminMetricList(box,'Платформа',[['Почта не подтверждена',d.unverified],['Удалённые аккаунты',d.deleted],['Записи финансового журнала',d.journals,'Учёт движения виртуальных средств'],['Системные события',d.outbox,'Сохранённые события для фоновой обработки'],['Компании',d.companies],['Коммерческие банки',d.banks]]);
  }else if(adminSection==='users'){
   if(selectedUser){
    const hero=node('div',null,'admin-user-intro'),identity=node('div',null,'admin-user-name'),funds=node('div',null,'admin-user-funds');
    identity.append(node('span',(d.username||'?').slice(0,2).toUpperCase(),'admin-avatar'));
    const who=node('div');who.append(node('strong','@'+d.username),node('small',status(d)));identity.append(who);
    funds.append(node('strong',amount(d.balance_minor,'SIM:VLR')),node('small','Остаток в VLR'));
    hero.append(identity,funds);box.append(hero);
    const groups=node('div',null,'admin-user-groups');box.append(groups);
    function group(title){
     const item=node('section',null,'admin-user-group');
     item.append(node('h3',title));return item;
    }
    const profile=group('Профиль'),access=group('Доступ'),accounts=group('Счета и остатки'),cards=group('Виртуальные карты'),roles=group('Игровые роли');
    const details=node('div',null,'admin-user-column'),controls=node('div',null,'admin-user-column');
    details.append(profile,accounts,cards);controls.append(access,roles);groups.append(details,controls);
    box=profile;
    adminCopyList(box,[['ID аккаунта',d.id],['Почта',d.email],['Telegram ID',d.telegram]]);
    adminMetricList(box,null,[['Создан',date(d.created_at)]]);
    if(!d.deleted&&!d.protected){
     const form=adminForm(box,'Редактировать профиль','Новое имя действует сразу. При изменении почты старые доступы будут отозваны; новый адрес нужно подтвердить.');
     const username=adminField(form,'Имя пользователя',d.username,{maxLength:32,help:'Латинские строчные буквы, цифры и _; 3–32 символа.'});
     const email=adminField(form,'Электронная почта',d.email,{type:'email',maxLength:254,required:false});
     saveForm(form,'Сохранить профиль',()=>adminSave('admin/users/'+encodeURIComponent(d.id),{username:username.value.trim(),email:email.value.trim()||null,expected_username:d.username,expected_email:d.email??null},'Сохранить изменения профиля? При смене почты потребуется повторное подтверждение.'));
    }
    box=accounts;
    if(!d.accounts?.length)box.append(node('p','Нет клиентских счетов.','admin-note'));
    for(const a of d.accounts||[]){
     adminMetricList(box,null,[[a.bank+' · '+code(a.currency),amount(a.balance_minor,a.currency)]]);
     adminCopyList(box,[['ID счёта',a.id]]);
     if(d.deleted||d.deletion_due_at)continue;
     const f=adminForm(box,'Изменить остаток · '+code(a.currency),'Будет проведена отдельная корректировка виртуальных средств с изменением резервов. История не удаляется. Операция будет записана от имени администратора.');
     const n=adminField(f,'Новый остаток, '+code(a.currency),majorInput(a.balance_minor),{maxLength:22});const reason=adminField(f,'Причина','',{maxLength:500,help:'Минимум 5 символов.'});const key=crypto.randomUUID();
     saveForm(f,'Применить корректировку',()=>{const v=minorInput(n.value);if(v===null){adminNotice('Введите корректную неотрицательную сумму.');return;}if(v===a.balance_minor){adminNotice('Остаток не изменён.');return;}adminSave('admin/users/'+encodeURIComponent(d.id)+'/balance',{operation_id:key,account_id:a.id,expected_minor:a.balance_minor,new_minor:v,reason:reason.value.trim()},'Изменить остаток с '+amount(a.balance_minor,a.currency)+' на '+amount(v,a.currency)+'?');});
    }
    box=roles;
    if(!d.deleted&&!d.deletion_due_at){
     const roleForm=(label,role,bank,enabled)=>{
      const f=adminForm(box,label+' · '+(enabled?'Назначена':'Не назначена'),'Роль действует только в рамках игровой организации. Она не предоставляет доступ к глобальной админ-панели.');
      const state=adminField(f,'Полномочие',enabled?'1':'0',{options:[['1','Назначить'],['0','Отозвать']]});const why=adminField(f,'Причина','',{maxLength:500});const key=crypto.randomUUID();
      saveForm(f,'Сохранить полномочие',()=>adminSave('admin/users/'+encodeURIComponent(d.id)+'/role',{operation_id:key,role,bank,expected:enabled,enabled:state.value==='1',reason:why.value.trim()},(state.value==='1'?'Назначить':'Отозвать')+' роль «'+label+'»?'));
     };
     roleForm('Регулятор','regulator',null,d.regulator===true);
     roleForm('Сотрудник поддержки','support',null,d.support===true);
     for(const cb of d.cb_roles||[]){
      roleForm(cb.name+' · Инициатор','proposer',cb.bank,cb.proposer===true);
      roleForm(cb.name+' · Утверждающий','reviewer',cb.bank,cb.reviewer===true);
     }
    }else box.append(node('p','Изменение ролей недоступно для этого аккаунта.','admin-note'));
    box=cards;
    if(!d.cards?.length)box.append(node('p','Нет выпущенных карт.','admin-note'));
    for(const c of d.cards||[]){
     const statuses={active:'Активна',frozen:'Заморожена',closed:'Закрыта'};
     adminMetricList(box,null,[[code(c.currency)+' · '+c.id.slice(-8),statuses[c.status]||c.status,c.admin_locked?'Ограничена администратором':'Действует до '+date(c.expires_at)]]);
     adminCopyList(box,[['ID карты',c.id]]);
     if(d.deleted||c.status==='closed')continue;
     const f=adminForm(box,'Управление картой','Административную заморозку нельзя снять из личного кабинета. Закрытие карты необратимо.');
     const state=adminField(f,'Статус',c.admin_locked?'frozen':c.status,{options:[['active','Активировать'],['frozen','Заморозить администратором'],['closed','Закрыть навсегда']]});
     const reason=adminField(f,'Причина','',{maxLength:500});const key=crypto.randomUUID();
     saveForm(f,'Применить статус',()=>adminSave('admin/users/'+encodeURIComponent(d.id)+'/card',{operation_id:key,card_id:c.id,version:c.version,expected_lock:c.admin_locked,status:state.value,reason:reason.value.trim()},state.value==='closed'?'Закрыть карту навсегда?':'Изменить статус карты?'));
    }
    box=access;
    adminMetricList(box,'Активные доступы',[['Сессии банка',d.sessions],['Сессии Mini App',d.mini_sessions],['Активные API-ключи',d.api_keys]]);
    if(!d.deleted&&!d.protected){
     box.append(node('h2','Управление доступом','admin-section-title'));
     const actions=node('div',null,'admin-list');const descriptions={suspend:'Запретить вход, отозвать сессии и ключи',unsuspend:'Снова разрешить вход',revoke_sessions:'Выйти из банка на всех устройствах',revoke_mini:'Завершить только Telegram-сессии',revoke_keys:'Отключить программный доступ',revoke_all:'Завершить сессии и отключить ключи'};
     for(const [action,label] of Object.entries(adminLabels)){if(action==='suspend'&&d.suspended||action==='unsuspend'&&!d.suspended)continue;actions.append(adminActionRow(label,descriptions[action],()=>adminUserAction(d.id,action),['suspend','revoke_all'].includes(action)));}box.append(actions);
    }else if(d.protected)box.append(node('p','Защищённый административный аккаунт.','admin-note'));
   }else{
    userPage=d.page??userPage;
    const tools=node('div',null,'admin-list-tools admin-users-tools');adminFilter(tools,'Статус аккаунта',adminUserFilters,userStatus,v=>{userStatus=v;userPage=0;load('admin')});
    adminSearch(tools,userQuery,'Имя, почта или ID',q=>{userQuery=q;userPage=0;load('admin')});box.append(tools);box.append(node('p','Найдено: '+countValue(d.total),'muted'));
    const list=node('div',null,'admin-list');
    for(const u of d.items||[]){const item=adminButton('',()=>{selectedUser=u.id;load('admin')},'admin-user-row');const avatar=node('span',(u.username||'?').slice(0,2).toUpperCase(),'admin-avatar');const identity=node('span',null,'admin-identity');identity.append(node('strong','@'+u.username),node('small',u.email||'Без почты'));const badge=node('span',status(u),'admin-status'+(u.suspended?' is-suspended':''));item.append(avatar,identity,badge,node('span','›','admin-chevron'));list.append(item);}
    if(!d.items?.length)list.append(node('p','Нет пользователей.','admin-note'));box.append(list);if(userPage>0||d.total>(d.size||20))adminPager(box,userPage,d.total||0,d.size||20,p=>{userPage=p;load('admin')});
   }
  }else if(adminSection==='banks'){
   if(!selectedBank){
    const controls=node('div',null,'admin-system-tabs');controls.append(adminButton('Создать банк',()=>{adminSection='bankCreate';load('admin')},'primary'),adminButton('Заявки',()=>{adminSection='applications';applicationPage=0;applicationStatus='all';load('admin')}));box.append(controls);
    adminSearch(box,bankQuery,'Название, ID или валюта',q=>{bankQuery=q;bankPage=0;load('admin')});box.append(node('p','Найдено: '+countValue(d.total),'muted'));const list=node('div',null,'admin-list');
    for(const b of d.items||[]){const item=adminButton('',()=>{selectedBank=b.id;load('admin')},'admin-user-row');const avatar=node('span',code(b.currency),'admin-avatar admin-bank-avatar');const identity=node('span',null,'admin-identity');identity.append(node('strong',b.name),node('small',(b.kind==='central_bank'?'Центральный банк':'Коммерческий банк')+' · '+(licenseNames[b.deposit_license]||code(b.currency))));item.append(avatar,identity,node('span','›','admin-chevron'));list.append(item);}if(!d.items?.length)list.append(node('p','Банки не найдены.','admin-note'));box.append(list);adminPager(box,bankPage,d.total||0,d.size||20,p=>{bankPage=p;load('admin')});
   }else{
    box.append(adminButton('‹ Все банки',()=>{selectedBank=null;load('admin')},'admin-back'));
    box.append(adminButton('Журнал этого банка',()=>adminShowTargetAudit('bank',d.id),'secondary admin-history-shortcut'));
    const hero=node('div',null,'admin-hero');hero.append(node('span',d.kind==='central_bank'?'Центральный банк':'Коммерческий банк','admin-eyebrow'),node('strong',d.name,'admin-user-title'),node('span',code(d.currency)+' · '+(licenseNames[d.deposit_license]||'Без депозитной лицензии'),'admin-version'));box.append(hero);
    const bankPanels=adminDetailPanels(box,'bank:'+d.id,[['bank-profile','Сведения'],['licenses','Лицензии'],...(d.policy?[['policy','Политика']]:[]),...(d.kind==='commercial_bank'?[['staff','Сотрудники'],['products','Продукты']]:[])]);
    box=bankPanels['bank-profile'];
    adminCopyList(box,[['ID банка',d.id],['Основатель',d.founder]]);
    adminMetricList(box,'Финансовое состояние',[['Средства клиентов',optionalMoney(d.deposit_minor,d.currency)],['Резервы',optionalMoney(d.reserve_minor,d.currency),'Средства в центральном банке'],['Капитал',optionalMoney(d.equity_minor,d.currency)],['Клиентские счета',d.customers]]);
    const form=adminForm(box,'Редактировать банк','Название изменится во всей системе. Приостановка депозитной лицензии ограничивает операции, для которых эта лицензия обязательна.');
    const name=adminField(form,'Название',d.name,{maxLength:64});let license=null;
    if(d.kind==='commercial_bank'&&['active','suspended'].includes(d.deposit_license))license=adminField(form,'Депозитная лицензия',d.deposit_license,{options:[['active','Действует'],['suspended','Приостановлена']]});
    saveForm(form,'Сохранить банк',()=>adminSave('admin/banks/'+encodeURIComponent(d.id),{name:name.value.trim(),expected_name:d.name,deposit_license:license?license.value:d.deposit_license??null,expected_license:d.deposit_license??null},'Сохранить изменения банка и его лицензии?'));
    box=bankPanels.licenses;
    if(d.licenses?.length){box.append(node('h2','Лицензии','admin-section-title'));for(const l of d.licenses){
      const label=licenseKinds[l.kind]||l.kind;if(!['active','suspended'].includes(l.status)){adminMetricList(box,null,[[label,licenseNames[l.status]||l.status]]);continue;}
      const f=adminForm(box,label+' · '+licenseNames[l.status],'Изменяет доступность операций, для которых в сервере требуется эта лицензия. Не блокирует все операции банка.');
      const v=adminField(f,'Статус',l.status,{options:[['active','Действует'],['suspended','Приостановлена']]});
      saveForm(f,'Сохранить статус',()=>adminSave('admin/banks/'+encodeURIComponent(d.id)+'/license',{kind:l.kind,status:v.value,expected_status:l.status},'Изменить статус лицензии?'));
    }}else box.append(node('p','Лицензий нет.','admin-note'));
    if(d.policy){
     box=bankPanels.policy;
     adminMetricList(box,'Политика центрального банка',[['Ключевая ставка',(d.policy.key_bps/100).toFixed(2)+' %'],['Ставка по депозитам',(d.policy.deposit_bps/100).toFixed(2)+' %'],['Ставка кредитования',(d.policy.lending_bps/100).toFixed(2)+' %'],['Норма резервирования',(d.policy.reserve_bps/100).toFixed(2)+' %']]);
     const f=adminForm(box,'Изменить денежную политику','Административное изменение записывается в историю политики и журнал действий. Выпуск денег не выполняется.');
     const rate=(label,v)=>adminField(f,label,v/100,{type:'number',min:0,max:100,step:.01});
     const key=rate('Ключевая ставка, %',d.policy.key_bps),dep=rate('Ставка по депозитам, %',d.policy.deposit_bps),lend=rate('Ставка кредитования, %',d.policy.lending_bps),reserve=rate('Норма резервирования, %',d.policy.reserve_bps);
     const reason=adminField(f,'Причина изменения','',{maxLength:500,help:'Минимум 5 символов. Сохраняется в журнале.'});
     saveForm(f,'Сохранить политику',()=>adminSave('admin/banks/'+encodeURIComponent(d.id)+'/policy',{version:d.policy.version,key_bps:Math.round(Number(key.value)*100),deposit_bps:Math.round(Number(dep.value)*100),lending_bps:Math.round(Number(lend.value)*100),reserve_bps:Math.round(Number(reserve.value)*100),reason:reason.value.trim()},'Изменить денежную политику центрального банка?'));
    }
    if(d.kind==='commercial_bank'){
     box=bankPanels.staff;
     box.append(node('h2','Сотрудники','admin-section-title'));
     const invite=adminForm(box,'Пригласить сотрудника','Приглашение должно быть принято пользователем в его банковском кабинете.');
     const inviteName=adminField(invite,'Имя пользователя','',{maxLength:32});const inviteRole=adminField(invite,'Роль','analyst',{options:Object.entries(roleNames)});
     saveForm(invite,'Отправить приглашение',()=>adminSave('admin/banks/'+encodeURIComponent(d.id)+'/staff',{username:inviteName.value.trim().replace(/^@/,''),version:0,role:inviteRole.value,status:'invited'},'Пригласить сотрудника?'));
     if(!d.staff?.length)box.append(node('p','Нет сотрудников.','admin-note'));
     for(const s of d.staff||[]){
      if(!['active','invited'].includes(s.status)){
       const f=adminForm(box,'@'+s.username+' · '+(staffNames[s.status]||s.status),'Повторное приглашение.');
       const r=adminField(f,'Роль',s.role,{options:Object.entries(roleNames)});
       saveForm(f,'Пригласить снова',()=>adminSave('admin/banks/'+encodeURIComponent(d.id)+'/staff',{user_id:s.user_id,version:s.version,role:r.value,status:'invited'},'Пригласить сотрудника снова?'));continue;
      }
      const f=adminForm(box,'@'+s.username+' · '+(staffNames[s.status]||s.status),'Изменение полномочий сотрудника.');
      const role=adminField(f,'Роль',s.role,{options:Object.entries(roleNames)});const state=adminField(f,'Доступ',s.status,{options:[s.status==='invited'?['invited','Ожидает принятия']:['active','Активен'],['revoked','Отозван']]});
      saveForm(f,'Сохранить сотрудника',()=>{$('message').textContent='';adminSave('admin/banks/'+encodeURIComponent(d.id)+'/staff',{user_id:s.user_id,version:s.version,role:role.value,status:state.value},'Изменить полномочия сотрудника?');});
     }
     box=bankPanels.products;
     box.append(node('h2','Черновики продуктов','admin-section-title'));
     const create=adminForm(box,'Создать продукт','Создаёт черновик, не заключает договор с клиентом.');
     const pn=adminField(create,'Название','',{maxLength:80}),pk=adminField(create,'Тип','saving',{options:[['saving','Вклад'],['loan','Кредит']]}),pr=adminField(create,'Годовая ставка, %',5,{type:'number',min:0,max:100,step:.01}),pd=adminField(create,'Срок, дней',30,{type:'number',min:1,max:365,step:1}),pmin=adminField(create,'Минимальная сумма, '+code(d.currency),'',{maxLength:12}),pmax=adminField(create,'Максимальная сумма, '+code(d.currency),'',{maxLength:12});const productId=crypto.randomUUID();
     saveForm(create,'Создать черновик',()=>{const min=minorInput(pmin.value),max=minorInput(pmax.value);if(min===null||max===null){adminNotice('Введите корректные суммы.');return;}adminSave('admin/banks/'+encodeURIComponent(d.id)+'/product',{id:productId,version:0,kind:pk.value,name:pn.value.trim(),rate_bps:Math.round(Number(pr.value)*100),days:Number(pd.value),min_minor:min,max_minor:max,archived:false},'Создать черновик продукта?');});
     if(!d.products?.length)box.append(node('p','Нет черновиков продуктов.','admin-note'));
     for(const p of d.products||[]){
      if(p.archived){adminMetricList(box,null,[[p.name,'В архиве']]);continue;}
      const f=adminForm(box,p.name,p.kind==='saving'?'Сберегательный продукт':'Кредитный продукт');
      const n=adminField(f,'Название',p.name,{maxLength:80});const rate=adminField(f,'Годовая ставка, %',p.rate_bps/100,{type:'number',min:0,max:100,step:.01});const days=adminField(f,'Срок, дней',p.days,{type:'number',min:1,max:365,step:1});const min=adminField(f,'Минимальная сумма, '+code(d.currency),majorInput(p.min_minor),{maxLength:12});const max=adminField(f,'Максимальная сумма, '+code(d.currency),majorInput(p.max_minor),{maxLength:12});
      const archived=adminField(f,'Состояние','0',{options:[['0','Черновик'],['1','В архив (необратимо)']]});
      saveForm(f,'Сохранить продукт',()=>{const minMinor=minorInput(min.value),maxMinor=minorInput(max.value);if(minMinor===null||maxMinor===null){adminNotice('Введите сумму с точностью до двух знаков после запятой.');return;}adminSave('admin/banks/'+encodeURIComponent(d.id)+'/product',{id:p.id,version:p.version,name:n.value.trim(),rate_bps:Math.round(Number(rate.value)*100),days:Number(days.value),min_minor:minMinor,max_minor:maxMinor,archived:archived.value==='1'},'Сохранить параметры черновика продукта?');});
     }
    }
   }
  }else if(adminSection==='bankCreate'){
   box.append(adminButton('‹ Все банки',()=>{adminSection='banks';load('admin')},'admin-back'));
   adminMetricList(box,'Условия регистрации',[['Комиссия',amount(d.fee_minor,'SIM:VLR')],['Начальный капитал',amount(d.capital_minor,'SIM:VLR')],['Обеспечение',amount(d.collateral_minor,'SIM:VLR')],['Всего к списанию',amount(String(BigInt(d.fee_minor)+BigInt(d.capital_minor)+BigInt(d.collateral_minor)),'SIM:VLR')]]);
   const f=adminForm(box,'Новый коммерческий банк','Средства списываются со счёта основателя. Администратор не может утверждать собственную заявку.',true);
   const name=adminField(f,'Название','',{maxLength:64}),founder=adminField(f,'Имя пользователя основателя','',{maxLength:32}),reason=adminField(f,'Причина создания','',{maxLength:500});const key=crypto.randomUUID();
   saveForm(f,'Создать и активировать банк',()=>adminSave('admin/banks',{operation_id:key,founder:founder.value.trim().replace(/^@/,''),name:name.value.trim(),version:d.version,reason:reason.value.trim()},'Создать банк и списать указанные комиссию, капитал и обеспечение со счёта основателя?'));
  }else if(adminSection==='applications'){
   applicationPage=d.page??applicationPage;
   box.append(adminButton('‹ Все банки',()=>adminGo('banks'),'admin-back'));
   adminFilter(box,'Статус заявки',adminApplicationFilters,applicationStatus,v=>{applicationStatus=v;applicationPage=0;load('admin')});
   box.append(node('p','Всего: '+countValue(d.total),'muted'));
   const labels={under_review:'Ожидает решения',active:'Одобрена',rejected:'Отклонена',cancelled:'Отменена'};
   for(const a of d.items||[]){
    adminMetricList(box,null,[[a.name,labels[a.status]||a.status,'Основатель: @'+a.founder],['Капитал',amount(a.capital_minor,'SIM:VLR')],['Обеспечение',amount(a.collateral_minor,'SIM:VLR')],['Комиссия',amount(a.fee_minor,'SIM:VLR')]]);
    if(a.status!=='under_review')continue;
    const f=adminForm(box,'Рассмотреть заявку','Одобрение создаёт банк и переносит капитал в резервы. Отклонение возвращает капитал и обеспечение; комиссия не возвращается.');
    const decision=adminField(f,'Решение','approve',{options:[['approve','Одобрить'],['reject','Отклонить']]}),reason=adminField(f,'Причина','',{maxLength:500});const key=crypto.randomUUID();
    saveForm(f,'Подтвердить решение',()=>adminSave('admin/bank-applications/'+encodeURIComponent(a.id),{operation_id:key,decision:decision.value,reason:reason.value.trim()},(decision.value==='approve'?'Одобрить':'Отклонить')+' заявку на '+a.name+'?'));
   }
   if(!d.items?.length)box.append(node('p','Нет заявок.','admin-note'));adminPager(box,applicationPage,d.total||0,d.size||20,p=>{applicationPage=p;load('admin')});
  }else if(adminSection==='catalog'){
   box.append(adminButton('‹ Финансы',()=>{adminSection='finance';load('admin')},'admin-back'));
   const stateOptions=[['1','Доступен'],['0','Отключён']];
   const catalogPanels=adminDetailPanels(box,'catalog',[['retail','Вклады и кредиты'],['store','Магазин'],...(d.protection?[['protection','Защита']]:[]),['fx','Биржа'],...(d.bank_tariff?[['fees','Тарифы']]:[])]);
   box=catalogPanels.retail;
   const rate=(f,label,n,min=0,max=100)=>adminField(f,label,n/100,{type:'number',min,max,step:.01});
   const money=(f,label,n)=>adminField(f,label,n==null?'':majorInput(n),{maxLength:22});
   const readMoney=x=>minorInput(x.value);
   function submit(f,make){
    const reason=adminField(f,'Причина изменения','',{maxLength:500,help:'Минимум 5 символов.'});const key=crypto.randomUUID();
    saveForm(f,'Сохранить',()=>{const change=make();if(!change||Object.entries(change).some(([k,v])=>k.endsWith('_minor')&&v===null)){adminNotice('Проверьте суммы и параметры.');return;}adminSave('admin/catalog',{operation_id:key,reason:reason.value.trim(),change},'Сохранить изменения? Действующие договоры не пересчитываются.');});
   }
   function retail(p){
    const f=adminForm(box,p?p.label:'Создать вклад или кредит',p?'Условия новых договоров. Уже заключённые договоры сохраняют свои параметры.':'Новый продукт станет доступен в обычном банковском каталоге.');
    const n=adminField(f,'Название',p?.label||'',{maxLength:100});
    const kind=adminField(f,'Тип',p?.kind||'saving',{options:p?[[p.kind,p.kind==='saving'?'Вклад':'Кредит']]:[['saving','Вклад'],['loan','Кредит']]});
    const r=rate(f,'Годовая ставка, %',p?.rate_bps??500),days=adminField(f,'Срок, дней',p?.days??30,{type:'number',min:1,max:365,step:1}),min=money(f,'Минимальная сумма, VLR',p?.min_minor??'10000'),max=money(f,'Максимальная сумма, VLR',p?.max_minor??'100000'),active=adminField(f,'Доступность',String(p?.active??1),{options:stateOptions});const id=p?.id||crypto.randomUUID();
    submit(f,()=>({kind:'retail',id,version:p?.version??0,product_kind:kind.value,label:n.value.trim(),rate_bps:Math.round(Number(r.value)*100),days:Number(days.value),min_minor:readMoney(min),max_minor:readMoney(max),active:active.value==='1'}));
   }
   box.append(node('h2','Вклады и кредиты','admin-section-title'));retail(null);for(const p of d.retail||[])retail(p);
   function shop(p){
    const f=adminForm(box,p?p.label:'Добавить товар','Цена и наличие для новых покупок. История продаж не меняется.');
    const n=adminField(f,'Название',p?.label||'',{maxLength:100}),price=money(f,'Цена, VLR',p?.price_minor??'100'),stock=adminField(f,'Количество',p?.stock??0,{type:'number',min:0,max:1000000000,step:1});const id=p?.id||crypto.randomUUID();
    submit(f,()=>({kind:'shop',id,version:p?.version??0,label:n.value.trim(),price_minor:readMoney(price),stock:Number(stock.value),expected_stock:p?.stock??null}));
   }
   box=catalogPanels.store;box.append(node('h2','Магазин','admin-section-title'));shop(null);for(const p of d.shop||[])shop(p);
   if(d.protection){box=catalogPanels.protection;const p=d.protection;box.append(node('h2','Защита покупок','admin-section-title'));const f=adminForm(box,'Условия защиты','Изменения применяются к новым договорам защиты.');
    const premium=rate(f,'Стоимость, %',p.premium_bps,.01),coverage=rate(f,'Покрытие, %',p.coverage_bps,.01),cap=money(f,'Максимальное покрытие, VLR',p.cap_minor),days=adminField(f,'Срок, дней',p.days,{type:'number',min:1,max:365,step:1});
    submit(f,()=>({kind:'protection',version:p.version,premium_bps:Math.round(Number(premium.value)*100),coverage_bps:Math.round(Number(coverage.value)*100),cap_minor:readMoney(cap),days:Number(days.value)}));
   }
   box=catalogPanels.fx;box.append(node('h2','Валютная биржа','admin-section-title'));if(!d.markets?.length)box.append(node('p','Валютных пар пока нет.','admin-note'));for(const p of d.markets||[]){
    const f=adminForm(box,code(p.base)+' / '+code(p.quote),'Приостановка запрещает новые заявки. Существующие заявки и их средства не удаляются.');const active=adminField(f,'Доступность',String(p.active),{options:stateOptions});
    submit(f,()=>({kind:'market',id:p.id,expected_active:p.active===1,active:active.value==='1'}));
   }
   if(d.bank_tariff){box=catalogPanels.fees;const p=d.bank_tariff;box.append(node('h2','Регистрация банков','admin-section-title'));const f=adminForm(box,'Тариф регистрации','Для новых заявок; прежние заявки сохраняют зафиксированные условия.');
    const fee=money(f,'Комиссия, VLR',p.fee_minor),capital=money(f,'Капитал, VLR',p.capital_minor),collateral=money(f,'Обеспечение, VLR',p.collateral_minor);
    submit(f,()=>({kind:'bank_tariff',version:p.version,fee_minor:readMoney(fee),capital_minor:readMoney(capital),collateral_minor:readMoney(collateral)}));
   }
  }else if(tariffs){
   const entries=new Map((d.items||[]).map(t=>[t.currency,t]));
   box.append(node('p','Комиссию платит продавец. Эквайринг доступен только в VLR. Тарифы других валют сохраняются как шаблоны.','admin-note admin-tariff-note'));
   const cards=node('div',null,'admin-tariff-list');box.append(cards);
   for(const currency of d.currencies||[]){
    const id=currency.code,t=entries.get(id),label=code(id);
    const card=node('section',null,'admin-user-group');
    const head=node('header',null,'admin-tariff-head');
    const identity=node('div',null,'admin-identity');identity.append(node('h3',label),node('small',currency.name));
    head.append(identity,node('span',id==='SIM:VLR'?'Эквайринг':'Шаблон','muted'));card.append(head);
    if(t)adminMetricList(card,null,[['Velora Fast Pay · 0%',amount(t.qr_free_minor,id),'До суммы включительно'],['Velora Fast Pay · 1%',amount(t.qr_one_minor,id),'До суммы включительно'],['Velora Fast Pay · 2%',amount(t.qr_two_minor,id),'До суммы включительно'],['Velora Fast Pay · 5%','Выше '+amount(t.qr_two_minor,id)],['Карта',majorInput(t.card_bps)+'%']]);
    else card.append(node('p','Тариф пока не настроен.','admin-note'));
    const f=adminForm(card,'Тариф · '+label,'Пороги Fast Pay указываются в '+label+'. Процент считается от полной суммы платежа.',false,t?'Изменить тариф':'Настроить тариф');
    const fields=[['qr_free_minor','0% · до суммы включительно'],['qr_one_minor','1% · до суммы включительно'],['qr_two_minor','2% · до суммы включительно']].map(([key,title])=>{
     const input=adminField(f,title,t?majorInput(t[key]):'',{maxLength:22});input.inputMode='decimal';return [key,input];
    });
    const fee=adminField(f,'Оплата картой, %',t?majorInput(t.card_bps):'3.00',{maxLength:4,help:'От 2 до 4%. Свыше последнего порога Fast Pay действует ставка 5%.'});fee.inputMode='decimal';
    saveForm(f,'Сохранить тариф',()=>{
     const values=fields.map(([,input])=>minorInput(input.value));
     if(values.some(v=>v===null)||BigInt(values[0])>=BigInt(values[1])||BigInt(values[1])>=BigInt(values[2])||BigInt(values[2])>1000000000000n){adminNotice('Введите три возрастающих порога. Максимальный порог: 10 000 000.');return;}
     const cardBps=Number(minorInput(fee.value));
     if(cardBps<200||cardBps>400){adminNotice('Введите комиссию по карте от 2 до 4%.');return;}
     const limits=Object.fromEntries(fields.map(([key],i)=>[key,values[i]]));
     adminSave('admin/payment-tariffs/'+encodeURIComponent(id),{...limits,card_bps:cardBps,expected_version:t?.version??0},'Сохранить тариф '+label+'? Он будет действовать для новых операций.');
    });
    cards.append(card);
   }
   if(!d.currencies?.length)cards.append(node('p','В реестре ещё нет валют.','admin-note'));
  }else if(adminSection==='finance'){
   const financeActions=node('div',null,'admin-system-tabs');
   financeActions.append(adminButton('Управление продуктами и тарифами',()=>adminGo('catalog'),'secondary'),adminButton('Тарифы платежей',()=>adminGo('payment-tariffs'),'primary'));
   box.append(financeActions);
   adminKpis(box,[['Переводы',d.transfers],['Межбанковские переводы',d.rtgs],['Платежи',d.payments],['Карты',d.cards]]);
   box.append(node('h2','Средства на счетах по валютам','admin-section-title'));
   const balances=node('div',null,'admin-currency-list');
   for(const c of d.currencies||[]){const item=node('div',null,'admin-currency');const mark=node('span',code(c.currency),'admin-currency-code');const text=node('div');text.append(node('small','Сумма клиентских остатков'),node('strong',amount(c.balance_minor,c.currency)));item.append(mark,text);balances.append(item);}
   if(!d.currencies?.length)balances.append(node('p','Нет остатков.','admin-note'));box.append(balances);
   adminMetricList(box,'Дополнительно',[['Компании',d.companies],['Системные события',d.outbox,'Записи для обработки сервером']]);
  }else if(adminSection==='support'){
   if(!selectedTicket){
    box.append(adminButton('‹ Система',()=>{adminSection='jobs';load('admin')},'admin-back'));
    ticketPage=d.page??ticketPage;
    const tools=node('div',null,'admin-list-tools');adminFilter(tools,'Статус обращения',adminTicketFilters,ticketStatus,v=>{ticketStatus=v;ticketPage=0;load('admin')});
    adminSearch(tools,ticketQuery,'Тема, имя пользователя или ID',q=>{ticketQuery=q;ticketPage=0;load('admin')});box.append(tools);
    box.append(node('p','Найдено: '+countValue(d.total),'muted'));const list=node('div',null,'admin-list');
    for(const t of d.items||[])list.append(adminActionRow(t.subject,'@'+t.owner+' · '+(t.status==='open'?(t.agent?'Исполнитель: @'+t.agent:'Без исполнителя'):'Закрыто')+' · '+countValue(t.messages)+' сообщ.',()=>{selectedTicket=t.id;load('admin')}));
    if(!d.items?.length)list.append(node('p','Нет обращений.','admin-note'));box.append(list);adminPager(box,ticketPage,d.total||0,d.size||20,p=>{ticketPage=p;load('admin')});
   }else{
    box.append(adminButton('‹ Все обращения',()=>{selectedTicket=null;load('admin')},'admin-back'));
    adminCopyList(box,[['ID обращения',d.id]]);
    adminMetricList(box,d.subject,[['Пользователь','@'+d.owner],['Статус',d.status==='open'?'Открыто':'Закрыто'],['Исполнитель',d.agent?'@'+d.agent:'Не назначен']]);
    const thread=node('div',null,'admin-thread');
    for(const m of d.messages||[]){
     const item=node('article',null,'admin-thread-message'+(m.sender_kind==='agent'?' admin-thread-agent':''));
     const meta=node('header');meta.append(node('strong',m.sender_kind==='agent'?'Поддержка':'Клиент'),node('small',date(m.created_at)));item.append(meta,node('p',m.body));thread.append(item);
    }
    box.append(thread);
    if(d.status==='open'){
     const f=adminForm(box,'Ответить клиенту','Сообщение будет видно в обычном кабинете поддержки. Исполнитель обращения не меняется.',true);
     const label=node('label',null,'admin-field');label.append(node('span','Ответ'));const body=node('textarea');body.maxLength=2000;body.required=true;body.rows=5;label.append(body);f.append(label);
     const why=adminField(f,'Причина действия','Ответ администратора',{maxLength:500});const key=crypto.randomUUID();
     saveForm(f,'Отправить ответ',()=>adminSave('admin/support/'+encodeURIComponent(d.id),{operation_id:key,action:'reply',body:body.value.trim(),expected_agent:null,reason:why.value.trim()},'Отправить ответ клиенту?'));
     const close=adminForm(box,'Обслуживание обращения','Закрытие завершает переписку. Снятие назначения возвращает открытое обращение в очередь.');
     const action=adminField(close,'Действие','close',{options:[['close','Закрыть обращение'],...(d.agent_id?[['release','Снять назначение']]:[])]});const reason=adminField(close,'Причина','',{maxLength:500});const closeKey=crypto.randomUUID();
     saveForm(close,'Подтвердить',()=>adminSave('admin/support/'+encodeURIComponent(d.id),{operation_id:closeKey,action:action.value,body:null,expected_agent:d.agent_id??null,reason:reason.value.trim()},action.value==='close'?'Закрыть обращение?':'Вернуть обращение в очередь?'));
    }
   }
  }else if(adminSection==='jobs'||adminSection==='schema'){
   box.append(adminButton('Поддержка клиентов',()=>{adminSection='support';selectedTicket=null;ticketPage=0;ticketQuery='';ticketStatus='all';load('admin')},'primary admin-save'));
   const tabs=node('div',null,'admin-system-tabs');for(const [id,label] of [['jobs','Фоновые задачи'],['schema','База данных']]){const b=adminButton(label,()=>{adminSection=id;load('admin')});b.setAttribute('aria-pressed',String(adminSection===id));tabs.append(b);}box.append(tabs);
   if(adminSection==='jobs'){
    const jobNames={payments:'Проверка срока платежей',savings:'Завершение вкладов',jobs:'Проверка срока заданий',protection:'Проверка срока защиты',cleanup:'Очистка служебных данных'};const list=node('div',null,'admin-list');for(const job of d.items||[]){const name=jobNames[job.name]||job.name;list.append(row(name,'Следующий запуск: '+date(job.next_run_at)+(job.last_success_at?' · Последний успех: '+date(job.last_success_at):''),job.failures?countValue(job.failures)+' ошибок подряд':'Без ошибок'));}if(!d.items?.length)list.append(node('p','Нет задач.','admin-note'));box.append(list);
    adminMetricList(box,'Состояние обработки',[['Необработанные ошибки за 24 часа',d.dead_letters_24h,'События, которые не удалось обработать после повторов'],['Сохранённые события',d.stored_outbox_events]]);
    box.append(node('h2','Обслуживание системы','admin-section-title'));
    const actions=node('div',null,'admin-list');for(const [id,label,description] of [['maintenance','Запустить фоновые задачи','Обработать до пяти ожидающих задач сейчас'],['cleanup','Очистить истёкшие сессии','Удалить просроченные сессии и служебные записи'],['purge','Завершить удаление аккаунтов','Обезличить только аккаунты с истёкшим сроком удаления']])actions.append(adminActionRow(label,description,()=>adminAction(id),id==='purge'));box.append(actions);
   }else adminMetricList(box,'Обновления базы данных',[['Версия структуры',d.version],['Применено обновлений',d.applied],['Неуспешные обновления',d.failed]]);
  }else if(adminSection==='audit'){
   auditPage=d.page??auditPage;
   const tools=node('div',null,'admin-list-tools');adminFilter(tools,'Объект действия',adminAuditFilters,auditKind,v=>{auditKind=v;auditPage=0;load('admin')});
   adminSearch(tools,auditQuery,'Имя объекта или ID администратора',q=>{auditQuery=q;auditPage=0;load('admin')});box.append(tools);
   const controls=node('div',null,'admin-audit-count');
   controls.append(node('p','Записей: '+countValue(d.total),'muted'));
   if(auditKind!=='all'||auditQuery)controls.append(adminButton('Сбросить фильтры',()=>{auditKind='all';auditQuery='';auditPage=0;load('admin')},'secondary'));
   box.append(controls);const list=node('div',null,'admin-list admin-audit-list');
   for(const e of d.items||[])list.append(adminAuditRow(e));
   if(!d.items?.length)list.append(node('p','По этим условиям записей нет.','admin-note'));box.append(list);adminPager(box,auditPage,d.total||0,d.size||20,p=>{auditPage=p;load('admin')});
   if(d.items?.length)adminAuditSnapshot(box,d.items);
  }
  $('freshness').textContent=d.as_of?'Обновлено: '+date(d.as_of):'';
 }
 async function adminUserAction(id,action){
  if(busy||view!=='admin'||!token||!adminLabels[action])return;
  const question=adminLabels[action]+'? '+(action==='suspend'?'Сессии и ключи будут отозваны. Вход запрещён до разблокировки.':action==='unsuspend'?'Вход снова будет разрешён. Старые сессии не восстановятся.':'Пользователь сможет войти заново, если его учётные данные действительны.');
  const accepted=await new Promise(resolve=>{if(typeof tg?.showConfirm==='function'){try{tg.showConfirm(question,resolve);return}catch{}}resolve(window.confirm(question));});
  if(!accepted||busy||view!=='admin'||selectedUser!==id||!token)return;
  lock(true);
  try{const d=await request('admin/users/'+encodeURIComponent(id)+'/'+action,{confirm:true});await load('admin');$('message').textContent='Действие выполнено. Отозвано: сессии '+d.sessions+', Mini App '+d.mini_sessions+', ключи '+d.api_keys+'.';}
  catch(e){$('message').textContent=say(e);}
  finally{lock(false);}
 }
 async function adminAction(action){
  if(busy||view!=='admin'||!adminMode||!token)return;
  const question=({maintenance:'Запустить до пяти ожидающих фоновых задач?',cleanup:'Удалить истёкшие сессии и старые служебные записи?',purge:'Обезличить аккаунты с истёкшим сроком удаления? Это необратимо.'})[action];if(!question)return;
  const accepted=await new Promise(resolve=>{if(typeof tg?.showConfirm==='function'){try{tg.showConfirm(question,resolve);return}catch{}}resolve(window.confirm(question));});
  if(!accepted||busy||view!=='admin'||!token)return;
  lock(true);
  try{
   const d=await request('admin/actions/'+action,{confirm:true});await load('admin');
   if(action==='maintenance'){
    const runs=Array.isArray(d.ran)?d.ran:[],failures=runs.filter(r=>r.outcome!=='ok').length;
    $('message').textContent='Обработано задач: '+runs.length+'.'+(failures?' С ошибками: '+failures+'.':'');
   }else $('message').textContent=action==='cleanup'?'Удалено истёкших сессий: '+countValue(d.sessions)+'.':'Обезличено аккаунтов: '+countValue(d.accounts)+'.';
  }
  catch(e){$('message').textContent=say(e);}
  finally{lock(false);}
 }
 async function load(next){
  if(!token||$('signed').hidden)return;
  if(adminMode)next='admin';
  else if(next==='admin'&&$('admin-nav').hidden)next='home';
  if(Date.now()>=deadline){end(messages.unauthorized);return;}
  view=next;const seq=++generation;lock(true);if(!adminMode)pageEvent('mini-'+view);
  $('title').textContent=titles[view];const content=$('content');
  if(view==='admin'){content.classList.remove('panel-enter');if(!content.children.length)content.append(node('p','Загрузка данных…','admin-note'));}
  else{const sk=node('div',null,'mini-skeleton');sk.append(node('i'),node('i'),node('i'));content.replaceChildren(sk);}
  content.setAttribute('aria-busy','true');$('message').textContent='';
  for(const b of document.querySelectorAll('[data-view]')){if(b.dataset.view===view)b.setAttribute('aria-current','page');else b.removeAttribute('aria-current');}
  try{
   const params=(section,values)=>section+'?'+new URLSearchParams(values);
   const detail=(section,id)=>section+'/'+encodeURIComponent(id);
   const path=adminSection==='users'?(selectedUser?detail('users',selectedUser):params('users',{page:userPage,status:userStatus,q:userQuery})):
    adminSection==='banks'?(selectedBank?detail('banks',selectedBank):params('banks',{page:bankPage,q:bankQuery})):
    adminSection==='applications'?params('bank-applications',{page:applicationPage,status:applicationStatus}):
    adminSection==='bankCreate'?'bank-terms':
    adminSection==='support'?(selectedTicket?detail('support',selectedTicket):params('support',{page:ticketPage,status:ticketStatus,q:ticketQuery})):
    adminSection==='audit'?params('audit',{page:auditPage,kind:auditKind,q:auditQuery}):adminSection;
   const d=view==='admin'?await request('admin/'+path):await request('view/'+view);
   if(seq!==generation||!token)return;
   if(view==='admin'){const key=adminSection+':'+(selectedUser||selectedBank||selectedTicket||'');renderAdmin(d);if(key!==renderedAdminKey){content.querySelector('.admin-workspace')?.classList.add('admin-workspace-enter');if(renderedAdminKey)$('content').querySelector('.admin-section-head h2')?.focus({preventScroll:true});renderedAdminKey=key;document.querySelector('.shell').scrollTop=0;}}
   else{render(d);const c=$('content');c.classList.remove('panel-enter');void c.offsetWidth;c.classList.add('panel-enter');}
  }catch(e){if(seq!==generation)return;if(e.message==='unauthorized'){if(!adminMode&&await recoverSession())return;end(messages.unauthorized);return;}
   if(e.message==='email_verification_required'){try{await ensureEmail();return}catch{end(messages.unauthorized);return}}
   if(view==='admin'&&e.message==='forbidden'){if(adminMode){end(say(e));return;}$('admin-nav').hidden=true;$('navigation').classList.remove('has-admin');await load('home');return;}
   $('content').replaceChildren();
   const notice=node('div',null,'mini-error');notice.append(node('p',say(e),'muted'));
   const retry=node('button','Повторить','primary');retry.type='button';retry.onclick=()=>load(view);notice.append(retry);
   if(view==='admin'){
    const panel=node('section',null,'admin-workspace');
    if(adminSection==='users'&&selectedUser!==null){panel.classList.add('admin-focus-workspace');panel.append(adminButton('‹ Назад к списку',()=>{selectedUser=null;load('admin')},'admin-back admin-filled-back'));}
    else if(adminSection==='payment-tariffs'){panel.classList.add('admin-focus-workspace');panel.append(adminButton('‹ Финансы',()=>adminGo('finance'),'admin-back admin-filled-back'));}
    else adminNav(content);
    panel.append(notice);content.append(panel);
   }else content.append(notice);$('message').textContent='';$('freshness').textContent='Данные не получены.';}
  finally{if(seq===generation){$('content').setAttribute('aria-busy','false');lock(false);}}
 }
 async function tryAdmin(){
  $('admin-nav').hidden=true;$('navigation').classList.remove('has-admin');
  try{const a=await request('admin');if(a?.admin===true&&token&&!$('signed').hidden){$('admin-nav').hidden=false;$('navigation').classList.add('has-admin');}}catch{}
 }
 function showApp(){
  $('email-gate').hidden=true;$('entry').hidden=true;$('signed').hidden=false;$('navigation').hidden=false;document.body.classList.remove('entry-mode');
 }
 async function beginSession(d){
  if(!/^vmini_[a-f0-9]{64}$/.test(d.token)||d.scope!=='mini:read'||!Number.isSafeInteger(d.expires_in)||d.expires_in<1||d.expires_in>2592000)throw Error('invalid_response');
  token=d.token;deadline=Date.now()+d.expires_in*1000;scheduleExpiry();
  document.querySelectorAll('#navigation [data-view]').forEach(b=>{b.hidden=b.id==='admin-nav';});
  await persist();lock(false);
 }
 let gateEmail='',gateResendAt=0,gateSending=false;
 function syncGateResend(){const left=Math.max(0,Math.ceil((gateResendAt-Date.now())/1000));const btn=$('gate-resend');btn.disabled=busy||gateSending||$('gate-confirm').disabled||left>0||!gateEmail;btn.textContent='Отправить код повторно'+(left?' · '+left+' с':'');}
 setInterval(()=>{if(!$('email-gate').hidden&&!$('gate-code-step').hidden)syncGateResend();},1000);
 function gateStep(code){
  $('gate-email-step').hidden=code;$('gate-code-step').hidden=!code;
  $('gate-title').textContent=code?'Проверьте почту':'Подтвердите почту';
  $('gate-copy').textContent=code?'Введите шестизначный код из письма.':'Почта нужна для восстановления доступа. Мы отправим шестизначный код.';
  pageEvent(code?'mini-otp':'mini-email');
 }
 $('gate-edit').onclick=()=>{if(busy||gateSending)return;gateStep(false);$('gate-status').textContent='';$('gate-code').value='';};
 async function ensureEmail(state){
  try{
   const s=state||await request('email');
   if(s.email_verified===true){$('email-gate').hidden=true;gateEmail='';gateResendAt=0;$('gate-code').value='';$('gate-email').value='';return true;}
   if(s.email_verified!==false)throw Error('invalid_response');
   gateEmail=s.email||'';
   $('email-gate').hidden=false;$('entry').hidden=true;$('signed').hidden=true;$('navigation').hidden=true;document.body.classList.add('entry-mode');
   $('gate-email').value=gateEmail;const waiting=Number.isSafeInteger(s.challenge_expires_in)&&s.challenge_expires_in>0;gateResendAt=waiting?Date.now()+Math.max(0,s.challenge_expires_in-840)*1000:0;gateStep(waiting);$('gate-code').value='';syncGateResend();
   $('gate-status').textContent=gateEmail?'Адрес '+gateEmail+' ещё не подтверждён.':'Привяжите почту к аккаунту Velora.';
   if(!$('gate-code-step').hidden)$('gate-status').textContent+=' Введите полученный код или повторите отправку.';
   return false;
  }catch(e){throw e;}
 }
 async function openBank(){
  if(!fullBank||!telegramId||!token)return false;
  try{
   const saved=await stored();if(!saved||saved.token!==token)return false;
   sessionStorage.setItem('velora.mini.handoff',JSON.stringify({init_data:initData,id:telegramId}));
   location.replace('/mini/bank'+(fastPayMode?'?fast=1':''));return true;
  }catch{return false;}
 }
 async function enterHome(state){
  if(!await ensureEmail(state))return;
  if((!requestedView||fastPayMode)&&await openBank())return;
  showApp();await load('home');
  if(token&&!$('signed').hidden){await tryAdmin();if(requestedView==='admin'&&!$('admin-nav').hidden)await load('admin');}
  const link=$('full-bank');if(link)link.hidden=!fullBank;
  if(fastPayMode)$('message').textContent='Для сканера Velora Fast Pay откройте полный банк. Проверьте доступ к хранилищу Telegram.';
 }
 async function recoverSession(){
  if(recovering||signedOut()||!initData)return false;
  recovering=true;
  try{const d=await request('exchange',{init_data:initData},null);await beginSession(d);await enterHome();return true;}
  catch{return false;}
  finally{recovering=false;}
 }
 async function exchangeSilently(){
  if(!initData||recovering)return;
  recovering=true;lock(true);$('entry-status').textContent='Подтверждаем Telegram…';
  try{const d=await request('exchange',{init_data:initData},null);await beginSession(d);await enterHome();}
  catch(e){
   $('entry-status').textContent=say(e);
   if(e.message==='mini_not_linked'||e.message==='mini_not_enabled'){$('open-web').hidden=false;$('register-box').hidden=e.message!=='mini_not_linked';$('register-label').hidden=e.message!=='mini_not_linked';}
   else $('connect').hidden=false;
  }
  finally{recovering=false;lock(false);if(window.__miniReady)window.__miniReady();}
 }
 $('connect').onclick=async()=>{setSignedOut(false);if(token){lock(true);try{await enterHome();return}catch(e){if(e.message!=='unauthorized'){$('entry-status').textContent=say(e);return}await forget();token=null;}finally{lock(false)}}await exchangeSilently();};
 $('open-web').onclick=e=>{e.preventDefault();const url=location.origin+'/bank#telegram';if(tg?.openLink)try{tg.openLink(url);return}catch{}location.href=url;};
 async function sendGateCode(resend=false){
  const email=resend?gateEmail:$('gate-email').value.trim().toLowerCase();
  if(busy||gateSending||(email===gateEmail&&Date.now()<gateResendAt)){syncGateResend();return;}
  if(!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)){$('gate-status').textContent='Введите корректный email.';return;}
  const b=$('gate-send');if(b.disabled)return;const seq=generation;gateSending=true;b.disabled=true;syncGateResend();$('gate-status').textContent='Отправляем код…';
  try{const d=await request('email',{email});if(seq!==generation||!token)return;gateEmail=d.email||email;$('gate-email').value=gateEmail;if(d.email_sent!==true){gateStep(false);throw Error('smtp_unavailable');}gateResendAt=Date.now()+60000;gateStep(true);$('gate-code').value='';$('gate-status').textContent='Код отправлен на '+gateEmail;}
  catch(e){if(seq===generation){if(e.message==='smtp_unavailable'){gateResendAt=0;gateStep(false);$('gate-code').value='';} $('gate-status').textContent=say(e);}}
  finally{gateSending=false;b.disabled=false;syncGateResend();}
 }
 $('gate-send').onclick=()=>sendGateCode(false);$('gate-resend').onclick=()=>sendGateCode(true);
 $('gate-confirm').onclick=async()=>{
  const code=$('gate-code').value.trim();
  if(!/^\d{6}$/.test(code)){$('gate-status').textContent='Введите шестизначный код.';return;}
  const b=$('gate-confirm');if(b.disabled||gateSending)return;b.disabled=true;$('gate-edit').disabled=true;syncGateResend();$('gate-status').textContent='Проверяем код…';
  try{await request('email/confirm',{email:gateEmail,code});$('email-gate').hidden=true;$('gate-status').textContent='';await enterHome();}
  catch(e){$('gate-status').textContent=e.message==='invalid_action'?'Неверный или просроченный код. Запросите новый при необходимости.'+(e.requestId?' · ID: '+e.requestId:''):say(e);}
  finally{b.disabled=false;$('gate-edit').disabled=false;syncGateResend();}
 };
 $('gate-signout').onclick=()=>$('signout').click();
 $('register').onclick=async()=>{
  if(busy||!initData)return;
  const username=$('reg-username').value.trim().toLowerCase();
  if(!/^[a-z0-9_]{3,32}$/.test(username)){$('entry-status').textContent=messages.invalid_action;return;}
  lock(true);$('entry-status').textContent='Создаём аккаунт…';const seq=++generation;
  try{const d=await request('register',{init_data:initData,username},null);if(seq!==generation)return;await beginSession(d);await enterHome();}
  catch(e){if(seq===generation){$('entry-status').textContent=say(e);lock(false);}}
  finally{if(seq===generation)lock(false);}
 };
 for(const b of document.querySelectorAll('[data-view]'))b.onclick=()=>{if(b.dataset.view==='admin'&&!adminMode){try{sessionStorage.setItem('velora.mini.handoff',JSON.stringify({init_data:initData,id:telegramId}));}catch{}location.assign('/mini?view=admin');return;}load(b.dataset.view);};
 $('signout').onclick=async()=>{
  if(busy)return;const t=token;
  if(adminMode){end('Административная сессия завершена. Закройте Mini App.');try{await request('logout',{},t)}catch{}return;}
  setSignedOut(true);end('Сессия завершена локально.');lock(true);await forget();
  try{await request('logout',{},t);$('entry-status').textContent='Сессия завершена.';}catch{$('entry-status').textContent='Локальный выход выполнен. Серверная сессия истечёт сама.';}finally{lock(false);}
 };
 $('close').onclick=()=>tg?.close?.();
 if($('full-bank'))$('full-bank').onclick=async()=>{if(!await openBank())$('message').textContent='Не удалось открыть полный банк. Проверьте доступ к хранилищу Telegram.';};
 document.addEventListener('visibilitychange',()=>{if(!document.hidden&&token&&Date.now()>=deadline)end(messages.unauthorized);});
 document.body.classList.add('entry-mode');
 if(window.visualViewport){let raf=0;const update=()=>{if(raf)return;raf=requestAnimationFrame(()=>{raf=0;document.documentElement.style.setProperty('--mini-vh',Math.round(window.visualViewport.height)+'px');});};update();window.visualViewport.addEventListener('resize',update,{passive:true});}
 document.addEventListener('visibilitychange',()=>document.body.classList.toggle('app-background',document.hidden));
 const pre=$('velora-preloader');
 let preTimer=null;
 const hidePre=()=>{if(window.VeloraIntro){window.VeloraIntro.finish();return;}clearTimeout(preTimer);preTimer=setTimeout(()=>{if(pre&&!pre.classList.contains('is-done'))pre.classList.add('is-done')},120);};
 window.__miniReady=hidePre;
 if(initData)$('close').hidden=false;
 try{tg?.ready?.();tg?.expand?.();}catch{}
 if(adminMode){
  document.body.classList.add('admin-mode');
  $('entry').querySelector('h1').textContent='Администрирование';
  $('entry').querySelector('.entry-copy').textContent='Доступ только для разрешённых Telegram ID. Откройте панель из личного чата с ботом.';
  $('entry-status').textContent='Проверяем административный доступ…';
  $('connect').hidden=true;
  try{
   if(!tg||!initData)throw Error('unauthorized');
   const d=await request('admin/exchange',{init_data:initData},null);
   if(!/^vown_[a-f0-9]{64}$/.test(d.token)||d.scope!=='owner:admin'||!Number.isSafeInteger(d.expires_in)||d.expires_in<1||d.expires_in>900)throw Error('invalid_response');
   token=d.token;deadline=Date.now()+d.expires_in*1000;scheduleExpiry();
   showApp();$('navigation').hidden=true;$('admin-nav').hidden=false;
   $('welcome').textContent='Управление платформой';
   $('signed').insertBefore($('message'),$('content'));
   const info=$('signed').querySelector('.information');
   info.querySelector('h2').textContent='Административная сессия';
   info.querySelector('p').textContent='Срок действия — 15 минут. Доступ проверяется сервером при каждом запросе.';
   await load('admin');
  }catch(e){end(say(e));$('close').hidden=!tg;}
  finally{hidePre();}
  return;
 }
 const saved=initData&&!signedOut()?await stored():null;
 if(initData&&signedOut()){
  await forget();$('connect').hidden=false;$('entry-status').textContent='Вы вышли из аккаунта. Для входа нажмите кнопку ниже.';hidePre();
 }else if(saved){
  token=saved.token;deadline=saved.deadline;view='home';
  scheduleExpiry();
  request('resume',{init_data:initData}).then(async state=>{if(!Number.isSafeInteger(state.expires_in)||state.expires_in<1||state.expires_in>2592000)throw Error('invalid_response');deadline=Date.now()+state.expires_in*1000;scheduleExpiry();await persist();return enterHome(state);}).catch(async e=>{if(e.message==='unauthorized'){await forget();token=null;clearTimeout(expiry);await exchangeSilently();}else{$('entry-status').textContent=say(e);$('connect').hidden=false;}}).finally(hidePre);
 }else if(initData){
  exchangeSilently().finally(hidePre);
 }else{
  $('entry-status').textContent='Откройте приложение из личного чата с ботом командой /app. В обычном браузере вход Mini App недоступен.';$('close').hidden=!initData;
  hidePre();
 }
 setInterval(()=>{if(adminMode||document.hidden||busy||$('signed').hidden||!token)return;const el=document.activeElement;if(el&&['INPUT','TEXTAREA','SELECT'].includes(el.tagName))return;load(view);},60000);
})();
