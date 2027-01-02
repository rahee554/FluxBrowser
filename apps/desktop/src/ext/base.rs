//! What an MV3 extension needs of the browser around it and WebView2 leaves out: its side panel (OD-038) and tab groups.
//! Runs first in the wrapped worker and in every page of an extension outside the tabs, with the extension's own rights.
//!
//! WebView2 keeps the options of a side panel, but never opens one. `sidePanel.open` therefore asks Flux, at the end of an
//! address like a window does (`worker::ASK`): 3 = beside the tab in front, 4 = beside all tabs of the account, 5 = close
//! the one of that tab, 6 = close whichever is there.
//! The page in the panel holds a lock with the id of its view, so that the others can tell it from a tab. Messages need the
//! answer at once: before its first one, the page opens a port `flux-panel`, and whoever hears from that view afterwards gets
//! a sender without a tab, as from a panel in Chrome (Claude refuses its own panel otherwise). Only a page of the extension
//! itself can say so of its view, not a content script.
//!
//! Tab groups exist only for the extension that makes them, in its session storage; the tab strip does not show them.

/// Wherever an extension runs, tabs included. For the engine the page is the window: `windows.update` with a size or a place
/// moves the page inside the window or tab that shows it, out of sight, also when nothing changes (Bitwarden sets the width
/// it already has). So these never reach the engine; what moves is our own window (`worker::ASK`).
pub const FRAME_JS: &str = r#"(()=>{const c=self.chrome,W=c&&c.windows;if(!W||!W.update||self.location.protocol!=='chrome-extension:')return;
const up=W.update.bind(W),get=W.get.bind(W);try{Object.defineProperty(W,'update',{value:(i,o,f)=>{const{left,top,width,height,state,...r}=o||{},p=Object.keys(r).length?up(i,r):get(i);
if(typeof f==='function'){p.then(f,()=>f());return}return p},configurable:true,writable:true})}catch{}})();
"#;

/// The start page of Flux is `about:blank` for the engine, like the empty views Flux keeps ready; its title tells them apart.
/// Extensions get the address it has in Chrome.
pub const START_JS: &str = r#"(()=>{const c=self.chrome,T=c&&c.tabs,W=c&&c.windows;if(!T||self.location.protocol!=='chrome-extension:')return;
const N='chrome://newtab/',tab=t=>t&&t.url==='about:blank'&&t.title==='@START@'?{...t,url:N}:t;
const any=r=>Array.isArray(r)?r.map(any):r&&r.tabs?{...r,tabs:r.tabs.map(tab)}:tab(r);
for(const[o,ks]of[[T,['query','get','getCurrent','update']],[W,['get','getAll','getCurrent','getLastFocused']]])for(const k of ks){const g=o&&o[k]&&o[k].bind(o);if(!g)continue;
try{Object.defineProperty(o,k,{value:(...a)=>{const f=typeof a[a.length-1]==='function'?a.pop():0,p=g(...a).then(any);if(f){p.then(f,()=>f());return}return p},configurable:true,writable:true})}catch{}}})();
"#;

/// The engine knows of no keys for shortcuts; Flux keeps them (`keys::tell`).
pub const KEYS_JS: &str = r#"(()=>{const c=self.chrome,C=c&&c.commands;if(!C||!C.getAll||self.location.protocol!=='chrome-extension:')return;const all=C.getAll.bind(C);
const say=async()=>{const r=await all();try{const k=await(await fetch(c.runtime.getURL('flux-keys.json'),{cache:'no-store'})).json();for(const x of r)if(typeof k[x.name]==='string')x.shortcut=k[x.name]}catch{}return r};
try{Object.defineProperty(C,'getAll',{value:f=>{const p=say();if(typeof f==='function'){p.then(f);return}return p},configurable:true,writable:true})}catch{}})();
"#;

/// Flux opens the tab or window that a page of an extension asks for, so the engine answers with none: this finds it, as
/// `worker.rs` does for the worker. Not for a window of its own pages, whose size the engine hands on.
const OPEN_JS: &str = r#"(()=>{const c=self.chrome,T=c&&c.tabs,W=c&&c.windows;if(!T||self.location.protocol!=='chrome-extension:'||window!==top)return;
const set=(o,k,f)=>{try{Object.defineProperty(o,k,{value:f,configurable:true,writable:true})}catch{}},cb=(p,f)=>{if(typeof f==='function'){p.then(f,()=>f());return}return p};
const raw=T.create.bind(T),mw=W&&W.create&&W.create.bind(W),fresh=/^(chrome|edge):\/\/(newtab|new-tab-page)\/?$/;
const mk=async(o,go)=>{const had=new Set((await T.query({})).map(t=>t.id)),r=await go(o);if(r)return r.tabs?r.tabs[0]:r;
const there=t=>{const u=t.url||t.pendingUrl;return t.url===undefined||!!u&&u!=='about:blank'};
for(let i=0;i<100;i++){const t=(await T.query({})).find(t=>!had.has(t.id)&&there(t));if(t)return t;await new Promise(k=>setTimeout(k,75))}};
const open=o=>{o={...o};if(!o.url||fresh.test(o.url))o.url='about:blank';if(o.active===false&&/^(https?:|about:blank$)/.test(o.url))o.url+='@BEHIND@';return mk(o,raw)};
set(T,'create',(o,f)=>cb(open(o||{}),f));
if(mw)set(W,'create',(o,f)=>cb((async()=>{o=o||{};const u=[].concat(o.url||[]),pop=o.type==='popup'||o.type==='panel';if(o.incognito)return mw(o);let one;
if(pop)one=await mk(o,mw);else if(!u.length&&o.tabId!=null)one=await T.get(o.tabId);else for(const x of u.length?u:['about:blank']){const t=await open({url:x,active:!one&&o.focused!==false});one=one||t}
if(!one)throw Error('Could not open the window.');const w=await W.get(one.windowId,{populate:true});return{...w,type:pop?'popup':'normal'}})(),f))})();
"#;

pub const BASE_JS: &str = r#"(()=>{const g=self,c=g.chrome,T=c&&c.tabs,R=c&&c.runtime;if(!T||!R||!R.getManifest||g.location.protocol!=='chrome-extension:'||(g.window&&g!==g.top))return;
const perm=R.getManifest().permissions||[],gr=perm.includes('tabGroups'),SP=perm.includes('sidePanel')&&c.sidePanel,L=g.navigator.locks;if((!gr&&!SP)||!L)return;
const set=(o,k,f)=>{try{Object.defineProperty(o,k,{value:f,configurable:true,writable:true})}catch{}};
const cb=(p,f)=>{if(typeof f==='function'){p.then(f,()=>f());return}return p};
const q=T.query.bind(T),raw=T.create.bind(T),K='flux-groups',st=c.storage&&c.storage.session;
const panels=async()=>new Set(SP?(await L.query()).held.filter(l=>l.name.startsWith('flux-panel ')).map(l=>+l.name.slice(11)):[]);
let mem={n:Date.now()%1e9,g:{},t:{}};
const rd=async()=>{if(st)try{return(await st.get(K))[K]||mem}catch{}return mem},wr=async s=>{mem=s;if(st)try{await st.set({[K]:s})}catch{}};
const dec=(s,t)=>t&&{...t,groupId:s.g[s.t[t.id]]?s.t[t.id]:-1};
set(T,'query',(o,f)=>cb((async()=>{o={...o};const want=o.groupId;if(gr)delete o.groupId;let r=await q(o);
if(SP){const P=await panels();if(P.size)r=r.filter(t=>!P.has(t.id))}
if(gr){const s=await rd();r=r.map(t=>dec(s,t));if(want!=null)r=r.filter(t=>t.groupId===want)}return r})(),f));
if(gr&&c.tabGroups){const G=c.tabGroups;
for(const k of['get','update']){const h=T[k]&&T[k].bind(T);if(h)set(T,k,(...a)=>{const f=typeof a[a.length-1]==='function'?a.pop():0;return cb(h(...a).then(async t=>dec(await rd(),t)),f)})}
const tidy=(s,all)=>{for(const i in s.t)if(!all.has(+i)||!s.g[s.t[i]])delete s.t[i];const used=new Set(Object.values(s.t));for(const i in s.g)if(!used.has(+i))delete s.g[i]};
const now=async f=>{const all=new Map((await q({})).map(t=>[t.id,t])),s=await rd();tidy(s,all);return f(s,all)};
const change=f=>L.request(K,()=>now(async(s,all)=>{const r=f(s,all);tidy(s,all);await wr(s);return r}));
const show=(s,all,i)=>{if(!s.g[i])throw Error('No group with id: '+i+'.');const m=Object.keys(s.t).find(t=>s.t[t]===+i);return{id:+i,windowId:all.get(+m)?.windowId??-1,shared:false,...s.g[i]}};
const ids=(v,all)=>[].concat(v).map(i=>{if(!all.has(i))throw Error('No tab with id: '+i+'.');return i});
set(T,'group',(o,f)=>cb(change((s,all)=>{const t=ids(o.tabIds,all);let i=o.groupId;if(i==null)s.g[i=++s.n]={title:'',color:'grey',collapsed:false};else if(!s.g[i])throw Error('No group with id: '+i+'.');for(const x of t)s.t[x]=i;return i}),f));
set(T,'ungroup',(v,f)=>cb(change((s,all)=>{for(const x of ids(v,all))delete s.t[x]}),f));
set(G,'get',(i,f)=>cb(now((s,all)=>show(s,all,i)),f));
set(G,'move',(i,o,f)=>cb(now((s,all)=>show(s,all,i)),f));
set(G,'query',(o,f)=>cb(now((s,all)=>Object.keys(s.g).map(i=>show(s,all,i)).filter(x=>Object.keys(o||{}).every(k=>o[k]==null||(k==='windowId'&&o[k]===-2)||o[k]===x[k]))),f));
set(G,'update',(i,o,f)=>cb(change((s,all)=>{show(s,all,i);for(const k of['title','color','collapsed'])if(o[k]!=null)s.g[i][k]=o[k];return show(s,all,i)}),f))}
if(!SP)return;
const gc=R.getContexts&&R.getContexts.bind(R),home=R.getURL('');
const ctx=async o=>{o={...o};const w=o.contextTypes;delete o.contextTypes;const P=await panels(),r=(await gc(o)).map(x=>P.has(x.tabId)?{...x,contextType:'SIDE_PANEL',tabId:-1}:x);return w?r.filter(x=>w.includes(x.contextType)):r};
if(gc)set(R,'getContexts',(o,f)=>cb(ctx(o),f));
const PT=new Set,hi=p=>{const s=p.sender;return p.name==='flux-panel'&&!!s&&s.id===R.id&&!!s.tab&&!s.frameId&&(s.url||'').startsWith(home)};
const bare=s=>{if(!s||!s.tab||!PT.has(s.tab.id))return s;const{tab,frameId,...r}=s;return r};
R.onConnect.addListener(p=>{if(hi(p))PT.add(p.sender.tab.id)});
for(const k of['onMessage','onMessageExternal','onConnect','onConnectExternal']){const E=R[k];if(!E)continue;const W=new Map,add=E.addListener.bind(E),del=E.removeListener.bind(E);
set(E,'addListener',f=>{if(W.has(f))return;const w=k.startsWith('onC')?p=>{if(hi(p))return;const s=bare(p.sender);if(s!==p.sender)set(p,'sender',s);return f(p)}:(m,s,r)=>f(m,bare(s),r);W.set(f,w);add(w)});
set(E,'removeListener',f=>{const w=W.get(f);if(w){W.delete(f);del(w)}});set(E,'hasListener',f=>W.has(f))}
const front=async()=>(await T.query({active:true,lastFocusedWindow:true}))[0],ask=(u,n)=>raw({url:u+'@KEY@@ASK@,,,,'+n}).catch(()=>{});
set(SP,'open',(o,f)=>cb((async()=>{const id=o&&o.tabId,at=await front(),on=id==null?(o&&o.windowId===-1?null:at&&at.id):id,p=await SP.getOptions(on==null?{}:{tabId:on});
if(!p.path||p.enabled===false)throw Error('No active side panel'+(id==null?'.':' for tabId: '+id));
if(id!=null&&at&&at.id!==id)return;
const url=new URL(p.path,home).href;if(!url.startsWith(home))throw Error('Invalid side panel path.');
await ask(url,p.tabId==null?4:3);
for(let i=0;gc&&i<40;i++){if((await ctx({contextTypes:['SIDE_PANEL']})).some(x=>x.documentUrl===url))return;await new Promise(k=>setTimeout(k,75))}})(),f));
const close=async(id,n)=>{if((await panels()).size&&(id==null||((await front())||{}).id===id))await ask(home+'manifest.json',n)};
set(SP,'close',(o,f)=>cb(close(o&&o.tabId,6),f));
const opts=SP.setOptions.bind(SP);set(SP,'setOptions',(o,f)=>cb(opts(o).then(()=>o&&o.enabled===false?close(o.tabId,o.tabId==null?6:5):undefined),f))})();
"#;

/// Only in the page of a side panel, before anything replaces `getCurrent`: its lock, and the port that goes before its
/// messages. A new one after 20 seconds: a worker sleeps after 30 and forgets, and another page can keep the old port open.
pub const PANEL_JS: &str = r#"(()=>{const c=window.chrome,T=c&&c.tabs;if(!T||location.protocol!=='chrome-extension:'||window!==top)return;
const R=c.runtime,cn=R.connect.bind(R),sm=R.sendMessage.bind(R);let p,at=0;const hi=()=>{if(p&&Date.now()-at<2e4)return;const old=p;at=Date.now();try{const x=p=cn({name:'flux-panel'});x.onDisconnect.addListener(()=>{void R.lastError;if(p===x)p=0})}catch{p=0}if(old)old.disconnect()};
const set=(k,v)=>Object.defineProperty(R,k,{value:v,configurable:true,writable:true});set('connect',(...a)=>{hi();return cn(...a)});set('sendMessage',(...a)=>{hi();return sm(...a)});hi();
T.getCurrent().then(t=>t&&navigator.locks.request('flux-panel '+t.id,()=>new Promise(()=>{})))})()"#;

/// `BASE_JS` for a page: what opens in its name is known by the page itself and needs no key.
pub fn page_js() -> String {
    format!("{FRAME_JS}{START_JS}{KEYS_JS}{BASE_JS}{OPEN_JS}")
        .replace("@KEY@", "")
        .replace("@BEHIND@", super::worker::BEHIND)
        .replace("@START@", crate::newtab::TITLE)
        .replace("@ASK@", super::worker::ASK)
}
