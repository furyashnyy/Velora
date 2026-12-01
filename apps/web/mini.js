'use strict';
(() => {
 const $=id=>document.getElementById(id), tg=window.Telegram?.WebApp;
 let token=null,ownerToken=null,ownerMode=false,deadline=0,expiry=null,view='home',generation=0,busy=false,recovering=false;
 const STORE='velora.mini.session', SIGNED_OUT='velora.mini.signed-out';
 function signedOut(){try{return localStorage.getItem(SIGNED_OUT)==='1'}catch{return false}}
 function setSignedOut(value){try{if(value)localStorage.setItem(SIGNED_OUT,'1');else localStorage.removeItem(SIGNED_OUT)}catch{}}
 function persist(){if(!token)return;try{localStorage.setItem(STORE,JSON.stringify({token,deadline,view}))}catch{}}
 function forget(){try{localStorage.removeItem(STORE)}catch{}try{sessionStorage.removeItem(STORE)}catch{}}
 function stored(){try{const s=JSON.parse(localStorage.getItem(STORE)||'null');if(s&&typeof s.token==='string'&&Number(s.deadline)>Date.now()+2000)return s}catch{}return null}
 const titles={home:'Счета',history:'История операций',notifications:'Уведомления',cards:'Виртуальные карты',admin:'Админ-панель'};
 const names={transfer:'Перевод',grant:'Стартовый грант',daily_grant:'Ежедневный грант',rtgs:'Межбанковский перевод',payment_hold:'Резерв оплаты',payment_capture:'Оплата',payment_refund:'Возврат',shop_purchase:'Покупка',cashback:'Кешбэк',fx_trade:'Валютная сделка',support_reply:'Ответ поддержки',money_requested:'Запрос денег',money_request_paid:'Запрос оплачен'};
 const messages={smtp_unavailable:'Сервис отправки почты временно недоступен. Повторите позже.',email_verification_required:'Подтвердите адрес электронной почты.',unauthorized:'Сессия или данные входа истекли. Закройте Mini App и откройте снова.',mini_not_enabled:'Доступ не включён. В веб-банке откройте профиль → Telegram и разрешите Mini App.',mini_not_linked:'Этот Telegram не привязан к аккаунту Velora. Привяжите его в веб-банке: Профиль → Telegram.',mini_disabled:'Mini App не настроен сервером.',mini_replay:'Этот запуск уже использован. Закройте Mini App и откройте снова.',rate_limited:'Слишком много попыток. Попробуйте позже.',duplicate:'Этот Telegram уже привязан к аккаунту Velora. Войдите в него.',username_unavailable:'Это имя уже занято. Выберите другое.',invalid_action:'Имя: 3–32 латинских строчных символа, цифры или _.',database_error:'Сервис временно недоступен.'};
 const say=e=>messages[e.message]||'Не удалось получить данные. Проверьте соединение.';
 const node=(tag,text,cls)=>{const x=document.createElement(tag);if(text!=null)x.textContent=String(text);if(cls)x.className=cls;return x;};
 const locale=()=>window.VeloraI18n?window.VeloraI18n.locale():'ru-RU';
 const date=s=>{const d=new Date(s);return Number.isNaN(d.getTime())?'Дата недоступна':d.toLocaleString(locale());};
 const code=s=>String(s||'').replace(/^SIM:/,'');
 const amount=(n,c)=>{if(typeof n!=='string'||! /^-?\d{1,40}$/.test(n))throw Error('invalid_amount');const v=BigInt(n),a=v<0n?-v:v;const en=locale()==='en-US';return (v<0n?'−':'')+(a/100n).toLocaleString(locale())+(en?'.':',')+String(a%100n).padStart(2,'0')+' '+code(c);};
 function lock(v){busy=v;for(const b of document.querySelectorAll('button:not(#theme):not(#close)'))b.disabled=v;}
 async function request(path,body,credential=token){
  const options={cache:'no-store',credentials:'omit',headers:{'Accept':'application/json'},redirect:'error',signal:AbortSignal.timeout(15000)};
  if(credential)options.headers.Authorization='Bearer '+credential;
  if(body!==undefined){options.method='POST';options.headers['Content-Type']='application/json';options.body=JSON.stringify(body);}
  const r=await fetch('/api/v1/mini/'+path,options);const d=await r.json();if(!r.ok)throw Error(d.error||'server_error');return d;
 }
 function end(message){
  ++generation;token=null;ownerToken=null;ownerMode=false;deadline=0;clearTimeout(expiry);forget();
  document.querySelectorAll('#navigation [data-view]').forEach(b=>{b.hidden=b.id==='admin-nav';});
  $('admin-nav').hidden=true;$('navigation').classList.remove('has-admin','owner-mode');
  $('content').replaceChildren();$('welcome').textContent='Личный кабинет';$('message').textContent='';$('freshness').textContent='';$('signed').hidden=true;$('navigation').hidden=true;view='home';
  const gate=$('email-gate');if(gate)gate.hidden=true;
  $('entry').hidden=false;$('connect').hidden=!tg?.initData;$('register-box').hidden=true;$('register-label').hidden=true;$('open-web').hidden=true;$('owner-connect').hidden=true;$('close').hidden=!tg;$('entry-status').textContent=message;document.body.classList.add('entry-mode');lock(false);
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
  }else if(view==='admin'){
   const m=d.maintenance||{};
   box.append(node('p','Только чтение · владелец платформы','muted'));
   for(const [label,value] of [['Аккаунты',d.users],['Активные сессии',d.sessions],['Учреждения',d.institutions],['Проводки',d.journals],['Ошибки фоновых задач',m.failures??0]])box.append(row(label,'',String(value??'—')));
   box.append(row('Версия',String(d.version),''));box.append(row('Снимок','',date(d.as_of)));
  }else if(view==='cards'){
   const designs={azure:'Azure',midnight:'Midnight',lilac:'Lilac'},statuses={active:'Активна',frozen:'Заморожена',closed:'Закрыта'};
   for(const a of d.items||[])box.append(row('Velora '+(designs[a.design]||a.design),(statuses[a.status]||a.status)+' · до '+date(a.expires_at)));
  }
  if(!box.children.length)box.append(node('p','Нет данных.','muted'));
  $('freshness').textContent='Данные на '+date(d.as_of);
 }
 async function load(next){
  if((!token&&!ownerToken)||$('signed').hidden)return;
  if(ownerMode)next='admin';
  if(!ownerMode&&Date.now()>=deadline){end(messages.unauthorized);return;}
  view=next;if(token)persist();const seq=++generation;lock(true);
  $('title').textContent=titles[view];const sk=node('div',null,'mini-skeleton');sk.append(node('i'),node('i'),node('i'));$('content').replaceChildren(sk);$('content').setAttribute('aria-busy','true');$('freshness').textContent='';$('message').textContent='';
  for(const b of document.querySelectorAll('[data-view]')){if(b.dataset.view===view)b.setAttribute('aria-current','page');else b.removeAttribute('aria-current');}
  try{
   const credential=ownerMode?ownerToken:token;
   const d=view==='admin'?await request('admin',undefined,credential):await request('view/'+view,undefined,credential);
   if(seq!==generation||(!token&&!ownerToken))return;
   render(d);const c=$('content');c.classList.remove('panel-enter');void c.offsetWidth;c.classList.add('panel-enter');
  }catch(e){if(seq!==generation)return;if(e.message==='unauthorized'){if(await recoverSession())return;end(messages.unauthorized);return;}
   $('content').replaceChildren();
   const notice=node('div',null,'mini-error');notice.append(node('p',say(e),'muted'));
   const retry=node('button','Повторить','primary');retry.type='button';retry.onclick=()=>load(view);notice.append(retry);
   $('content').append(notice);$('message').textContent='';$('freshness').textContent='Данные не получены.';}
  finally{if(seq===generation){$('content').setAttribute('aria-busy','false');lock(false);}}
 }
 async function tryAdmin(){
  try{const a=await request('admin');if(a?.admin===true){$('admin-nav').hidden=false;$('navigation').classList.add('has-admin');}}catch{}
 }
 function showApp(){
  $('entry').hidden=true;$('signed').hidden=false;$('navigation').hidden=false;document.body.classList.remove('entry-mode');
 }
 function beginSession(d){
  if(!/^vmini_[a-f0-9]{64}$/.test(d.token)||d.scope!=='mini:read'||!Number.isSafeInteger(d.expires_in)||d.expires_in<1||d.expires_in>2592000)throw Error('invalid_response');
  token=d.token;deadline=Date.now()+d.expires_in*1000;clearTimeout(expiry);expiry=setTimeout(()=>end(messages.unauthorized),d.expires_in*1000);
  $('navigation').classList.remove('owner-mode');
  document.querySelectorAll('#navigation [data-view]').forEach(b=>{b.hidden=b.id==='admin-nav';});
  persist();lock(false);
 }
 let gateEmail='';
 async function ensureEmail(){
  try{
   const s=await request('email');
   if(s.email_verified===true){$('email-gate').hidden=true;return true;}
   if(s.email_verified!==false)throw Error('invalid_response');
   gateEmail=s.email||'';
   $('email-gate').hidden=false;$('entry').hidden=true;$('signed').hidden=true;$('navigation').hidden=true;document.body.classList.add('entry-mode');
   $('gate-email').value=gateEmail;$('gate-email-step').hidden=false;$('gate-code-step').hidden=true;$('gate-dev').hidden=true;
   $('gate-status').textContent=gateEmail?'Адрес '+gateEmail+' ещё не подтверждён.':'Привяжите почту к аккаунту Velora.';
   return false;
  }catch(e){throw e;}
 }
 async function enterHome(){if(!await ensureEmail())return;showApp();await load('home');if(token&&!$('signed').hidden)await tryAdmin();}
 async function recoverSession(){
  if(recovering||ownerMode||signedOut()||!tg?.initData)return false;
  recovering=true;
  try{const d=await request('exchange',{init_data:tg.initData},null);beginSession(d);await enterHome();return true;}
  catch{return false;}
  finally{recovering=false;}
 }
 async function exchangeSilently(){
  if(!tg?.initData||recovering)return;
  recovering=true;lock(true);$('entry-status').textContent='Подтверждаем Telegram…';
  try{const d=await request('exchange',{init_data:tg.initData},null);beginSession(d);await enterHome();}
  catch(e){
   $('entry-status').textContent=say(e);
   if(e.message==='mini_not_linked'||e.message==='mini_not_enabled'){$('open-web').hidden=false;$('register-box').hidden=e.message!=='mini_not_linked';$('register-label').hidden=e.message!=='mini_not_linked';}
   else $('connect').hidden=false;
  }
  finally{recovering=false;lock(false);if(window.__miniReady)window.__miniReady();}
 }
 function beginOwner(d){
  if(!/^vown_[a-f0-9]{64}$/.test(d.token)||d.scope!=='owner:read')throw Error('invalid_response');
  ownerToken=d.token;ownerMode=true;
  $('entry').hidden=true;$('signed').hidden=false;$('navigation').hidden=false;document.body.classList.remove('entry-mode');
  $('navigation').classList.add('owner-mode','has-admin');$('admin-nav').hidden=false;
  document.querySelectorAll('#navigation [data-view]').forEach(b=>{if(b.dataset.view!=='admin')b.hidden=true;});
  lock(false);
 }
 $('connect').onclick=async()=>{setSignedOut(false);if(token){lock(true);try{await enterHome();return}catch(e){if(e.message!=='unauthorized'){$('entry-status').textContent=say(e);return}forget();token=null;}finally{lock(false)}}await exchangeSilently();};
 $('open-web').onclick=e=>{e.preventDefault();const url=location.origin+'/bank#telegram';if(tg?.openLink)try{tg.openLink(url);return}catch{}location.href=url;};
 $('gate-send').onclick=async()=>{
  const email=$('gate-email').value.trim().toLowerCase();
  if(!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)){$('gate-status').textContent='Введите корректный email.';return;}
  const b=$('gate-send');b.disabled=true;$('gate-status').textContent='Отправляем код…';
  try{const d=await request('email',{email});gateEmail=d.email||email;$('gate-email').value=gateEmail;$('gate-code-step').hidden=false;$('gate-status').textContent=d.email_sent?'Код отправлен на '+gateEmail:'Код создан. Введите его ниже.';if(d.dev_code){$('gate-dev').hidden=false;$('gate-dev').textContent='Код для разработки: '+d.dev_code;$('gate-code').value=d.dev_code;}$('gate-code').focus();}
  catch(e){$('gate-status').textContent=say(e);}
  finally{b.disabled=false;}
 };
 $('gate-confirm').onclick=async()=>{
  const code=$('gate-code').value.trim();
  if(!/^\d{6}$/.test(code)){$('gate-status').textContent='Введите шестизначный код.';return;}
  const b=$('gate-confirm');b.disabled=true;$('gate-status').textContent='Проверяем код…';
  try{await request('email/confirm',{email:gateEmail,code});$('email-gate').hidden=true;$('gate-status').textContent='';await enterHome();}
  catch(e){$('gate-status').textContent=say(e);}
  finally{b.disabled=false;}
 };
 $('gate-signout').onclick=()=>$('signout').click();
 $('register').onclick=async()=>{
  if(busy||!tg?.initData)return;
  const username=$('reg-username').value.trim().toLowerCase();
  if(!/^[a-z0-9_]{3,32}$/.test(username)){$('entry-status').textContent=messages.invalid_action;return;}
  lock(true);$('entry-status').textContent='Создаём аккаунт…';const seq=++generation;
  try{const d=await request('register',{init_data:tg.initData,username},null);if(seq!==generation)return;beginSession(d);await enterHome();}
  catch(e){if(seq===generation){$('entry-status').textContent=say(e);lock(false);}}
  finally{if(seq===generation)lock(false);}
 };
 $('owner-connect').onclick=async()=>{
  if(busy||!tg?.initData)return;lock(true);const seq=++generation;
  try{const d=await request('owner',{init_data:tg.initData},null);if(seq!==generation)return;beginOwner(d);await load('admin');}
  catch(e){if(seq===generation){$('entry-status').textContent=say(e);lock(false);}}
  finally{if(seq===generation)lock(false);}
 };
 for(const b of document.querySelectorAll('[data-view]'))b.onclick=()=>load(b.dataset.view);
 $('signout').onclick=async()=>{
  if(busy)return;const t=ownerMode?ownerToken:token;setSignedOut(true);end('Сессия завершена локально.');lock(true);
  try{await request('logout',{},t);$('entry-status').textContent='Сессия завершена.';}catch{$('entry-status').textContent='Локальный выход выполнен. Серверная сессия истечёт сама.';}finally{lock(false);}
 };
 $('close').onclick=()=>tg?.close?.();
 document.addEventListener('visibilitychange',()=>{if(!document.hidden&&token&&!ownerMode&&Date.now()>=deadline)end(messages.unauthorized);});
 document.body.classList.add('entry-mode');
 const pre=$('velora-preloader');
 let preTimer=null;
 const hidePre=()=>{clearTimeout(preTimer);preTimer=setTimeout(()=>{if(pre&&!pre.classList.contains('is-done'))pre.classList.add('is-done')},120);};
 window.__miniReady=hidePre;
 if(tg?.initData)$('close').hidden=false;
 try{tg?.ready?.();tg?.expand?.();}catch{}
 const saved=tg?.initData&&!signedOut()?stored():null;
 if(tg?.initData&&signedOut()){
  forget();$('connect').hidden=false;$('entry-status').textContent='Вы вышли из аккаунта. Для входа нажмите кнопку ниже.';hidePre();
 }else if(saved){
  token=saved.token;deadline=saved.deadline;view='home';
  clearTimeout(expiry);expiry=setTimeout(()=>end(messages.unauthorized),Math.max(1,deadline-Date.now()));
  enterHome().catch(async e=>{if(e.message==='unauthorized'){forget();token=null;clearTimeout(expiry);await exchangeSilently();}else{$('entry-status').textContent=say(e);$('connect').hidden=false;}}).finally(hidePre);
 }else if(tg?.initData){
  exchangeSilently().finally(hidePre);
 }else{
  $('entry-status').textContent='Откройте приложение из личного чата с ботом командой /app. В обычном браузере вход Mini App недоступен.';$('close').hidden=!tg?.initData;
  hidePre();
 }
 setTimeout(hidePre,4500);
 setInterval(()=>{if(document.hidden||busy||$('signed').hidden||(!token&&!ownerToken))return;const el=document.activeElement;if(el&&['INPUT','TEXTAREA','SELECT'].includes(el.tagName))return;load(view);},60000);
})();
