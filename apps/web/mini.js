'use strict';
(async () => {
 const $=id=>document.getElementById(id), tg=window.Telegram?.WebApp;
 let token=null,deadline=0,expiry=null,view='home',generation=0,busy=false,recovering=false;
 let initData=tg?.initData||'';
 if(!initData){try{initData=JSON.parse(sessionStorage.getItem('velora.mini.handoff')||'null')?.init_data||''}catch{}}
 let telegramId='';try{const id=JSON.parse(new URLSearchParams(initData).get('user')||'null')?.id;if(Number.isSafeInteger(id)&&id>0)telegramId=String(id);}catch{}
 const namespace=encodeURIComponent(telegramId);
 const STORE='velora.mini.session.'+namespace, SIGNED_OUT='velora.mini.signed-out.'+namespace;
 const requestedView=new URLSearchParams(location.search).get('view');
 const adminMode=requestedView==='admin', fastPayMode=requestedView==='fast-pay';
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
  ++generation;token=null;ownerConsole?.reset();deadline=0;clearTimeout(expiry);if(!adminMode)forget();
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
 let ownerConsole;
 const consoleForOwner=()=>ownerConsole??=window.VeloraOwnerConsole.create({
  $,tg,node,row,date,amount,code,say,request,lock,load,adminMode,
  get busy(){return busy;},get authenticated(){return !!token;},
  get generation(){return generation;},get view(){return view;}
 });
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
   const d=view==='admin'?await request('admin/'+consoleForOwner().path()):await request('view/'+view);
   if(seq!==generation||!token)return;
   if(view==='admin')ownerConsole.renderPage(d);
   else{render(d);const c=$('content');c.classList.remove('panel-enter');void c.offsetWidth;c.classList.add('panel-enter');}
  }catch(e){if(seq!==generation)return;if(e.message==='unauthorized'){if(!adminMode&&await recoverSession())return;end(messages.unauthorized);return;}
   if(e.message==='email_verification_required'){try{await ensureEmail();return}catch{end(messages.unauthorized);return}}
   if(view==='admin'&&e.message==='forbidden'){if(adminMode){end(say(e));return;}$('admin-nav').hidden=true;$('navigation').classList.remove('has-admin');await load('home');return;}
   $('content').replaceChildren();
   const notice=node('div',null,'mini-error');notice.append(node('p',say(e),'muted'));
   const retry=node('button','Повторить','primary');retry.type='button';retry.onclick=()=>load(view);notice.append(retry);
   if(view==='admin'){
    if(ownerConsole)ownerConsole.renderError(notice);else content.append(notice);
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
   const invoice=new URLSearchParams(location.search).get('invoice')||'';
   const valid=/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(invoice);
   location.replace('/mini/bank'+(fastPayMode?'?fast=1'+(valid?'&checkout='+invoice:''):''));return true;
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
