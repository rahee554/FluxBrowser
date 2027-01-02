//! Compatibility wrapper around the background worker of an installed (never an unpacked) MV3 extension.
//! WebView2 reports every view as a tab in its own `popup` window, and has no toolbar button to click; the
//! wrapper makes `tabs`/`windows` queries answer the way a one-window browser would and delivers our toolbar
//! click to `action.onClicked`. It runs with the extension's own rights only and has no channel to Rust.
//!
//! An empty page is the view that Flux keeps ready for the next popup, never a tab.
//!
//! Flux opens the tab that `tabs.create` asks for, so WebView2 answers with no tab: the wrapper finds it.
//!
//! Opening its own pages (welcome, setup): WebView2 names the *website* in front as the opener of a tab that a
//! worker asked for, so Rust cannot tell the two apart. The wrapper therefore adds a random key, made at install
//! and known only to this extension's files, to the address; Rust opens an extension page only with that key.

use serde_json::Value;
use std::path::Path;

const ENTRY: &str = "flux-worker.js";
const SHIM: &str = "flux-compat.js";
/// Page of the extension (always present) that `POPUP_JS` turns into a toolbar click.
pub const CLICK_PAGE: &str = "manifest.json";

const JS: &str = r#"(()=>{const c=self.chrome,T=c&&c.tabs,R=c&&c.runtime;if(!T||!R)return;
const set=(o,k,f)=>{try{Object.defineProperty(o,k,{value:f,configurable:true,writable:true})}catch{}};
const cb=(p,f)=>{if(typeof f==='function'){p.then(f,()=>f());return}return p};
const man=R.getManifest(),A=c.action,home=R.getURL(''),own=[home+'manifest.json'];
if(man.action&&man.action.default_popup)own.push(R.getURL(man.action.default_popup).split('#')[0]);
const page=t=>t.url!=='about:blank'&&!own.includes((t.url||t.pendingUrl||'').split('#')[0]);
const q=T.query.bind(T);
const find=async o=>{o={...o};if(o.windowType==='normal')delete o.windowType;if(o.windowId===-2){delete o.windowId;o.lastFocusedWindow=true}
if(!o.active||o.windowType||o.windowId!=null)return(await q(o)).filter(page);
delete o.currentWindow;delete o.lastFocusedWindow;
const r=(await q({...o,lastFocusedWindow:true})).filter(page);if(r.length)return r.slice(0,1);
return(await q(o)).filter(page).sort((a,b)=>(b.lastAccessed||0)-(a.lastAccessed||0)).slice(0,1)};
set(T,'query',(o,f)=>cb(find(o||{}),f));
const raw=T.create.bind(T),mk=async(o,go=raw,is=page)=>{const had=new Set((await q({})).map(t=>t.id)),r=await go(o);if(r)return r;
const there=t=>{const u=t.url||t.pendingUrl;return t.url===undefined||!!u&&u!=='about:blank'};
for(let i=0;i<100;i++){const t=(await q({})).find(t=>!had.has(t.id)&&is(t)&&there(t));if(t)return t;await new Promise(k=>setTimeout(k,75))}};
const fresh=/^(chrome|edge):\/\/(newtab|new-tab-page)\/?$/,asks=(o,u)=>(o.active===false?u+'@BEHIND@':u)+'@KEY@@WEB@';
const open=(o,go)=>{let to;o={...o};try{const u=new URL(o.url||'about:blank',home).href;to=u.split('#')[0];if(u.startsWith(home))o.url=u+'@KEY@';else if(/^https?:/.test(u))o.url=asks(o,u);else if(u==='about:blank'||fresh.test(u))o.url=asks(o,'about:blank')}catch{}return mk(o,go,go&&(t=>(t.pendingUrl||t.url||'').split('#')[0]===to))};
set(T,'create',(o,f)=>cb(open(o||{}),f));
set(T,'duplicate',(id,f)=>cb(T.get(id).then(t=>t.url?open({url:t.url}):undefined),f));
const opt=(man.options_ui&&man.options_ui.page)||man.options_page;
if(opt)set(R,'openOptionsPage',f=>cb(open({url:opt}).then(()=>{}),f));
const W=c.windows,plain=w=>w&&w.type==='popup'?{...w,type:'normal'}:w;
if(W)for(const k of['get','getAll','getCurrent','getLastFocused']){const g=W[k]&&W[k].bind(W);if(g)set(W,k,(...a)=>{
const f=typeof a[a.length-1]==='function'?a.pop():0;
a=a.map(x=>{if(x&&x.windowTypes&&x.windowTypes.includes('normal')){x={...x};delete x.windowTypes}return x});
return cb(g(...a).then(r=>Array.isArray(r)?r.map(plain):plain(r)),f)})}
if(W&&W.create){const n=v=>typeof v==='number'?Math.round(v):'',ask=o=>'@ASK@'+[n(o.width),n(o.height),n(o.left),n(o.top)],
of=i=>W.get(i,{populate:true}).then(w=>w.tabs||[]),up=W.update.bind(W);
set(W,'remove',(i,f)=>cb(of(i).then(t=>T.remove(t.map(t=>t.id))),f));
set(W,'update',(i,o,f)=>cb(of(i).then(([t])=>{if(t&&(t.url||'').startsWith(home))raw({url:t.url+'@KEY@'+ask(o)+','+(o.focused?1:0)}).catch(()=>{});return up(i,o)}),f));
const mw=W.create.bind(W),mine=u=>{try{return new URL(u,home).href.startsWith(home)}catch{return false}};
const shown=async(t,pop)=>{if(!t)throw Error('Could not open the window.');const w=await W.get(t.windowId,{populate:true});return pop?{...w,type:'popup'}:w};
const theirs=async(o,u,pop)=>{if(pop)return shown(await mk(u.length===1&&/^https?:/.test(u[0])?{...o,url:u[0]+'@WEB@'}:o,mw),pop);
if(!u.length&&o.tabId!=null)return shown(await T.get(o.tabId));
let one;for(const x of u.length?u:['about:blank']){const t=await open({url:x,active:!one&&o.focused!==false});one=one||t}return shown(one)};
set(W,'create',(o,f)=>{o=o||{};const u=[].concat(o.url||[]),pop=o.type==='popup'||o.type==='panel';if(o.incognito)return cb(mw(o),f);if(!u.length||!u.every(mine))return cb(theirs(o,u,pop),f);
const go=pop?x=>raw({url:x.url+ask(o)+(o.focused===false?',2':'')}):undefined;
return cb(Promise.all(u.map(x=>open({url:x},go))).then(t=>shown(t[0],pop)),f)})}
const none={id:-1,index:0,windowId:-1,active:true,highlighted:true,pinned:false,incognito:false,url:'chrome://newtab/',title:''};
const run=(L,...a)=>{for(const f of L)try{f(...a)}catch(x){console.error(x)}};
const told=(what,f)=>self.addEventListener('message',e=>{const[k,n,bare]=Array.isArray(e.data)?e.data:[];if(k!==what||!e.source||e.source.url.split('#')[0]!==home+'manifest.json')return;
e.stopImmediatePropagation();e.waitUntil((bare?Promise.resolve([]):find({active:true})).then(([t=none])=>f(t,n)).catch(x=>console.error(x)))});
const E=A&&A.onClicked;if(E&&man.action&&!man.action.default_popup){const L=new Set,add=E.addListener.bind(E),del=E.removeListener.bind(E);
set(E,'addListener',f=>{L.add(f);add(f)});set(E,'removeListener',f=>{L.delete(f);del(f)});
told('flux-click',async t=>{const P=c.sidePanel;if(P&&(await P.getPanelBehavior().catch(()=>({}))).openPanelOnActionClick)return P.open(t.id<0?{windowId:-1}:{tabId:t.id});run(L,t)})}
const C=c.commands&&c.commands.onCommand;if(C){const L=new Set,add=C.addListener.bind(C),del=C.removeListener.bind(C);
set(C,'addListener',f=>{L.add(f);add(f)});set(C,'removeListener',f=>{L.delete(f);del(f)});told('flux-command',(t,n)=>run(L,n,t))}
})();
"#;

/// Ends the address of a website that a worker opens, so that a welcome page can be told from a click on a site. No
/// secret: a site that writes it into its own links gains nothing.
const WEB: &str = "#flux-worker";

/// The address without that mark, and whether it had one.
pub fn from_worker(url: &str) -> (&str, bool) {
    match url.strip_suffix(WEB) {
        Some(u) => (u, true),
        None => (url, split_key(url).is_some()),
    }
}

/// Ends the address when the tab is to wait behind the one in front (`active: false`), which WebView2 does not hand on.
/// In a tab it counts only with the key that follows it: a website could write it too (`App::ext_agent`).
pub const BEHIND: &str = "#flux-behind";

/// The address without that mark, and whether it had one.
pub fn split_behind(url: &str) -> (&str, bool) {
    url.strip_suffix(BEHIND).map_or((url, false), |u| (u, true))
}

/// The address of a website or an empty tab without the key that a worker puts at its end, and that key.
pub fn split_web_key(url: &str) -> (&str, Option<&str>) {
    match split_key(url).filter(|_| !url.starts_with("chrome-extension://")) {
        Some((u, key)) => (u, Some(key)),
        None => (url, None),
    }
}

/// The new-tab page by the names an extension knows it under is our start page: an empty tab.
pub fn new_tab(url: String) -> String {
    let u = url.trim_end_matches('/');
    let known = ["chrome", "edge"].iter().any(|s| {
        u.strip_prefix(s)
            .is_some_and(|r| r == "://newtab" || r == "://new-tab-page")
    });
    if known {
        // No website can ask for it, so it is an extension.
        format!("{}{WEB}", crate::browser::BLANK)
    } else {
        url
    }
}

fn shim_js(suffix: &str) -> String {
    use super::base::{BASE_JS, FRAME_JS, KEYS_JS, START_JS};
    format!("{FRAME_JS}{START_JS}{KEYS_JS}{BASE_JS}{JS}")
        .replace("@KEY@", suffix)
        .replace("@BEHIND@", BEHIND)
        .replace("@START@", crate::newtab::TITLE)
        .replace("@WEB@", WEB)
        .replace("@ASK@", ASK)
}

/// Bring the wrapper of an extension that was installed by an older Flux up to date. Only our own file is written, known
/// by the mark or the key in it, and only where it is: its name may be another one, and has to stay for this version, because the
/// engine never starts a worker whose file has a new name in the same version. True = it changed: the engine takes it when the extension is added again.
pub fn refresh(dir: &Path, key: &str) -> bool {
    let raw = std::fs::read(dir.join("manifest.json")).unwrap_or_default();
    let raw: Value = serde_json::from_slice(&raw).unwrap_or_default();
    let worker = raw["background"]["service_worker"].as_str().unwrap_or("");
    let Some(shim) = worker
        .strip_suffix("-worker.js")
        .and_then(|name| super::manifest::safe_rel(&format!("{name}-compat.js")))
    else {
        return false;
    };
    let at = dir.join(shim);
    let now = std::fs::read_to_string(&at).unwrap_or_default();
    // The key was made for this extension and is written nowhere else in it.
    let keyed = !key.is_empty() && now.contains(key);
    if !keyed && !now.contains(WEB) {
        return false;
    }
    let new = shim_js(&if keyed {
        format!("{MARK}{key}")
    } else {
        String::new()
    });
    if new == now {
        return false;
    }
    std::fs::write(&at, new)
        .inspect_err(|e| tracing::warn!("extension wrapper not brought up to date: {e}"))
        .is_ok()
}

/// Between the address and the key.
const MARK: &str = "#flux=";

/// Ends the address of a page that an extension wants in a window of its own: width, height, left and top follow, each
/// of them may be missing, and a fifth number when it is about the window that shows this page already. WebView2 does not hand on what `windows.create` was given. No secret, like `WEB`: it counts
/// only once the extension itself is known to ask.
pub const ASK: &str = "#flux-window=";

/// The address without that mark, and the window it asked for.
pub fn split_ask(url: &str) -> (&str, Option<crate::Ask>) {
    let mark = url
        .starts_with("chrome-extension://")
        .then(|| url.rsplit_once(ASK));
    let Some((page, ask)) = mark.flatten() else {
        return (url, None);
    };
    let mut n = ask.split(',').map(|v| v.parse::<i32>().ok().map(f64::from));
    let mut next = || n.next().flatten();
    let (width, height, at, last) = (next(), next(), next().zip(next()), next());
    let quiet = last == Some(2.0);
    let panel = last.and_then(|n| match n as i32 {
        3 => Some(crate::Panel::Tab),
        4 => Some(crate::Panel::All),
        5 => Some(crate::Panel::CloseTab),
        6 => Some(crate::Panel::Close),
        _ => None,
    });
    let ask = crate::Ask {
        width,
        height,
        at,
        change: last.filter(|n| *n == 0.0 || *n == 1.0).map(|n| n > 0.0),
        quiet,
        panel,
    };
    (page, Some(ask))
}

/// What `wrap` did.
#[derive(Debug, PartialEq)]
pub struct Wrapped {
    /// The toolbar button can deliver clicks to the worker.
    pub click: bool,
    /// The wrapper holds the key.
    pub keyed: bool,
}

/// Splits off the key that a worker adds to an address.
pub fn split_key(url: &str) -> Option<(&str, &str)> {
    url.rsplit_once(MARK)
}

/// Extension id and clean address, when `url` is an extension page opened with the right key.
/// `key_of` = the key made for that extension when it was installed.
pub fn own_page(url: &str, key_of: impl Fn(&str) -> Option<String>) -> Option<(String, String)> {
    let (page, key) = split_key(url)?;
    let id = page
        .strip_prefix("chrome-extension://")?
        .split('/')
        .next()?;
    let want = key_of(id).filter(|k| !k.is_empty())?;
    (want == key).then(|| (id.to_string(), page.to_string()))
}

/// Wrap the worker named in `raw` (a manifest) inside `dir`. The wrapper sits beside the original file so
/// relative imports keep working. `None` = left as it was.
pub fn wrap(dir: &Path, raw: &mut Value, key: &str) -> Result<Option<Wrapped>, String> {
    let Some(sw) = raw["background"]["service_worker"]
        .as_str()
        .and_then(super::manifest::safe_rel)
        .filter(|p| dir.join(p).is_file())
    else {
        return Ok(None);
    };
    let (folder, file) = sw.rsplit_once('/').unwrap_or(("", &sw));
    let at = dir.join(folder);
    // Never replace a file of the extension.
    if at.join(ENTRY).exists() || at.join(SHIM).exists() {
        return Ok(None);
    }
    let import = |f: &str| serde_json::to_string(&format!("./{}", encode(f))).unwrap_or_default();
    let (shim, main) = (import(SHIM), import(file));
    let entry = if raw["background"]["type"] == "module" {
        format!("import {shim};\nimport {main};\n")
    } else {
        format!("importScripts({shim}, {main});\n")
    };
    // A website that can read the wrapper would learn the key, so then there is none.
    let shim_path = format!("{folder}/{SHIM}");
    let keyed = !web_readable(raw, shim_path.trim_start_matches('/'));
    let suffix = if keyed {
        format!("{MARK}{key}")
    } else {
        String::new()
    };
    std::fs::write(at.join(SHIM), shim_js(&suffix)).map_err(|e| e.to_string())?;
    std::fs::write(at.join(ENTRY), entry).map_err(|e| e.to_string())?;
    let path = if folder.is_empty() {
        ENTRY.to_string()
    } else {
        format!("{folder}/{ENTRY}")
    };
    raw["background"]["service_worker"] = path.into();
    let click = raw["action"].is_object()
        && raw["action"]["default_popup"]
            .as_str()
            .unwrap_or("")
            .is_empty();
    Ok(Some(Wrapped { click, keyed }))
}

/// Whether `web_accessible_resources` lets any site or extension read `path` (who may is ignored).
fn web_readable(raw: &Value, path: &str) -> bool {
    let groups = raw["web_accessible_resources"].as_array();
    groups.into_iter().flatten().any(|g| {
        let globs = g["resources"].as_array();
        globs
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            // Windows file names ignore case.
            .any(|p| {
                glob(
                    p.trim_start_matches('/').to_ascii_lowercase().as_bytes(),
                    path.to_ascii_lowercase().as_bytes(),
                )
            })
    })
}

/// `*` = any run of characters, `/` included; `?` = any one.
fn glob(p: &[u8], s: &[u8]) -> bool {
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < s.len() {
        match p.get(i) {
            Some(b'*') => {
                star = Some((i, j));
                i += 1;
            }
            Some(&c) if c == b'?' || c == s[j] => {
                i += 1;
                j += 1;
            }
            _ => match star {
                Some((si, sj)) => {
                    star = Some((si, sj + 1));
                    i = si + 1;
                    j = sj + 1;
                }
                None => return false,
            },
        }
    }
    p[i..].iter().all(|c| *c == b'*')
}

/// File name as a URL path segment.
fn encode(name: &str) -> String {
    name.bytes().fold(String::new(), |mut s, b| {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                s.push(b as char)
            }
            _ => s.push_str(&format!("%{b:02X}")),
        }
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extension_pages_open_only_with_their_own_key() {
        let a = "a".repeat(32);
        let keys = |id: &str| match id {
            x if x == "a".repeat(32) => Some("ka".to_string()),
            x if x == "b".repeat(32) => Some(String::new()), // installed before keys existed, or unpacked
            _ => None,
        };
        let u = |id: &str, rest: &str| format!("chrome-extension://{id}/{rest}");
        assert_eq!(
            own_page(&u(&a, "w.html#/step?x=1#flux=ka"), keys),
            Some((a.clone(), u(&a, "w.html#/step?x=1")))
        );
        for bad in [
            u(&a, "w.html"),
            u(&a, "w.html#flux="),
            u(&a, "w.html#flux=kb"),
            u(&"b".repeat(32), "w.html#flux="),
            u(&"c".repeat(32), "w.html#flux=ka"),
            "https://site.example/#flux=ka".into(),
        ] {
            assert_eq!(own_page(&bad, keys), None, "{bad}");
        }
    }

    #[test]
    fn a_window_is_asked_for_at_the_end_of_an_extension_address() {
        let u = |x: &str| {
            format!(
                "chrome-extension://{}/p.html?a=1#/lock#flux=k{x}",
                "a".repeat(32)
            )
        };
        let of = |x: &str| {
            let u = u(x);
            let (page, ask) = split_ask(&u);
            (
                page.to_string(),
                ask.map(|a| (a.width, a.height, a.at, a.change)),
            )
        };
        let plain = u("");
        assert_eq!(of(""), (plain.clone(), None));
        assert_eq!(
            of("#flux-window=380,630,-900,120"),
            (
                plain.clone(),
                Some((Some(380.0), Some(630.0), Some((-900.0, 120.0)), None))
            )
        );
        assert_eq!(
            of("#flux-window=,,,5,1"),
            (plain.clone(), Some((None, None, None, Some(true))))
        );
        assert_eq!(
            of("#flux-window=x"),
            (plain, Some((None, None, None, None)))
        );
        // `focused: false` when it is made is not a change of one that is there.
        let quiet = u("#flux-window=9,9,1,1,2");
        let ask = split_ask(&quiet).1;
        assert!(ask.is_some_and(|a| a.quiet && a.change.is_none()));
        // A side panel is neither.
        let panel = u("#flux-window=,,,,3");
        let ask = split_ask(&panel).1.unwrap();
        assert!(ask.panel == Some(crate::Panel::Tab) && ask.change.is_none() && !ask.quiet);
        assert!(!crate::Ask::changes(&Some(ask)));
        let all = u("#flux-window=,,,,4");
        assert!(split_ask(&all).1.unwrap().panel == Some(crate::Panel::All));
        for (n, what) in [(5, crate::Panel::CloseTab), (6, crate::Panel::Close)] {
            let shut = u(&format!("#flux-window=,,,,{n}"));
            let ask = split_ask(&shut).1;
            assert!(ask.unwrap().panel == Some(what) && crate::Ask::changes(&ask));
        }
        // A website keeps its own address.
        let web = "https://site.example/#flux-window=1,1";
        assert!(split_ask(web).0 == web && split_ask(web).1.is_none());
    }

    #[test]
    fn a_new_tab_has_many_names_and_can_wait_behind() {
        for u in [
            "chrome://newtab",
            "chrome://newtab/",
            "edge://newtab/",
            "chrome://new-tab-page/",
        ] {
            assert_eq!(new_tab(u.into()), "about:blank#flux-worker");
        }
        for u in [
            "chrome://settings/",
            "chrome://newtab.evil/",
            "https://a.b/chrome://newtab",
            "file:///c:/x",
        ] {
            assert_eq!(new_tab(u.into()), u);
        }
        let (u, worker) = from_worker("about:blank#flux-behind#flux-worker");
        assert!(worker && split_behind(u) == ("about:blank", true));
        assert_eq!(split_behind("https://a.b/#x"), ("https://a.b/#x", false));
        let (u, _) = from_worker("https://a.b/#x#flux-behind#flux=k1#flux-worker");
        let (u, key) = split_web_key(u);
        assert_eq!(
            (split_behind(u), key),
            (("https://a.b/#x", true), Some("k1"))
        );
        // The key of a page of an extension is looked at elsewhere (`own_page`).
        let own = "chrome-extension://x/p.html#flux=k1";
        assert_eq!(split_web_key(own), (own, None));
    }

    #[test]
    fn no_key_where_a_website_can_read_the_wrapper() {
        let d = std::env::temp_dir().join(format!("dl-war-{}", std::process::id()));
        for (n, (res, keyed)) in [
            ("*", false),
            ("/js/*", false),
            ("*.JS", false),
            ("js/flux-??????.js", false),
            ("js/content.js", true),
            ("img/*", true),
            ("*.png", true),
        ]
        .into_iter()
        .enumerate()
        {
            let dir = d.join(n.to_string());
            std::fs::create_dir_all(dir.join("js")).unwrap();
            std::fs::write(dir.join("js/w.js"), "1").unwrap();
            let mut m = json!({"background":{"service_worker":"js/w.js"},
                "web_accessible_resources":[{"resources":["a.css"]},{"resources":[res]}]});
            let w = wrap(&dir, &mut m, "k9").unwrap().unwrap();
            assert_eq!(w.keyed, keyed, "{res}");
            let shim = std::fs::read_to_string(dir.join("js").join(SHIM)).unwrap();
            assert_eq!(shim.contains("k9"), keyed, "{res}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pages_of_a_worker_are_known_and_an_old_wrapper_is_renewed() {
        assert_eq!(
            from_worker("https://a.b/x#y#flux-worker"),
            ("https://a.b/x#y", true)
        );
        assert_eq!(from_worker("https://a.b/x#y"), ("https://a.b/x#y", false));
        let dir = std::env::temp_dir().join(format!("flux-shim-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bg")).unwrap();
        let at = dir.join("bg").join(SHIM);
        let manifest = |w: &str| {
            let m = serde_json::json!({ "background": { "service_worker": w } });
            std::fs::write(dir.join("manifest.json"), m.to_string()).unwrap();
        };
        // An extension that is not wrapped stays as it is.
        manifest("bg/sw.js");
        std::fs::write(&at, "theirs").unwrap();
        refresh(&dir, "k1");
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "theirs");
        manifest("bg/flux-worker.js");
        // Not ours, though it has the name.
        assert!(!refresh(&dir, "k1"));
        std::fs::write(&at, "old #flux-worker #flux=k1").unwrap();
        refresh(&dir, "k1");
        let new = std::fs::read_to_string(&at).unwrap();
        assert!(new.contains("#flux=k1") && new.contains(WEB) && !new.contains('@'));
        // Ours under another name: the file keeps it, and its key.
        manifest("bg/other-worker.js");
        let was = dir.join("bg/other-compat.js");
        std::fs::write(&was, "old '#other=k1'").unwrap();
        assert!(refresh(&dir, "k1"));
        assert_eq!(std::fs::read_to_string(&was).unwrap(), new);
        manifest("bg/flux-worker.js");
        // Without a key of its own it gets none.
        std::fs::write(&at, "old #flux-worker").unwrap();
        assert!(refresh(&dir, "k1"));
        assert!(!std::fs::read_to_string(&at).unwrap().contains("k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wraps_beside_the_original_and_never_overwrites() {
        let d = std::env::temp_dir().join(format!("dl-wrap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bg")).unwrap();
        std::fs::write(d.join("bg/my worker.js"), "1").unwrap();

        let mut m =
            json!({"action":{},"background":{"service_worker":"/bg/my worker.js","type":"module"}});
        assert_eq!(
            wrap(&d, &mut m, "k1"),
            Ok(Some(Wrapped {
                click: true,
                keyed: true
            }))
        );
        let shim = std::fs::read_to_string(d.join("bg/flux-compat.js")).unwrap();
        assert!(shim.contains("'#flux=k1'") && !shim.contains("@KEY@"));
        assert_eq!(m["background"]["service_worker"], "bg/flux-worker.js");
        let e = std::fs::read_to_string(d.join("bg/flux-worker.js")).unwrap();
        assert_eq!(
            e,
            "import \"./flux-compat.js\";\nimport \"./my%20worker.js\";\n"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("bg/my worker.js")).unwrap(),
            "1"
        );

        // Second time: the files exist already, the manifest stays as it is.
        let mut again = json!({"background":{"service_worker":"bg/my worker.js"}});
        assert_eq!(wrap(&d, &mut again, "k"), Ok(None));
        assert_eq!(again["background"]["service_worker"], "bg/my worker.js");

        // Classic worker with a popup: wrapped, but its button opens the popup.
        std::fs::write(d.join("w.js"), "1").unwrap();
        let mut c =
            json!({"action":{"default_popup":"p.html"},"background":{"service_worker":"w.js"}});
        assert_eq!(
            wrap(&d, &mut c, "k"),
            Ok(Some(Wrapped {
                click: false,
                keyed: true
            }))
        );
        assert_eq!(c["background"]["service_worker"], ENTRY);
        let e = std::fs::read_to_string(d.join(ENTRY)).unwrap();
        assert_eq!(e, "importScripts(\"./flux-compat.js\", \"./w.js\");\n");

        // Outside the folder, or missing: untouched.
        for sw in ["../x.js", "none.js"] {
            let mut m = json!({"background":{"service_worker":sw}});
            assert_eq!(wrap(&d, &mut m, "k"), Ok(None));
            assert_eq!(m["background"]["service_worker"], sw);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
