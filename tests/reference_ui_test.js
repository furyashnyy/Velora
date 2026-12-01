
function runReferenceTests(bank,products){
 const passed=[];
 const check=(v,m)=>{if(!v)throw Error(m);};
 const test=(label,fn)=>{fn();passed.push(label);};
 class N{
  constructor(tag='div',cls=''){this.tagName=tag.toUpperCase();this.className=cls;this.dataset={};this.attrs={};this.children=[];this.handlers={};this._text='';this.value='';this.hidden=false;this.disabled=false;this.scrollLeft=0;this.clientWidth=320;this.classList={toggle(){},add(){},remove(){}}}
  set textContent(v){this._text=String(v);this.children=[];}
  get textContent(){return this._text+this.children.map(n=>n.textContent).join('');}
  append(...a){for(const x of a){x.parentNode=this;this.children.push(x)}}
  replaceChildren(...a){this.children=[];this._text='';this.append(...a)}
  remove(){if(this.parentNode)this.parentNode.children=this.parentNode.children.filter(x=>x!==this)}
  get firstElementChild(){return this.children[0]}
  get offsetLeft(){return this.parentNode?this.parentNode.children.indexOf(this)*this.parentNode.clientWidth:0}
  setAttribute(k,v){this.attrs[k]=String(v)}
  getAttribute(k){return this.attrs[k]}
  addEventListener(k,v){this.handlers[k]=v}
  click(){if(!this.disabled)this.onclick?.()}
  scrollTo({left}){this.scrollLeft=left}
  querySelector(q){let [first,rest]=q.split(/ (.+)/);const match=(n,sel)=>sel.startsWith('.')?n.className.split(' ').includes(sel.slice(1)):n.tagName===sel.toUpperCase();const find=(p,sel)=>{for(const n of p.children){if(match(n,sel))return n;const a=find(n,sel);if(a)return a}return null};const hit=find(this,first);return rest&&hit?find(hit,rest):hit;}
 }
 const nodes=new Map();
 const $=id=>{if(!nodes.has(id))nodes.set(id,new N());return nodes.get(id)};
 const create=(tag,cls)=>new N(tag,cls);
 const track=$('currency-track'),slide=create('div','currency-slide'),amount=create('div','vx-amount');
 slide.dataset.currency='';amount.append(nodes.set('balance',create('span','')).get('balance'),nodes.set('balance-currency',create('i','')).get('balance-currency'));
 slide.append(create('p','vx-eyebrow'),amount,nodes.set('reserved-balance',create('p','vx-reserved')).get('reserved-balance'));track.append(slide);
 const designTrack=$('card-design-track');const choices=[];
 for(const d of ['lilac','midnight','azure']){const el=create('div','card-design-slide'),b=create('button','');el.dataset.design=d;b.dataset.designChoice=d;designTrack.append(el);choices.push(b)}
 const screen=create('div','rev-screen is-active'),primary=create('button','rev-pill light');screen.querySelector=q=>q==='button.rev-pill.light'?primary:null;$('auth').querySelector=q=>q==='.rev-screen.is-active'?screen:null;
 const doc={createElement:create,querySelectorAll:s=>s==='[data-design-choice]'?choices:[],documentElement:{},body:{},addEventListener(){}};
 const money=v=>{const n=BigInt(v),a=n<0n?-n:n;return(n<0n?'-':'')+String(a/100n)+'.'+String(a%100n).padStart(2,'0')};
 const balanceTweens=new Map(),animateBalance=(n,a,b)=>{n.textContent=money(b)};
 const win={addEventListener(){}},raf=f=>{f();return 1},media=()=>({matches:true});
 const source=bank.slice(bank.indexOf('let currencyState='),bank.indexOf('function uuid(){'));
 check(source.startsWith('let currencyState='),'currency source missing');
 const c=new Function('$','document','window','money','balanceTweens','animateBalance','matchMedia','requestAnimationFrame','cancelAnimationFrame','navigator',source+'\nreturn {groupCurrencyBalances,renderCurrencyBalances,clearCurrencyBalances,goCurrency,activeCurrencyIndex,get state(){return currencyState}}')($,doc,win,money,balanceTweens,animateBalance,media,raf,()=>{}, {clipboard:{writeText:async()=>{}}});
 const account=(id,c,b,res='0',fx='0',bank='velora')=>({id,currency:'SIM:'+c,balance_minor:b,reserved_minor:res,fx_reserved_minor:fx,bank});
 const a=[account('A','VLR','100001','100','4'),account('B','VLR','99999','10','6','orion'),account('C','NVA','90071992547409931234'),account('D','ELN','0')];
 test('Exact BigInt grouped balances; same currency only',()=>{const x=c.groupCurrencyBalances(a);check(x.length===3&&x[0].code==='SIM:VLR'&&x[0].balance===200000n,'VLR aggregation');check(x[0].reserved===120n,'reserved');check(x.find(g=>g.label==='NVA').balance===90071992547409931234n,'large amount');check(x.find(g=>g.label==='ELN').balance===0n,'zero account');});
 test('Render real slides, dots and account details',()=>{c.renderCurrencyBalances(a);check(track.children.length===3&&$('currency-dots').children.length===3,'slide count');check($('balance').textContent==='2000.00'&&$('balance-currency').textContent==='VLR','VLR display');check($('reserved-balance').textContent==='В резерве 1.20 VLR','reserve display');check($('currency-account-list').children.length===3,'details groups');check($('currency-account-list').textContent.includes('B'),'account B missing');});
 test('Dots, arrows and keyboard select corresponding currency',()=>{$('currency-dots').children[2].click();check(c.state.selected==='SIM:NVA'&&track.scrollLeft===640,'dot');$('currency-prev').click();check(c.state.selected==='SIM:ELN'&&track.scrollLeft===320,'prev');track.handlers.keydown({key:'Home',preventDefault(){}});check(c.state.selected==='SIM:VLR','home key');$('currency-next').click();check(c.state.selected==='SIM:ELN','next');});
 test('Touch scroll updates dots and selection',()=>{track.scrollLeft=640;track.handlers.scroll();check(c.state.selected==='SIM:NVA'&&$('currency-dots').children[2].getAttribute('aria-pressed')==='true','scroll state')});
 test('Refresh preserves selected currency and does not jump during drag',()=>{track.scrollLeft=565;c.renderCurrencyBalances(a.map(x=>({...x})));check(c.state.selected==='SIM:NVA'&&track.scrollLeft===565,'refresh jump')});
 test('Removing selected currency falls back safely',()=>{c.renderCurrencyBalances(a.filter(x=>x.currency!=='SIM:NVA'));check(c.state.selected==='SIM:VLR'&&track.children.length===2&&track.scrollLeft===0,'fallback')});
 test('One currency hides fake indicators; no accounts removes all balances',()=>{c.renderCurrencyBalances([a[2]]);check(track.children.length===1&&$('currency-next').hidden&&$('currency-dots').hidden,'one');check($('balance-currency').textContent==='NVA','only NVA');c.renderCurrencyBalances([]);check($('balance').textContent==='—'&&$('balance-currency').textContent===''&&$('currency-status').textContent===''&&track.children.length===1,'empty');});
 test('Logout clears currency values and selected page',()=>{c.renderCurrencyBalances(a);c.goCurrency(2);c.clearCurrencyBalances();check(!c.state.groups.length&&track.scrollLeft===0&&$('currency-account-list').children.length===0&&$('reserved-balance').hidden,'logout')});
 let view='';
 const card=products.slice(products.indexOf("let selectedCardDesign="),products.indexOf("if($('card-new-cancel'))"));
 const d=new Function('$','document','window','matchMedia','requestAnimationFrame','cancelAnimationFrame','loadCards','show',card+'\nreturn {setCardDesign,get current(){return selectedCardDesign}}')($,doc,win,media,raf,()=>{},()=>{},v=>view=v);
 test('Gold is default and selecting another design updates hero and dots',()=>{check(d.current==='lilac','default');choices[1].click();check(d.current==='midnight'&&$('cards-hero').dataset.design==='midnight'&&choices[1].getAttribute('aria-pressed')==='true','selection')});
 test('Card swipe, keyboard and CTA select actual issue-form design',()=>{designTrack.scrollLeft=640;designTrack.handlers.scroll();check(d.current==='azure','swipe');$('card-new-open').click();check($('card-design').value==='azure'&&view==='card-new','CTA');designTrack.handlers.keydown({key:'Home',preventDefault(){}});check(d.current==='lilac','keyboard')});
 const auth=bank.slice(bank.indexOf("let authScreen="),bank.indexOf("const MINI_BANK="));
 const authTest=new Function('$','document','window','localStorage','msg','setInterval',auth+'\nreturn {set(s){authScreen=s;updateAuthControls()},busy:authBusy,update: updateAuthControls,clear:clearAuthSecrets,setOtp(p,t){registerPassword=p;verifyResendAt=t},get password(){return registerPassword}}')($,doc,win,{getItem(){return 'ru'}},()=>{},()=>{});
 test('Email fields require valid address; Continue tracks actual input',()=>{authTest.set('register');check(primary.disabled,'empty');$('email').value='not-an-email';authTest.update();check(primary.disabled,'invalid');$('email').value='demo@example.test';authTest.update();check(!primary.disabled,'valid');authTest.busy(true);check(primary.disabled,'busy');authTest.busy(false);check(!primary.disabled,'restored')});
 test('OTP sanitization and validation including paste',()=>{authTest.set('verify');check(primary.disabled,'empty');$('email-code').value='a12-3456Z7';$('auth-form').handlers.input({target:Object.assign($('email-code'),{id:'email-code'})});check($('email-code').value==='123456'&&!primary.disabled,'OTP sanitize');});
 test('Resend cooldown and ephemeral registration password',()=>{authTest.setOtp('fixture-only',Date.now()+60000);authTest.update();check($('verify-resend').disabled,'cooldown');authTest.setOtp('fixture-only',0);authTest.update();check(!$('verify-resend').disabled,'resend');authTest.clear();authTest.update();check(authTest.password===''&&$('verify-resend').disabled&&$('email-code').value==='','secret cleared')});
 test('Password and reset validation preserve existing authentication modes',()=>{authTest.set('register-password');$('password').value='short';authTest.update();check(primary.disabled,'short');$('password').value='fixture-pass-12';authTest.update();check(!primary.disabled,'long');authTest.set('reset');$('reset-password').value='fixture-pass-12';$('reset-code').value='123456';authTest.update();check(!primary.disabled,'reset');authTest.set('mfa');$('login-mfa').value='a'.repeat(32);authTest.update();check(!primary.disabled,'recovery code')});
 return passed;
}

if(typeof module!=='undefined'&&require.main===module){const fs=require('node:fs'),path=require('node:path'),root=path.join(__dirname,'..','apps','web');const tests=runReferenceTests(fs.readFileSync(path.join(root,'bank.js'),'utf8'),fs.readFileSync(path.join(root,'products.js'),'utf8'));for(const name of tests)console.log('PASS: '+name);console.log(tests.length+' reference UI logic tests passed');}
