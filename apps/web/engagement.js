'use strict';
let engageSeq=0,badgeSeq=0;
Object.assign(errors,{invalid_notification:'Некорректное уведомление.',notification_not_found:'Уведомление недоступно.',purchase_not_found:'Чек не найден.',cashback_limit:'Дневной лимит исчерпан или сумма слишком мала.',cashback_unavailable:'Кешбэк недоступен.',telegram_disabled:'Бот не настроен на сервере.',telegram_conflict:'Привязка недоступна или срок истёк.'});
function resetEngagement(){resetMiniSettings();engageSeq++;badgeSeq++;for(const id of ['inbox-items','telegram-state','campaign-channels'])$(id).replaceChildren();$('inbox-count').hidden=true;$('telegram-command').hidden=true;$('telegram-command').textContent='';$('telegram-confirm').hidden=true;$('telegram-begin').hidden=true;$('telegram-unlink').hidden=true;for(const id of ['inbox-message','telegram-message','campaign-preference-feedback'])msg(id);}
function setInboxBadge(n){$('inbox-count').hidden=!n;$('inbox-count').textContent=n>99?'99+':String(n||'');$('inbox-button').setAttribute('aria-label',n?'Уведомления: '+n+' непрочитанных':'Уведомления');}
async function refreshInboxBadge(){if(!token)return;const e=epoch,s=++badgeSeq;try{const d=await api('/notifications');if(e===epoch&&s===badgeSeq)setInboxBadge(d.unread);}catch{if(e===epoch&&s===badgeSeq)setInboxBadge(0);}}
const eventNames={money_requested:"Входящий запрос денег",money_request_paid:"Запрос оплачен",money_request_declined:"Запрос отклонён",money_request_cancelled:"Запрос отменён",insurance_premium:"Страховая премия",insurance_payout:"Страховая выплата",share_distribution:"Выплата по долям",money_request:"Оплата запроса",grant:'Стартовый грант',daily_grant:'Ежедневный грант',transfer:'Перевод',rtgs:'Межбанковский перевод',payment_hold:'Резерв оплаты',payment_release:'Освобождение резерва',payment_refund:'Возврат покупки',shop_purchase:'Архивная демо-покупка',cashback:'Кешбэк по архивной покупке',atm_withdraw:'Снятие в виртуальный кошелёк',atm_deposit:'Возврат из виртуального кошелька',savings_open:'Открытие вклада',savings_close:'Возврат вклада',savings_interest:'Проценты по вкладу',loan_issue:'Выдача кредита',loan_principal:'Погашение кредита',loan_interest:'Проценты по кредиту',fx_hold:'Резерв заявки',fx_trade:'Валютная сделка',fx_release:'Освобождение резерва',job_pay:'Оплата задания',share_primary:'Первичное размещение',share_secondary:'Инвестиционная сделка',support_reply:'Ответ поддержки'};
async function loadEngagementView(view){if(!token||!['notifications','telegram'].includes(view))return;const e=epoch,s=++engageSeq;try{const data=await api('/'+view);if(e!==epoch||s!==engageSeq)return;
if(view==='notifications'){void loadCampaignPreferences(e,s);++badgeSeq;setInboxBadge(data.unread);$('inbox-summary').textContent=`${data.unread} непрочитанных · последние 30 дней`;$('inbox-read-all').disabled=!data.unread;$('inbox-items').replaceChildren();for(const n of data.items){const box=element('div',undefined,'inbox-item'+(n.read?'':' unread'));const badge=element('span',undefined,'vm-inbox-icon');const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path');svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('fill','none');svg.setAttribute('stroke','currentColor');svg.setAttribute('stroke-width','1.8');svg.setAttribute('stroke-linecap','round');svg.setAttribute('stroke-linejoin','round');svg.setAttribute('aria-hidden','true');path.setAttribute('d',n.ticket?'M4 5h16v12H9l-5 4zM8 9h8m-8 4h5':n.category==='finance'?'M4 7h15m-4-4 4 4-4 4M20 17H5m4-4-4 4 4 4':'M12 3a5 5 0 0 1 5 5v5l2 3H5l2-3V8a5 5 0 0 1 5-5m-2 17h4');svg.append(path);badge.append(svg);box.append(badge);const info=element('div');info.append(element('h3',n.notice_title||eventNames[n.kind]||(n.category==='finance'?'Операция по счёту':'Уведомление')),element('p',dateLabel(n.created_at)+(n.read?'':' · Новое'),'muted'));if(n.notice_body)info.append(element('p',n.notice_body,'muted'));if(n.amount_minor!==null&&n.amount_minor!==undefined)info.append(element('strong',money(n.amount_minor)+' '+n.currency.replace('SIM:','')));if(n.category==='request')info.append(action('К запросам',()=>show('requests')));if(n.ticket)info.append(action('Открыть обращение',()=>{show('support');openSupport(n.ticket);}));box.append(info);if(!n.read){const b=action('Прочитано',()=>markInbox(n.event_id,b));box.append(b);}$('inbox-items').append(box);}if(!data.items.length)$('inbox-items').append(element('p','Уведомлений пока нет.','muted'));}
if(view==='telegram'){resetMiniSettings();$('telegram-state').replaceChildren();$('telegram-state').append(element('p',data.linked_id?'Привязан Telegram ID '+data.linked_id:data.pending_id?'Ожидает подтверждения Telegram ID '+data.pending_id:data.pending?'Ожидаем команду /link в боте.':data.enabled?'Аккаунт не привязан.':'Бот отключён в конфигурации сервера.'));$('telegram-begin').hidden=!data.enabled||!!data.linked_id;$('telegram-confirm').hidden=!data.enabled||!data.pending_id||!!data.linked_id;$('telegram-confirm').onclick=()=>confirmTelegram(data.pending_id);$('telegram-unlink').hidden=passwordless||(!data.linked_id&&!data.pending);if(!data.pending||data.pending_id){$('telegram-command').hidden=true;$('telegram-command').textContent='';}}
}catch(error){if(e===epoch&&s===engageSeq)msg(view==='notifications'?'inbox-message':view+'-message',err(error),true);}}
async function markInbox(id,b){const e=epoch;b.disabled=true;try{await api('/notifications/read','POST',{event_id:id});if(e===epoch){await loadEngagementView('notifications');msg('inbox-message');}}catch(error){if(e===epoch)msg('inbox-message',err(error),true);}finally{b.disabled=b.id==='inbox-read-all'&&$('inbox-count').hidden;}}
async function telegramAction(op,body,button){const e=epoch;button.disabled=true;try{const d=await api('/telegram/'+op,'POST',body);if(e!==epoch)return;if(op==='begin'){$('telegram-command').textContent=d.command;$('telegram-command').hidden=false;}else{$('telegram-command').textContent='';$('telegram-command').hidden=true;}msg('telegram-message',op==='begin'?'Отправьте команду своему боту в личном чате в течение 5 минут.':op==='confirm'?'Аккаунт привязан.':'Привязка или запрос удалены.');await loadEngagementView('telegram');}catch(error){if(e===epoch)msg('telegram-message',err(error),true);}finally{button.disabled=false;}}
function confirmTelegram(id){if(confirm('Подтвердить Telegram ID '+id+'? Сверьте ID с сообщением в личном чате бота.'))telegramAction('confirm',{telegram_id:id},$('telegram-confirm'));}
$('inbox-read-all').onclick=()=>markInbox(null,$('inbox-read-all'));
$('inbox-refresh').onclick=()=>loadEngagementView('notifications');$('telegram-refresh').onclick=()=>loadEngagementView('telegram');$('telegram-begin').onclick=()=>telegramAction('begin',undefined,$('telegram-begin'));$('telegram-unlink').onclick=()=>{if(confirm('Отменить привязку Telegram?'))telegramAction('unlink',undefined,$('telegram-unlink'));};
// Poll only while a bank session is active, and never leak a previous session's response.
setInterval(()=>{if(token&&!document.hidden)refreshInboxBadge();},45000);

// Consent controls remain in the authenticated web bank; no password is sent to Telegram.
let miniGeneration=0,miniBusy=false;
function resetMiniSettings(){miniGeneration++;miniBusy=false;$('mini-settings').hidden=true;$('mini-password').value='';$('mini-mfa').value='';$('mini-consent-form').hidden=true;$('mini-revoke').hidden=true;$('mini-disable').hidden=true;msg('mini-settings-message');$('mini-settings-status').textContent='';$('mini-events').replaceChildren();for(const b of $('mini-settings').querySelectorAll('button'))b.disabled=false;$('mini-settings-refresh').disabled=false;}
function renderMiniSettings(d){$('mini-settings-status').textContent=(d.enabled?'Разрешено · активных сессий: '+d.active_sessions:'Доступ не разрешён')+(!d.configured?' · сервер не настроен':!d.linked?' · сначала привяжите Telegram':'');$('mini-consent-form').hidden=!(d.configured&&d.linked&&!d.enabled);$('mini-revoke').hidden=!d.enabled;$('mini-disable').hidden=passwordless||!d.enabled;const kinds={enabled:'Доступ разрешён',disabled:'Доступ отключён',revoked:'Сессии отозваны',exchanged:'Вход в Mini App',logout:'Выход из Mini App',password_reset:'Доступ сброшен после смены пароля',unlinked:'Telegram отвязан'};$('mini-events').replaceChildren();for(const x of d.events||[])$('mini-events').append(element('p',(kinds[x.kind]||x.kind)+' · '+dateLabel(x.created_at),'muted'));}
async function miniSettings(action,password,code){if(!token||miniBusy)return;const e=epoch,g=++miniGeneration;miniBusy=true;$('mini-settings').hidden=false;$('mini-settings-status').textContent='Загрузка…';for(const b of $('mini-settings').querySelectorAll('button'))b.disabled=true;$('mini-settings-refresh').disabled=true;msg('mini-settings-message');try{const d=action?await api('/telegram/mini','POST',password?{action,password,...(code?{code}:{})}:{action}):await api('/telegram/mini');if(e!==epoch||g!==miniGeneration)return;renderMiniSettings(d);if(action)msg('mini-settings-message','Настройки обновлены.');}catch(error){if(e===epoch&&g===miniGeneration){$('mini-settings-status').textContent='Не удалось обновить настройки.';msg('mini-settings-message',({mini_disabled:'Mini App не настроен.',mini_not_linked:'Сначала привяжите Telegram.',password_incorrect:'Пароль неверен.'})[error.message]||err(error),true);}}finally{if(e===epoch&&g===miniGeneration){miniBusy=false;for(const b of $('mini-settings').querySelectorAll('button'))b.disabled=false;$('mini-settings-refresh').disabled=false;}}}
$('mini-settings-refresh').onclick=()=>miniSettings();$('mini-consent-form').onsubmit=e=>{e.preventDefault();const p=$('mini-password').value,c=$('mini-mfa').value.trim();$('mini-password').value='';$('mini-mfa').value='';miniSettings('enable',p,c);};$('mini-revoke').onclick=()=>{if(confirm('Завершить все активные сессии Mini App?'))miniSettings('revoke');};$('mini-disable').onclick=()=>{if(confirm('Отключить доступ Mini App и завершить все его сессии?'))miniSettings('disable');};

// Bindings and consent belong to the current session; do not cache them between logins.
let preferenceRequest = 0;
async function loadCampaignPreferences(e, viewSeq) {
  const request = ++preferenceRequest;
  try {
    const data = await api('/notifications/campaign-preferences');
    if (e === epoch && viewSeq === engageSeq && request === preferenceRequest) renderCampaignPreferences(data);
  } catch (error) {
    if (e === epoch && viewSeq === engageSeq && request === preferenceRequest) {
      $('campaign-channels').replaceChildren();
      msg('campaign-preference-feedback', 'Не удалось загрузить настройки рассылок. Обновите уведомления.', true);
    }
  }
}
function renderCampaignPreferences(data) {
  const box = $('campaign-channels');
  const controls = [], fragment = document.createDocumentFragment();
  for (const c of data.channels || []) {
    const label = c.channel === 'email' ? 'Email' : 'Telegram';
    const value = c.enabled ? 'Включено' : c.available ? 'Выключено' : (c.channel === 'email' ? 'Подтвердите почту в профиле' : 'Привяжите Telegram в профиле');
    const line = element('div', undefined, 'vm-inbox-tools');
    const info = element('p');
    info.append(element('strong',label), document.createTextNode(' · ' + value));
    line.append(info);
    if (c.available) {
      const button = action(c.enabled ? 'Отключить' : 'Включить', async () => {
        const e = epoch, viewSeq = engageSeq, request = ++preferenceRequest;
        controls.forEach(b => b.disabled = true);
        try {
          const saved = await api('/notifications/campaign-preferences', 'POST', {channel:c.channel, enabled:!c.enabled, version:c.version});
          if (e !== epoch || viewSeq !== engageSeq || request !== preferenceRequest) return;
          renderCampaignPreferences(saved);
          const channelLabel = c.channel === 'email' ? 'Рассылка по email' : 'Рассылка в Telegram';
          msg('campaign-preference-feedback', channelLabel + (c.enabled ? ' отключена.' : ' включена.'));
        } catch (error) {
          if (e !== epoch || viewSeq !== engageSeq || request !== preferenceRequest) return;
          msg('campaign-preference-feedback', 'Не удалось изменить подписку. Проверяем актуальные настройки.', true);
          await loadCampaignPreferences(e,viewSeq);
        }
      });
      button.className = 'text-btn';
      button.setAttribute('aria-label',(c.enabled?'Отключить':'Включить')+' рассылку: '+label);
      controls.push(button);
      line.append(button);
    }
    fragment.append(line);
  }
  box.replaceChildren(fragment);
}
