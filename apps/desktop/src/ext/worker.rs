//! Compatibility wrapper around the background worker of an installed (never an unpacked) MV3 extension.
//! WebView2 reports every view as a tab in its own `popup` window, and has no toolbar button to click; the
//! wrapper makes `tabs`/`windows` queries answer the way a one-window browser would and delivers our toolbar
//! click to `action.onClicked`. It runs with the extension's own rights only and has no channel to Rust.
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
/// The names in extensions installed before the browser was called Flux: the two files and what ends an address. An
/// extension gets the present ones with its next update. Not before: the engine registers a worker once per version, and
/// one whose file has another name in the same version never starts.
const OLD: (&str, &str, &str, &str) = (
    "dotlane-worker.js",
    "dotlane-compat.js",
    "#dotlane-worker",
    "#dotlane=",
);
/// Page of the extension (always present) that `POPUP_JS` turns into a toolbar click.
pub const CLICK_PAGE: &str = "manifest.json";

const JS: &str = r#"(()=>{const c=self.chrome,T=c&&c.tabs,R=c&&c.runtime;if(!T||!R)return;
const set=(o,k,f)=>{try{Object.defineProperty(o,k,{value:f,configurable:true,writable:true})}catch{}};
const cb=(p,f)=>{if(typeof f==='function'){p.then(f,()=>f());return}return p};
const man=R.getManifest(),A=c.action,home=R.getURL(''),own=[home+'manifest.json'];
if(man.action&&man.action.default_popup)own.push(R.getURL(man.action.default_popup).split(/[?#]/)[0]);
const page=t=>!own.some(u=>(t.url||t.pendingUrl||'').startsWith(u));
const q=T.query.bind(T);
const find=async o=>{o={...o};if(o.windowType==='normal')delete o.windowType;if(o.windowId===-2){delete o.windowId;o.lastFocusedWindow=true}
if(!o.active||o.windowType||o.windowId!=null)return(await q(o)).filter(page);
delete o.currentWindow;delete o.lastFocusedWindow;
const r=(await q({...o,lastFocusedWindow:true})).filter(page);if(r.length)return r.slice(0,1);
return(await q(o)).filter(page).sort((a,b)=>(b.lastAccessed||0)-(a.lastAccessed||0)).slice(0,1)};
set(T,'query',(o,f)=>cb(find(o||{}),f));
const raw=T.create.bind(T),mk=async o=>{const had=new Set((await q({})).map(t=>t.id)),r=await raw(o);if(r)return r;
for(let i=0;i<40;i++){const t=(await q({})).find(t=>!had.has(t.id)&&page(t)&&t.url!=='about:blank');if(t)return t;await new Promise(k=>setTimeout(k,75))}};
const open=o=>{o={...o};if(o.url)try{const u=new URL(o.url,home).href;if(u.startsWith(home))o.url=u+'@KEY@';else if(/^https?:/.test(u))o.url=u+'@WEB@'}catch{}return mk(o)};
set(T,'create',(o,f)=>cb(open(o||{}),f));
set(T,'duplicate',(id,f)=>cb(T.get(id).then(t=>t.url?open({url:t.url}):undefined),f));
const opt=(man.options_ui&&man.options_ui.page)||man.options_page;
if(opt)set(R,'openOptionsPage',f=>cb(open({url:opt}).then(()=>{}),f));
const W=c.windows,plain=w=>w&&w.type==='popup'?{...w,type:'normal'}:w;
if(W)for(const k of['get','getAll','getCurrent','getLastFocused']){const g=W[k]&&W[k].bind(W);if(g)set(W,k,(...a)=>{
const f=typeof a[a.length-1]==='function'?a.pop():0;
a=a.map(x=>{if(x&&x.windowTypes&&x.windowTypes.includes('normal')){x={...x};delete x.windowTypes}return x});
return cb(g(...a).then(r=>Array.isArray(r)?r.map(plain):plain(r)),f)})}
if(W&&W.create){const mw=W.create.bind(W),mine=u=>{try{return new URL(u,home).href.startsWith(home)}catch{return false}};
set(W,'create',(o,f)=>{const u=[].concat((o&&o.url)||[]);if(!u.length||!u.every(mine))return cb(mw(o),f);
return cb(Promise.all(u.map(x=>open({url:x}))).then(t=>W.get(t[0].windowId,{populate:true})),f)})}
const E=A&&A.onClicked;if(E&&man.action&&!man.action.default_popup){const L=new Set,add=E.addListener.bind(E),del=E.removeListener.bind(E);
set(E,'addListener',f=>{L.add(f);add(f)});set(E,'removeListener',f=>{L.delete(f);del(f)});
self.addEventListener('message',e=>{if(e.data!=='flux-click'||!e.source||e.source.url!==home+'manifest.json')return;
e.stopImmediatePropagation();const none={id:-1,index:0,windowId:-1,active:true,highlighted:true,pinned:false,incognito:false,url:'chrome://newtab/',title:''};
e.waitUntil(find({active:true}).then(([t=none])=>{for(const f of L)try{f(t)}catch(x){console.error(x)}}))})}
})();
"#;

/// Ends the address of a website that a worker opens, so that a welcome page can be told from a click on a site. No
/// secret: a site that writes it into its own links gains nothing.
const WEB: &str = "#flux-worker";

/// The address without that mark, and whether it had one.
pub fn from_worker(url: &str) -> (&str, bool) {
    match url.strip_suffix(WEB).or(url.strip_suffix(OLD.2)) {
        Some(u) => (u, true),
        None => (url, split_key(url).is_some()),
    }
}

fn shim_js(suffix: &str) -> String {
    JS.replace("@KEY@", suffix).replace("@WEB@", WEB)
}

/// Bring the wrapper of an extension that was installed by an older Flux up to date, before it is added to another
/// account. Only our own file is written, and only where it is.
pub fn refresh(dir: &Path, key: &str) {
    let raw = std::fs::read(dir.join("manifest.json")).unwrap_or_default();
    let raw: Value = serde_json::from_slice(&raw).unwrap_or_default();
    let worker = raw["background"]["service_worker"].as_str().unwrap_or("");
    let old = worker.ends_with(OLD.0);
    let Some(folder) = worker
        .strip_suffix(if old { OLD.0 } else { ENTRY })
        .filter(|f| f.is_empty() || super::manifest::safe_rel(f.trim_end_matches('/')).is_some())
    else {
        return;
    };
    let at = dir.join(folder).join(if old { OLD.1 } else { SHIM });
    let Ok(now) = std::fs::read_to_string(&at) else {
        return;
    };
    let has = |mark: &str| !key.is_empty() && now.contains(&format!("{mark}{key}"));
    let new = shim_js(&if has(MARK) || has(OLD.3) {
        format!("{MARK}{key}")
    } else {
        String::new()
    });
    if new != now
        && let Err(e) = std::fs::write(&at, new)
    {
        tracing::warn!("extension wrapper not brought up to date: {e}");
    }
}

/// Between the address and the key.
const MARK: &str = "#flux=";

/// What `wrap` did.
#[derive(Debug, PartialEq)]
pub struct Wrapped {
    /// The toolbar button can deliver clicks to the worker.
    pub click: bool,
    /// The wrapper holds the key.
    pub keyed: bool,
}

/// Splits off the key that a worker adds to an address, under its present or its former name.
pub fn split_key(url: &str) -> Option<(&str, &str)> {
    url.rsplit_once(MARK).or(url.rsplit_once(OLD.3))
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
        assert_eq!(
            from_worker("https://a.b/x#dotlane-worker"),
            ("https://a.b/x", true)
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
        std::fs::write(&at, "old #flux=k1").unwrap();
        refresh(&dir, "k1");
        let new = std::fs::read_to_string(&at).unwrap();
        assert!(new.contains("#flux=k1") && new.contains(WEB) && !new.contains('@'));
        // Installed under the former name: the file keeps its name, its key comes along.
        manifest("bg/dotlane-worker.js");
        let was = dir.join("bg/dotlane-compat.js");
        std::fs::write(&was, "old '#dotlane=k1'").unwrap();
        refresh(&dir, "k1");
        let new = std::fs::read_to_string(&was).unwrap();
        assert!(new.contains("'#flux=k1'") && !new.contains("dotlane"));
        manifest("bg/flux-worker.js");
        // Without a key of its own it gets none.
        std::fs::write(&at, "old").unwrap();
        refresh(&dir, "k1");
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
