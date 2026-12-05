'use strict';
let accessSeq=0,loginSeq=0,sessionItems=[],sessionHasOthers=false,sessionPage=0,loginPage=0,loginCursors=[null],loginNext=null;
const SESSION_PAGE_SIZE=5, SECURITY_REFRESH_MS=30_000;
let selectedKeyApproval=null,keySecretTimer=0;
function clearKeySecret(){
 clearTimeout(keySecretTimer);
 const output=$('key-secret');
 output.hidden=true;
 output.textContent='';
}
document.addEventListener('visibilitychange',()=>{if(document.hidden)clearKeySecret();});
window.addEventListener('pagehide',clearKeySecret);
let securityViewActive=false,securityRefreshTimer=0,lastSecurityRefresh=0,sessionRead=null,loginRead=null,accessMutationActive=false;
let sessionSnapshot='',loginSnapshot=null,sessionReadFailed=false;
function scheduleSecurityRefresh(){
 clearTimeout(securityRefreshTimer);
 if(securityViewActive&&!document.hidden&&token)securityRefreshTimer=setTimeout(refreshVisibleSecurity,SECURITY_REFRESH_MS);
}
function refreshVisibleSecurity(force=false){
 if(!securityViewActive||document.hidden||!token||accessMutationActive)return;
 if(!force&&Date.now()-lastSecurityRefresh<3000){scheduleSecurityRefresh();return;}
 lastSecurityRefresh=Date.now();
 void loadAccessView('sessions');
 if(!loginRead)void loadLoginHistory(loginPage,true);
 if(typeof refreshMfaStatus==='function')void refreshMfaStatus();
 scheduleSecurityRefresh();
}
function accessView(view){
 if(view!=='api-keys'){selectedKeyApproval=null;clearKeySecret();}
 const active=view==='sessions';
 if(securityViewActive!==active){
   securityViewActive=active;
   if(!active){clearTimeout(securityRefreshTimer);accessSeq++;loginSeq++;sessionRead=loginRead=null;}
   else refreshVisibleSecurity(true);
 }
 if(view==='api-keys')void loadAccessView(view);
}
function resumeSecurityRefresh(){if(document.hidden)clearTimeout(securityRefreshTimer);else refreshVisibleSecurity();}
document.addEventListener('visibilitychange',resumeSecurityRefresh);
window.addEventListener('focus',resumeSecurityRefresh);
window.addEventListener('pageshow',resumeSecurityRefresh);
function updatePager(id,page,hasNext,hasItems){const box=$(id);box.hidden=!hasItems||(page===0&&!hasNext);const label='Страница '+(page+1),out=box.querySelector('output');if(out.textContent!==label)out.textContent=label;box.querySelector('[data-prev]').disabled=page===0;box.querySelector('[data-next]').disabled=!hasNext;}
function renderSessions(){
 const total=sessionItems.length;
 sessionPage=Math.min(sessionPage,Math.max(0,Math.ceil(total/SESSION_PAGE_SIZE)-1));
 $('session-list').replaceChildren();
 for(const x of sessionItems.slice(sessionPage*SESSION_PAGE_SIZE,(sessionPage+1)*SESSION_PAGE_SIZE)){
  const title=x.current?'Текущая сессия':'Другая сессия';
  const box=accessItem(title,'Вход: '+dateLabel(x.created_at)+' · до '+dateLabel(x.expires_at));
  if(!x.current)box.append(accessButton('Завершить',b=>accessMutation('/security/sessions/'+x.id+'/revoke','sessions',b,'Завершить эту сессию?')));
  $('session-list').append(box);
 }
 if(!total)$('session-list').textContent='Нет активных сессий.';
 updatePager('session-pager',sessionPage,(sessionPage+1)*SESSION_PAGE_SIZE<total,total>0);
 $('revoke-others').disabled=!sessionHasOthers;
}
async function loadLoginHistory(page=0,background=false){
 if(!token||!securityViewActive||page<0||(page>0&&!loginCursors[page]))return;
 const request=loginRead={};
 const e=epoch,s=++loginSeq;
 const box=$('login-pager'),prev=box.querySelector('[data-prev]'),next=box.querySelector('[data-next]');
 if(!background){prev.disabled=true;next.disabled=true;}
 try{
  const cursor=loginCursors[page];
  const d=await api('/security/login-history'+(cursor?'?before='+encodeURIComponent(cursor):''));
  if(e!==epoch||s!==loginSeq)return;
  const items=d.items||[];
  if(!items.length&&page>0){await loadLoginHistory(page-1,background);return;}
  if((d.next_cursor||null)!==loginCursors[page+1])loginCursors.length=page+1;
  loginPage=page;loginNext=d.next_cursor||null;loginCursors[page+1]=loginNext;
  const snapshot=JSON.stringify(items);
  if(snapshot!==loginSnapshot){
   loginSnapshot=snapshot;const el=$('session-events');el.replaceChildren();
   for(const x of items)row(el,'Успешный вход',dateLabel(x.created_at),'');
   if(!items.length)el.textContent='Нет записей о входах.';
  }
  updatePager('login-pager',loginPage,!!loginNext,items.length>0||loginPage>0);
  msg('login-message');
 }catch(error){
  if(e!==epoch||s!==loginSeq)return;
  prev.disabled=loginPage===0;next.disabled=!loginNext;
  if(!background||loginSnapshot===null)msg('login-message',err(error),true);
 }finally{if(loginRead===request)loginRead=null;}
}
function resetLoginPager(){
 loginSeq++;loginRead=null;loginPage=0;loginCursors=[null];loginNext=null;loginSnapshot=null;
 $('login-pager').hidden=true;
 $('session-events').replaceChildren();
 msg('login-message');
}
for(const [id,action] of [['session-pager',step=>{sessionPage+=step;renderSessions();}],['login-pager',step=>loadLoginHistory(loginPage+step)]]){
 $(id).querySelector('[data-prev]').onclick=()=>action(-1);
 $(id).querySelector('[data-next]').onclick=()=>action(1);
}

Object.assign(errors,{current_session:'Для текущей сессии используйте обычный выход.',session_not_found:'Сессия уже завершена или недоступна.',developer_key_not_found:'Ключ недоступен.',developer_key_limit:'Разрешено не более пяти действующих ключей.',scope_denied:'Недостаточно прав ключа.',invalid_action:'Проверьте параметры операции.'});
function resetAccess(){selectedKeyApproval=null;clearKeySecret();accessSeq++;securityViewActive=false;accessMutationActive=false;sessionRead=null;sessionSnapshot='';sessionReadFailed=false;lastSecurityRefresh=0;clearTimeout(securityRefreshTimer);resetLoginPager();sessionItems=[];sessionHasOthers=false;sessionPage=0;$('session-pager').hidden=true;$('revoke-others').disabled=true;for(const id of ['session-list','session-events','key-list','key-secret'])$(id).replaceChildren();$('key-secret').hidden=true;$('key-form').reset();msg('session-message');msg('key-message');}
function accessItem(title,subtitle){const box=document.createElement('div');box.className='application-item';const h=document.createElement('h3'),p=document.createElement('p');h.textContent=title;p.textContent=subtitle;p.className='muted';box.append(h,p);return box;}
function accessButton(title,fn){const b=document.createElement('button');b.type='button';b.className='soft';b.textContent=title;b.onclick=()=>fn(b);return b;}
async function loadAccessView(view){if(!token||!['sessions','api-keys'].includes(view))return;
 const isSessions=view==='sessions';if(isSessions&&(!securityViewActive||sessionRead))return;const request={};if(isSessions)sessionRead=request;
 const e=epoch,s=++accessSeq;try{const d=await api(view==='sessions'?'/security/sessions':'/developer/keys');if(e!==epoch||s!==accessSeq)return;
 if(isSessions){if(sessionReadFailed){sessionReadFailed=false;msg('session-message');}const next=d.items||[],other=d.has_others??next.some(x=>!x.current);const snapshot=JSON.stringify([next,other]);if(snapshot!==sessionSnapshot){sessionSnapshot=snapshot;sessionItems=next;sessionHasOthers=other;renderSessions();}}
 else{renderKeyApprovals(d.approvals);for(const x of d.items){const box=accessItem(x.label,x.scope+' · '+(x.active?'Действует до '+dateLabel(x.expires_at):x.revoked_at?'Отозван':'Истёк'));if(x.active)box.append(accessButton('Отозвать',b=>accessMutation('/developer/keys/'+x.id+'/revoke','api-keys',b,'Отозвать ключ? Интеграция перестанет работать.')));$('key-list').append(box);}if(!d.items.length&&!(d.approvals||[]).length)$('key-list').textContent='Ключей пока нет.';}
}catch(error){if(e===epoch&&s===accessSeq&&(!isSessions||!sessionSnapshot)){if(isSessions)sessionReadFailed=true;msg(isSessions?'session-message':'key-message',err(error),true);}}
finally{if(isSessions&&sessionRead===request)sessionRead=null;}}
function renderKeyApprovals(items=[]){
 const list=$('key-list');
 list.replaceChildren();
 if(selectedKeyApproval&&!items.some(x=>x.id===selectedKeyApproval.id))selectedKeyApproval=null;
 for(const x of items){
  const scope=x.scope==='accounts:read'?'Остатки ваших счетов':'История ваших операций';
  const entry=accessItem('Одобрен выпуск ключа',scope+' · До '+dateLabel(x.expires_at));
  entry.append(accessButton('Использовать в форме',()=>{
   selectedKeyApproval={id:x.id,scope:x.scope};
   $('key-scope').value=x.scope;
   msg('key-message','Одобрение выбрано. Задайте название и введите свежий код 2FA.');
   $('key-label').focus();
  }));
  list.append(entry);
 }
}
$('key-scope').addEventListener('change',()=>{
 if(selectedKeyApproval&&$('key-scope').value!==selectedKeyApproval.scope){
  selectedKeyApproval=null;
  msg('key-message','Одобрение снято: выбран другой доступ.');
 }
});
async function accessMutation(path,view,b,prompt){
 const isSessions=view==='sessions';
 if((isSessions&&accessMutationActive)||!confirm(prompt))return;
 const e=epoch,m=isSessions?'session-message':'key-message';b.disabled=true;
 if(isSessions){accessMutationActive=true;sessionReadFailed=false;sessionRead=null;accessSeq++;}
 try{await api(path,'POST');if(e===epoch){msg(m,'Доступ прекращён.');await loadAccessView(view);if(isSessions&&securityViewActive&&!loginRead)void loadLoginHistory(loginPage,true);}}
 catch(error){if(e===epoch)msg(m,err(error),true);}
 finally{if(e===epoch&&isSessions){accessMutationActive=false;scheduleSecurityRefresh();}if(b.isConnected)b.disabled=b.id==='revoke-others'&&!sessionHasOthers;}
}
$('revoke-others').onclick=()=>accessMutation('/security/sessions/revoke-others','sessions',$('revoke-others'),'Завершить все другие активные сессии?');$('key-refresh').onclick=()=>loadAccessView('api-keys');
$('key-form').onsubmit=async ev=>{
 ev.preventDefault();
 const selected=selectedKeyApproval,code=$('key-mfa').value.trim();
 if(selected&&!/^\d{6}$/.test(code)){
  msg('key-message','Для одобренного выпуска нужен свежий шестизначный код 2FA.',true);
  $('key-mfa').focus();return;
 }
 if(!confirm('Выдать ключ только для выбранного чтения? Он будет действовать независимо от сессии до отзыва или истечения срока.'))return;
 const e=epoch,s=accessSeq,b=$('key-submit');
 $('key-mfa').value='';b.disabled=true;clearKeySecret();
 try{
  const d=await api('/developer/keys','POST',{label:$('key-label').value.trim(),scope:$('key-scope').value,
      ...(code?{code}:{}),...(selected?{approval_id:selected.id}:{})});
  if(e!==epoch)return;
  selectedKeyApproval=null;
  if(s===accessSeq&&!$('key-form').closest('[data-panel]').hidden&&!document.hidden){
   $('key-secret').textContent=d.key;$('key-secret').hidden=false;
   keySecretTimer=setTimeout(clearKeySecret,30000);
   msg('key-message','Сохраните ключ сейчас. Он исчезнет через 30 секунд или при уходе с экрана.');
   $('key-form').reset();
  }
  await loadAccessView('api-keys');
 }catch(error){
  if(e===epoch)msg('key-message',err(error)+' При потере ответа проверьте список ключей перед выпуском нового.',true);
 }finally{b.disabled=false;}
};
