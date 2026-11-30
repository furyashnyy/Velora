'use strict';
(() => {
 const $=id=>document.getElementById(id), tg=window.Telegram?.WebApp;
 let token=null,deadline=0,expiry=null,view='home',generation=0,busy=false,adminData=null;
 const titles={home:'Счета',history:'История операций',notifications:'Уведомления',cards:'Виртуальные карты',admin:'Админ-панель'};
 const names={transfer:'Перевод',grant:'Стартовый грант',daily_grant:'Ежедневный грант',rtgs:'Межбанковский перевод',payment_hold:'Резерв оплаты',payment_capture:'Оплата',payment_refund:'Возврат',shop_purchase:'Покупка',cashback:'Кешбэк',fx_trade:'Валютная сделка',support_reply:'Ответ поддержки',money_requested:'Запрос денег',money_request_paid:'Запрос оплачен'};
 const messages={unauthorized:'Сессия или данные входа истекли. Закройте Mini App и откройте снова.',mini_not_enabled:'Доступ не разрешён. В веб-банке привяжите Telegram и включите Mini App.',mini_disabled:'Mini App не настроен сервером.',mini_replay:'Этот запуск уже использован. Закройте Mini App и откройте снова.',rate_limited:'Слишком много попыток. Попробуйте позже.',database_error:'Сервис временно недоступен.'};
 const say=e=>messages[e.message]||'Не удалось получить данные. Проверьте соединение.';
 const node=(tag,text,cls)=>{const x=document.createElement(tag);if(text!=null)x.textContent=String(text);if(cls)x.className=cls;return x;};
 const date=s=>{const d=new Date(s);return Number.isNaN(d.getTime())?'Дата недоступна':d.toLocaleString('ru-RU');};
 const code=s=>String(s||'').replace(/^SIM:/,'');
 const amount=(n,c)=>{if(typeof n!=='string'||! /^-?\d{1,40}$/.test(n))throw Error('invalid_amount');const v=BigInt(n),a=v<0n?-v:v;return (v<0n?'−':'')+(a/100n).toLocaleString('ru-RU')+','+String(a%100n).padStart(2,'0')+' '+code(c);};
 function lock(v){busy=v;for(const b of document.querySelectorAll('button:not(#theme):not(#close)'))b.disabled=v;}
 async function request(path,body,credential=token){
  const options={cache:'no-store',credentials:'omit',headers:{'Accept':'application/json'},redirect:'error',signal:AbortSignal.timeout(15000)};
  if(credential)options.headers.Authorization='Bearer '+credential;
  if(body!==undefined){options.method='POST';options.headers['Content-Type']='application/json';options.body=JSON.stringify(body);}
  const r=await fetch('/api/v1/mini/'+path,options);const d=await r.json();if(!r.ok)throw Error(d.error||'server_error');return d;
 }
 function end(message){++generation;token=null;deadline=0;adminData=null;clearTimeout(expiry);$('admin-nav').hidden=true;$('navigation').classList.remove('has-admin');$('content').replaceChildren();$('welcome').textContent='Личный кабинет';$('message').textContent='';$('freshness').textContent='';$('signed').hidden=true;$('navigation').hidden=true;$('entry').hidden=false;$('connect').hidden=true;$('close').hidden=!tg;$('entry-status').textContent=message;lock(false);}
 function theme(dark){document.body.classList.toggle('dark',dark);try{tg?.setHeaderColor?.(dark?'#10141c':'#f1f3f7');tg?.setBackgroundColor?.(dark?'#10141c':'#f1f3f7');}catch{}}
 theme(tg?.colorScheme==='dark'||(!tg&&matchMedia('(prefers-color-scheme: dark)').matches));$('theme').onclick=()=>theme(!document.body.classList.contains('dark'));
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
   box.append(node('p','Версия '+d.version,'muted'));
  }else if(view==='cards'){
   const designs={azure:'Azure',midnight:'Midnight',lilac:'Lilac'},statuses={active:'Активна',frozen:'Заморожена',closed:'Закрыта'};
   for(const a of d.items||[])box.append(row('Velora '+(designs[a.design]||a.design),(statuses[a.status]||a.status)+' · до '+date(a.expires_at)));
  }
  if(!box.children.length)box.append(node('p','Нет данных.','muted'));
  $('freshness').textContent='Данные на '+date(d.as_of);
 }
 async function load(next){if(!token||busy)return;if(Date.now()>=deadline){end(messages.unauthorized);return;}
  view=next;const seq=++generation;lock(true);$('title').textContent=titles[view];$('content').replaceChildren(node('p','Загрузка…','muted'));$('content').setAttribute('aria-busy','true');$('freshness').textContent='';$('message').textContent='';for(const b of document.querySelectorAll('[data-view]')){if(b.dataset.view===view)b.setAttribute('aria-current','page');else b.removeAttribute('aria-current');}
  try{const d=view==='admin'?await request('admin'):await request('view/'+view);if(seq!==generation||!token)return;render(d);const c=$('content');c.classList.remove('panel-enter');void c.offsetWidth;c.classList.add('panel-enter');}catch(e){if(seq!==generation)return;if(e.message==='unauthorized'){end(messages.unauthorized);return;}$('content').replaceChildren();$('message').textContent=say(e);$('freshness').textContent='Данные не получены.';}finally{if(seq===generation){$('content').setAttribute('aria-busy','false');lock(false);}}
 }
 $('connect').onclick=async()=>{if(busy||!tg?.initData)return;lock(true);$('entry-status').textContent='Подтверждаем данные Telegram…';const seq=++generation;
  try{const d=await request('exchange',{init_data:tg.initData},null);if(seq!==generation)return;if(!/^vmini_[a-f0-9]{64}$/.test(d.token)||d.scope!=='mini:read'||d.expires_in!==900)throw Error('invalid_response');token=d.token;deadline=Date.now()+d.expires_in*1000;expiry=setTimeout(()=>end(messages.unauthorized),d.expires_in*1000);$('entry').hidden=true;$('signed').hidden=false;$('navigation').hidden=false;lock(false);try{const a=await request('admin');if(a?.admin===true){adminData=a;$('admin-nav').hidden=false;$('navigation').classList.add('has-admin');}}catch{}await load('home');}
  catch(e){if(seq===generation){end(say(e));}}finally{if(seq===generation)lock(false);}
 };
 $('refresh').onclick=()=>load(view);for(const b of document.querySelectorAll('[data-view]'))b.onclick=()=>load(b.dataset.view);
 $('signout').onclick=async()=>{if(busy||!token)return;const t=token;end('Сессия завершена локально.');lock(true);try{await request('logout',{},t);$('entry-status').textContent='Сессия завершена.';}catch{$('entry-status').textContent='Локальный выход выполнен. Серверная сессия может действовать до истечения срока; её можно отозвать в веб-банке.';}finally{lock(false);}};
 $('close').onclick=()=>tg?.close?.();document.addEventListener('visibilitychange',()=>{if(!document.hidden&&token&&Date.now()>=deadline)end(messages.unauthorized);});
 if(tg?.initData){$('entry-status').textContent='Данные Telegram получены. Подтвердите вход в режим чтения.';$('connect').hidden=false;$('close').hidden=false;try{tg.ready();tg.expand();}catch{}}
 else{$('entry-status').textContent='Откройте приложение из личного чата с ботом командой /app. В обычном браузере вход Mini App недоступен.';$('close').hidden=!tg;}
 const pre=$('velora-preloader');
 const hidePre=()=>{if(pre&&!pre.classList.contains('is-done'))setTimeout(()=>pre.classList.add('is-done'),180);};
 if(document.readyState==='complete')hidePre();else window.addEventListener('load',hidePre,{once:true});
 setTimeout(hidePre,900);
 document.addEventListener('pointerdown',e=>{
  const btn=e.target.closest('button');if(!btn||btn.disabled)return;
  const r=btn.getBoundingClientRect(),d=Math.max(r.width,r.height),s=document.createElement('span');
  s.className='v-ripple';s.style.width=s.style.height=d+'px';
  s.style.left=(e.clientX-r.left-d/2)+'px';s.style.top=(e.clientY-r.top-d/2)+'px';
  btn.appendChild(s);s.addEventListener('animationend',()=>s.remove(),{once:true});
 });
})();
