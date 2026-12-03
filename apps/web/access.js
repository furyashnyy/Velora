'use strict';
let accessSeq=0,loginSeq=0,sessionItems=[],sessionHasOthers=false,sessionPage=0,loginPage=0,loginCursors=[null],loginNext=null;
const SESSION_PAGE_SIZE=5;
function updatePager(id,page,hasNext,hasItems){const box=$(id);box.hidden=!hasItems||(page===0&&!hasNext);box.querySelector('output').textContent='Страница '+(page+1);box.querySelector('[data-prev]').disabled=page===0;box.querySelector('[data-next]').disabled=!hasNext;}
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
async function loadLoginHistory(page=0){
 if(!token)return;
 const e=epoch,s=++loginSeq;
 const box=$('login-pager'),prev=box.querySelector('[data-prev]'),next=box.querySelector('[data-next]');
 prev.disabled=true;next.disabled=true;
 try{
  const cursor=loginCursors[page];
  const d=await api('/security/login-history'+(cursor?'?before='+encodeURIComponent(cursor):''));
  if(e!==epoch||s!==loginSeq)return;
  loginPage=page;loginNext=d.next_cursor||null;loginCursors[page+1]=loginNext;
  const el=$('session-events');el.replaceChildren();
  const items=d.items||[];
  for(const x of items)row(el,'Успешный вход',dateLabel(x.created_at),'');
  if(!items.length)el.textContent='Нет записей о входах.';
  updatePager('login-pager',loginPage,!!loginNext,items.length>0||loginPage>0);
  msg('login-message');
 }catch(error){
  if(e!==epoch||s!==loginSeq)return;
  prev.disabled=loginPage===0;next.disabled=!loginNext;
  msg('login-message',err(error),true);
 }
}
function resetLoginPager(){
 loginSeq++;loginPage=0;loginCursors=[null];loginNext=null;
 $('login-pager').hidden=true;
 $('session-events').replaceChildren();
 msg('login-message');
}
for(const [id,action] of [['session-pager',step=>{sessionPage+=step;renderSessions();}],['login-pager',step=>loadLoginHistory(loginPage+step)]]){
 $(id).querySelector('[data-prev]').onclick=()=>action(-1);
 $(id).querySelector('[data-next]').onclick=()=>action(1);
}

Object.assign(errors,{current_session:'Для текущей сессии используйте обычный выход.',session_not_found:'Сессия уже завершена или недоступна.',developer_key_not_found:'Ключ недоступен.',developer_key_limit:'Разрешено не более пяти действующих ключей.',scope_denied:'Недостаточно прав ключа.',invalid_action:'Проверьте параметры операции.'});
function resetAccess(){accessSeq++;resetLoginPager();sessionItems=[];sessionHasOthers=false;sessionPage=0;$('session-pager').hidden=true;$('revoke-others').disabled=true;for(const id of ['session-list','session-events','key-list','key-secret'])$(id).replaceChildren();$('key-secret').hidden=true;$('key-form').reset();msg('session-message');msg('key-message');}
function accessItem(title,subtitle){const box=document.createElement('div');box.className='application-item';const h=document.createElement('h3'),p=document.createElement('p');h.textContent=title;p.textContent=subtitle;p.className='muted';box.append(h,p);return box;}
function accessButton(title,fn){const b=document.createElement('button');b.type='button';b.className='soft';b.textContent=title;b.onclick=()=>fn(b);return b;}
async function loadAccessView(view){if(!token||!['sessions','api-keys'].includes(view))return;const e=epoch,s=++accessSeq;if(view==='sessions'&&loginCursors.length===1)void loadLoginHistory();try{const d=await api(view==='sessions'?'/security/sessions':'/developer/keys');if(e!==epoch||s!==accessSeq)return;
 if(view==='sessions'){sessionItems=d.items;sessionHasOthers=d.has_others??sessionItems.some(x=>!x.current);renderSessions();}
 else{$('key-list').replaceChildren();for(const x of d.items){const box=accessItem(x.label,x.scope+' · '+(x.active?'Действует до '+dateLabel(x.expires_at):x.revoked_at?'Отозван':'Истёк'));if(x.active)box.append(accessButton('Отозвать',b=>accessMutation('/developer/keys/'+x.id+'/revoke','api-keys',b,'Отозвать ключ? Интеграция перестанет работать.')));$('key-list').append(box);}if(!d.items.length)$('key-list').textContent='Ключей пока нет.';}
}catch(error){if(e===epoch&&s===accessSeq)msg(view==='sessions'?'session-message':'key-message',err(error),true);}}
async function accessMutation(path,view,b,prompt){if(!confirm(prompt))return;const e=epoch;b.disabled=true;const m=view==='sessions'?'session-message':'key-message';try{await api(path,'POST');if(e===epoch){msg(m,'Доступ прекращён.');await loadAccessView(view);}}catch(error){if(e===epoch){msg(m,err(error),true);b.disabled=false;}}finally{if(b.isConnected&&b.id!=='revoke-others')b.disabled=false;}}
$('revoke-others').onclick=()=>accessMutation('/security/sessions/revoke-others','sessions',$('revoke-others'),'Завершить все другие активные сессии?');$('session-refresh').onclick=()=>{resetLoginPager();void loadAccessView('sessions');};$('key-refresh').onclick=()=>loadAccessView('api-keys');
$('key-form').onsubmit=async ev=>{ev.preventDefault();if(!confirm('Выдать ключ только для выбранного чтения? Он будет действовать независимо от сессии до отзыва или истечения срока.'))return;const e=epoch,s=accessSeq,b=$('key-submit'),code=$('key-mfa').value.trim();$('key-mfa').value='';b.disabled=true;$('key-secret').hidden=true;$('key-secret').textContent='';try{const d=await api('/developer/keys','POST',{label:$('key-label').value.trim(),scope:$('key-scope').value,...(code?{code}:{})});if(e!==epoch)return;if(s===accessSeq&&!$('key-form').closest('[data-panel]').hidden){$('key-secret').textContent=d.key;$('key-secret').hidden=false;msg('key-message','Сохраните ключ сейчас. Повторно он не отображается.');$('key-form').reset();}await loadAccessView('api-keys');}catch(error){if(e===epoch)msg('key-message',err(error)+' При потере ответа проверьте список ключей перед выпуском нового.',true);}finally{b.disabled=false;}};
