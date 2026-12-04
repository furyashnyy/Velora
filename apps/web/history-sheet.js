'use strict';

window.VeloraHistorySheet = {
  create(dialog, {canDismiss=()=>true,onClose=()=>{},onToggle=()=>{},restoreFocus=()=>null} = {}) {
    const marker = 'veloraHistorySheet';
    const id = dialog.id;
    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    let trigger=null,active=false,closing=0,url='',origin=null,ignorePop=false,requestedClose=null;
    const isCurrent = () => history.state?.[marker] === id;
    const addMarker = () => {
      try { if (!isCurrent()) history.pushState({...history.state,[marker]:id},'',location.href); } catch {}
    };
    const removeMarker = () => {
      if (!isCurrent()) return;
      try {
        const state = {...history.state}; delete state[marker];
        history.replaceState(state,'',location.href);
      } catch {}
    };
    function open(source = document.activeElement) {
      if (closing || requestedClose) return false;
      if (active && !dialog.open) cleanup();
      if (active) return true;
      trigger = source;
      active = true;
      url = location.href;
      dialog.classList.add('velora-history-sheet');
      if (!dialog.open) dialog.showModal();
      else dialog.querySelector('[data-sheet-close]')?.focus({preventScroll:true});
      dialog.scrollTop = 0;
      addMarker();
      onToggle(true);
      return true;
    }
    function finish() {
      clearTimeout(closing); closing=0;
      dialog.removeAttribute('data-sheet-closing');
      if (dialog.open) dialog.close();
    }
    function close({skipHistory=false,immediate=false,force=false} = {}) {
      if (!active) return;
      if (closing) { if(immediate)finish(); return; }
      if (!skipHistory && isCurrent()) {
        if(requestedClose)return;
        try { requestedClose={immediate,force};history.back();return; }
        catch { requestedClose=null;removeMarker(); }
      }
      if (skipHistory) { requestedClose=null;removeMarker(); }
      if (immediate || reduced.matches) { finish(); return; }
      dialog.setAttribute('data-sheet-closing','true');
      closing=setTimeout(finish,230);
    }
    dialog.addEventListener('cancel',e=>{
      if(!active)return;
      e.preventDefault();
      if(canDismiss())close();
    });
    function backdrop(e) {
      if(e.target!==dialog)return false;
      const r=dialog.getBoundingClientRect();
      return e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom;
    }
    dialog.addEventListener('pointerdown',e=>{origin=active&&backdrop(e)?e.pointerId:null;});
    dialog.addEventListener('pointerup',e=>{
      if(active&&origin===e.pointerId&&backdrop(e)&&canDismiss())close();
      origin=null;
    });
    window.addEventListener('popstate',e=>{
      if(ignorePop&&location.href===url){ignorePop=false;e.stopImmediatePropagation();return;}
      ignorePop=false;
      if(!active&&!closing){
        if(e.state?.[marker]===id){removeMarker();e.stopImmediatePropagation();}
        return;
      }
      if(location.href!==url){close({skipHistory:true,immediate:true});return;}
      e.stopImmediatePropagation();
      const request=requestedClose;requestedClose=null;
      if(!request?.force&&!canDismiss()){addMarker();return;}
      close({skipHistory:true,immediate:request?.immediate});
    },true);
    function cleanup(){
      if(dialog.open||!active)return;
      clearTimeout(closing);closing=0;active=false;requestedClose=null;
      dialog.removeAttribute('data-sheet-closing');
      dialog.classList.remove('velora-history-sheet');
      if(isCurrent()){
        // Direct application closes (e.g. confirmed seller action) still
        // remove their history entry without reloading the underlying view.
        try { ignorePop=true;history.back(); } catch { ignorePop=false;removeMarker(); }
      }
      const target=trigger?.isConnected&&!trigger.closest('[hidden]')?trigger:restoreFocus();
      onClose();
      target?.focus({preventScroll:true});
      trigger=null;
      onToggle(false);
    }
    dialog.addEventListener('close',cleanup);
    return {open,close,isOpen:()=>active};
  }
};
