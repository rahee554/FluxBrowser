//! Finding elements: snapshot refs (`e12`, `f1e12`) and Playwright-style locators, in every frame of the page,
//! plus the checks an element must pass before it is used (docs/MCP.md "Locators", "Waiting").
use super::Page;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A DOM node: the CDP session it lives in ("" = the page), the frame number shown in refs, its backend id.
#[derive(Clone, Debug, PartialEq)]
pub struct Elem {
    pub session: String,
    pub frame: u32,
    pub node: i64,
}

impl Elem {
    pub fn name(&self) -> String {
        make_ref(self.frame, self.node)
    }
}

pub fn make_ref(frame: u32, node: i64) -> String {
    if frame == 0 {
        format!("e{node}")
    } else {
        format!("f{frame}e{node}")
    }
}

/// `e12` or `f1e12`.
pub fn parse_ref(r: &str) -> Option<(u32, i64)> {
    let (frame, rest) = match r.strip_prefix('f') {
        Some(x) => {
            let (f, e) = x.split_once('e')?;
            (f.parse().ok().filter(|f| *f > 0)?, e)
        }
        None => (0, r.strip_prefix('e')?),
    };
    Some((frame, rest.parse::<i64>().ok().filter(|n| *n > 0)?))
}

#[derive(Debug, PartialEq, Clone)]
pub struct Text {
    pub text: String,
    /// Whole string, case-sensitive; otherwise a part of it in any case.
    pub exact: bool,
}

impl Text {
    pub fn matches(&self, s: &str) -> bool {
        let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        // A long name copied from a snapshot, where it was cut.
        if let Some(start) = self.text.strip_suffix("...").filter(|t| t.len() > 60) {
            return norm(s).starts_with(&norm(start));
        }
        if self.exact {
            norm(s) == norm(&self.text)
        } else {
            norm(s)
                .to_lowercase()
                .contains(&norm(&self.text).to_lowercase())
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub enum Step {
    /// `kind` is one of JS_KINDS.
    Js {
        kind: &'static str,
        text: Text,
    },
    Role {
        role: String,
        name: Option<Text>,
        /// `checked`, `disabled`, `expanded`, `level`, `pressed`, `selected`.
        props: Vec<(String, String)>,
    },
    /// Continue inside the iframe this CSS selector finds.
    Frame(String),
    Nth(i64),
}

const JS_KINDS: [(&str, &str); 9] = [
    ("css=", "css"),
    ("text=", "text"),
    ("label=", "label"),
    ("placeholder=", "placeholder"),
    ("alt=", "alt"),
    ("title=", "title"),
    ("testid=", "testid"),
    ("data-testid=", "testid"),
    ("id=", "id"),
];
const PROPS: [&str; 6] = [
    "checked", "disabled", "expanded", "level", "pressed", "selected",
];

/// `"Save"` = exact, `"Save"i` or bare text = any part, any case.
fn parse_text(s: &str) -> Text {
    let s = s.trim();
    for q in ['"', '\''] {
        let Some(rest) = s.strip_prefix(q) else {
            continue;
        };
        let (body, exact) = match rest.strip_suffix('i').and_then(|r| r.strip_suffix(q)) {
            Some(b) => (b, false),
            None => match rest.strip_suffix(q) {
                Some(b) => (b, true),
                None => continue,
            },
        };
        return Text {
            text: body.replace(&format!("\\{q}"), &q.to_string()),
            exact,
        };
    }
    Text {
        text: s.into(),
        exact: false,
    }
}

/// Split at `sep` where it is not inside quotes or brackets.
fn split_outside<'a>(s: &'a str, sep: &str) -> Vec<&'a str> {
    let (mut out, mut from, mut quote, mut depth) = (vec![], 0, None, 0i32);
    let mut prev = ' ';
    for (i, c) in s.char_indices() {
        if quote.is_none() && depth <= 0 && i >= from && s[i..].starts_with(sep) {
            out.push(&s[from..i]);
            from = i + sep.len();
        }
        match quote {
            Some(q) if c == q && prev != '\\' => quote = None,
            Some(_) => {}
            // An apostrophe inside a word ("don't") is not a quote.
            None if (c == '"' || c == '\'') && !prev.is_alphanumeric() => quote = Some(c),
            None if c == '[' || c == '(' => depth += 1,
            None if c == ']' || c == ')' => depth -= 1,
            None => {}
        }
        prev = c;
    }
    out.push(&s[from.min(s.len())..]);
    out
}

fn parse_role(s: &str) -> Result<Step, String> {
    let (role, mut rest) = s.split_at(s.find('[').unwrap_or(s.len()));
    let role = role.trim().to_ascii_lowercase();
    if role.is_empty() || !role.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(format!("bad role in '{s}'"));
    }
    let (mut name, mut props) = (None, vec![]);
    while !rest.trim().is_empty() {
        let body = rest
            .trim_start()
            .strip_prefix('[')
            .ok_or_else(|| format!("bad locator '{s}'"))?;
        let part = split_outside(body, "]")[0];
        rest = body.get(part.len() + 1..).unwrap_or("");
        let (k, v) = part.split_once('=').unwrap_or((part, "true"));
        match k.trim() {
            "name" => name = Some(parse_text(v)),
            k if PROPS.contains(&k) => {
                props.push((k.into(), v.trim().trim_matches('"').to_string()))
            }
            k => return Err(format!("unknown role option '{k}'")),
        }
    }
    Ok(Step::Role { role, name, props })
}

/// Parse a locator (not a ref).
pub fn parse(s: &str) -> Result<Vec<Step>, String> {
    let help = || {
        format!("'{s}' is not a ref (e12) or a locator. Use button \"Save\", role=link[name=\"Docs\"], text=Sign in, label=Email, placeholder=Search, testid=login, css=#id; chain with ' >> ', pick one with ' >> nth=0', enter an iframe with 'frame=#id >> ...'")
    };
    let mut out = vec![];
    for part in split_outside(s, " >> ") {
        let part = part.trim();
        let step = if let Some((p, kind)) = JS_KINDS.iter().find(|(p, _)| part.starts_with(p)) {
            let v = &part[p.len()..];
            let text = match *kind {
                "css" => Text {
                    text: v.trim().into(),
                    exact: true,
                },
                "testid" | "id" => Text {
                    exact: true,
                    ..parse_text(v)
                },
                _ => parse_text(v),
            };
            if text.text.is_empty() {
                return Err(help());
            }
            Step::Js { kind, text }
        } else if let Some(v) = part.strip_prefix("role=") {
            parse_role(v)?
        } else if let Some(v) = part.strip_prefix("frame=") {
            Step::Frame(v.trim().into())
        } else if let Some(v) = part.strip_prefix("nth=") {
            Step::Nth(v.trim().parse().map_err(|_| help())?)
        } else if part == "first" || part == "last" {
            Step::Nth(if part == "first" { 0 } else { -1 })
        } else if part.starts_with(['#', '.', '[']) {
            Step::Js {
                kind: "css",
                text: Text {
                    text: part.into(),
                    exact: true,
                },
            }
        } else {
            // As written in a snapshot: button "Save"
            let (role, name) = part.split_once(' ').ok_or_else(help)?;
            if !role.chars().all(|c| c.is_ascii_alphabetic()) || !name.trim().starts_with('"') {
                return Err(help());
            }
            Step::Role {
                role: role.to_ascii_lowercase(),
                name: Some(parse_text(name)),
                props: vec![],
            }
        };
        out.push(step);
    }
    if matches!(out.last(), None | Some(Step::Frame(_))) || matches!(out[0], Step::Nth(_)) {
        return Err(help());
    }
    Ok(out)
}

/// Most matches one step returns.
const MAX: usize = 100;

/// `this` = the element or document to search in. Goes through open shadow roots.
const FIND_JS: &str = r#"function(kind,want,exact,max){
const norm=s=>(s||'').replace(/\s+/g,' ').trim(),w=norm(want),l=w.toLowerCase();
const ok=s=>{s=norm(s);return exact?s===w:s.toLowerCase().includes(l)};
const roots=[];const add=r=>{roots.push(r);for(const e of r.querySelectorAll('*'))if(e.shadowRoot)add(e.shadowRoot)};
add(this);if(this.shadowRoot)add(this.shadowRoot);
const all=s=>roots.flatMap(r=>[...r.querySelectorAll(s)]);
const at=n=>all('['+n+']').filter(e=>ok(e.getAttribute(n)));
let out=[];
if(kind==='css')out=all(want);
else if(kind==='id')out=all('[id]').filter(e=>e.id===want);
else if(kind==='testid')out=all('[data-testid],[data-test-id],[data-test]').filter(e=>[e.dataset.testid,e.dataset.testId,e.dataset.test].includes(want));
else if(kind==='alt'||kind==='title')out=at(kind);
else if(kind==='placeholder')out=[...new Set([...at('placeholder'),...at('aria-placeholder')])];
else if(kind==='label'){const by=(e,id)=>e.getRootNode().getElementById?.(id)?.textContent;
out=all('input,select,textarea,button,meter,output,progress,[aria-label],[aria-labelledby],[contenteditable]').filter(e=>[...(e.labels||[])].some(x=>ok(x.textContent))||(e.hasAttribute('aria-label')&&ok(e.getAttribute('aria-label')))||(e.getAttribute('aria-labelledby')||'').split(/\s+/).some(i=>i&&ok(by(e,i))))}
else if(kind==='text'){const skip=/^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|HEAD|TITLE)$/;
const visit=e=>{if(skip.test(e.tagName))return false;
const t=e.tagName==='INPUT'?(/^(button|submit|reset)$/.test(e.type)?e.value:''):(e.shadowRoot?e.shadowRoot.textContent:'')+e.textContent;
if(!norm(t)||(!exact&&!ok(t)))return false;
let hit=false;for(const c of [...e.children,...(e.shadowRoot?e.shadowRoot.children:[])])hit=visit(c)||hit;
if(!hit&&ok(t)){out.push(e);hit=true}return hit};
for(const e of this.children)visit(e)}
return out.slice(0,max)}"#;

/// Elements by role and name, worked out in the page: the accessibility tree needs 50-170 ms after every change, and
/// waits for ever in a frame that is out of view. Covers the roles agents use most; null = ask the tree instead.
/// Names are compared without spaces, because the tree joins inline and block parts differently.
const ROLE_JS: &str = r#"function(role,want,exact,max){
const i=t=>t.split(' ').map(x=>'input[type='+x+']').join();
const own={button:'button,'+i('button submit reset image'),link:'a[href],area[href]',heading:'h1,h2,h3,h4,h5,h6',
textbox:'textarea,[contenteditable=""],[contenteditable=true],input:not([type]):not([list]),'+i('text email tel url password').replaceAll(']',']:not([list])'),
searchbox:'input[type=search]:not([list])',checkbox:'input[type=checkbox]',radio:'input[type=radio]',slider:'input[type=range]',spinbutton:'input[type=number]',
combobox:'select:not([multiple]):not([size]),input[list]',listbox:'select[multiple]',option:'option',image:'img[alt]',dialog:'dialog',
tab:'',menuitem:'',switch:'',treeitem:'',menuitemcheckbox:'',menuitemradio:''}[role];
if(own===undefined)return null;
const flat=s=>(s||'').replace(/\s+/g,'');let w=flat(want);const cut=w.endsWith('...')&&w.length>60;if(cut)w=w.slice(0,-3);const l=w.toLowerCase();
const ok=s=>{s=flat(s);return cut?s.startsWith(w):exact?s===w:s.toLowerCase().includes(l)};
const shown=e=>e.checkVisibility({visibilityProperty:true})&&!e.closest('[aria-hidden=true]');
const seen=n=>n.checkVisibility()||(getComputedStyle(n).display==='contents'&&(!n.parentElement||seen(n.parentElement)));
const text=(n,top)=>{if(n.nodeType===3)return n.data;if(n.nodeType!==1)return '';
if(!top&&(/^(SCRIPT|STYLE|SELECT|TEXTAREA|INPUT)$/.test(n.tagName)||n.getAttribute('aria-hidden')==='true'||(n.tagName!=='SLOT'&&n.tagName!=='OPTION'&&!seen(n))))return '';
if(!top&&n.getAttribute('aria-label'))return n.getAttribute('aria-label');
if(n.tagName==='IMG')return n.alt;
const kids=n.tagName==='SLOT'&&n.assignedNodes().length?n.assignedNodes():(n.shadowRoot||n).childNodes;
return [...kids].map(c=>text(c)).join('')};
const name=e=>{const a=n=>e.getAttribute(n)||'';
const by=a('aria-labelledby').split(/\s+/).map(x=>x&&e.getRootNode().getElementById?.(x)).filter(Boolean).map(x=>x.getAttribute('aria-label')||text(x,true)).join('');if(flat(by))return by;
if(flat(a('aria-label')))return a('aria-label');
if(e.tagName==='INPUT'&&/^(button|submit|reset)$/.test(e.type))return e.value||(e.type==='submit'?'Submit':e.type==='reset'?'Reset':a('title'));
if(e.tagName==='IMG'||e.type==='image')return a('alt')||a('title');
const lab=[...(e.labels||[])].map(x=>text(x,true)).join('');if(flat(lab))return lab;
if(e.matches('input,select,textarea'))return a('title')||a('placeholder');
const own=e.tagName==='OPTION'?e.label:/^(textbox|combobox|listbox|dialog|slider)$/.test(role)?'':text(e,true);
return flat(own)?own:a('title')||a('aria-placeholder')};
const roots=[];const add=r=>{roots.push(r);for(const e of r.querySelectorAll('*'))if(e.shadowRoot)add(e.shadowRoot)};
add(this);if(this.shadowRoot)add(this.shadowRoot);
const asked=e=>(e.getAttribute('role')||'').trim().split(/\s+/)[0].toLowerCase(),alias=role==='image'?'img':role;
const sel=(own?own+',':'')+'[role]',out=[];
for(const r of roots)for(const e of r.querySelectorAll(sel)){const x=asked(e);
if(x?x!==role&&x!==alias:!own||!e.matches(own))continue;
if(e.tagName==='OPTION'?!e.closest('select')||!shown(e.closest('select')):!shown(e))continue;
if(want!==null&&!ok(name(e)))continue;out.push(e);if(out.length>=max)break}
return out}"#;

/// '' when usable, else what is wrong. `need` lists: visible, stable, enabled, editable.
const STATE_JS: &str = r#"async function(need){
const e=this.nodeType===1?this:this.parentElement;if(!e||!e.isConnected)return 'gone';
const box=()=>{const r=e.getBoundingClientRect();return [r.x,r.y,r.width,r.height]};
const has=n=>need.includes(n);
if(has('visible')){const b=box();if(!(b[2]>0&&b[3]>0)||getComputedStyle(e).visibility!=='visible')return 'not visible'}
if(has('enabled')){if(e.matches(':disabled')||e.closest('[aria-disabled=true]'))return 'disabled';if(e.closest('[inert]'))return 'inert'}
if(has('editable')){const t=e.matches('input,textarea,select')||e.isContentEditable?e:e.control||e;
if(t.readOnly||t.getAttribute('aria-readonly')==='true')return 'read-only'}
if(has('stable')){const a=box();const t=performance.now();
await new Promise(r=>{const f=()=>performance.now()-t<8?requestAnimationFrame(r):r();requestAnimationFrame(f);setTimeout(r,100)});
if(box().some((v,i)=>Math.abs(v-a[i])>0.5))return 'still moving'}
return ''}"#;

const DESC_FN: &str = r#"(e=>{if(!e)return 'nothing';if(e.nodeType!==1)e=e.parentElement||e.documentElement||e;
const c=typeof e.className==='string'&&e.className.trim()?'.'+e.className.trim().split(/\s+/).slice(0,2).join('.'):'';
const t=(e.innerText||e.value||e.getAttribute?.('aria-label')||'').replace(/\s+/g,' ').trim().slice(0,40);
return '<'+(e.tagName||'document').toLowerCase()+(e.id?'#'+e.id:c)+'>'+(t?' "'+t+'"':'')})"#;

/// `hit` is what a click at the point would reach: '' if that is (part of) this element.
fn hit_js() -> String {
    format!(
        r#"function(hit){{const e=this.nodeType===1?this:this.parentElement;
for(let n=hit;n;n=n.parentNode||n.host)if(n===e)return '';
const h=hit.nodeType===1?hit:hit.parentElement;if(!h)return '';
const own=e.closest('a,button,label,summary,[role=button],[role=link],[role=menuitem],[role=tab],[role=option],[role=checkbox],[role=radio],[role=switch]');
if(own&&own.contains(h))return '';
if([...(e.labels||[])].some(l=>l.contains(h)))return '';
return 'covered by '+{DESC_FN}(h)}}"#
    )
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// Object group of every remote object made here; released when the action ends (`release`).
const GROUP: &str = "flux-agent";

pub fn release(p: Page, sessions: &std::collections::BTreeSet<String>) {
    for s in sessions {
        let _ = (p.call)(
            s,
            "Runtime.releaseObjectGroup",
            json!({"objectGroup": GROUP}),
        );
    }
}

fn object(p: Page, e: &Elem) -> Result<String, String> {
    (p.call)(
        &e.session,
        "DOM.resolveNode",
        json!({"backendNodeId": e.node, "objectGroup": GROUP}),
    )?["object"]["objectId"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "gone".into())
}

/// Call a function with `this` = the element. Promises are awaited.
fn call_on(p: Page, e: &Elem, f: &str, args: Value, by_value: bool) -> Result<Value, String> {
    let o = object(p, e)?;
    let v = (p.call)(
        &e.session,
        "Runtime.callFunctionOn",
        json!({"functionDeclaration": f, "objectId": o, "arguments": args, "returnByValue": by_value,
               "awaitPromise": true, "userGesture": true, "objectGroup": GROUP}),
    )?;
    if let Some(x) = v.get("exceptionDetails") {
        let d = x["exception"]["description"]
            .as_str()
            .or_else(|| x["text"].as_str());
        return Err(d
            .unwrap_or("script failed")
            .lines()
            .next()
            .unwrap_or("")
            .into());
    }
    Ok(v["result"].clone())
}

/// Like `call_on` with plain arguments; the result comes back as JSON.
pub fn js(p: Page, e: &Elem, f: &str, args: &[Value]) -> Result<Value, String> {
    let args: Vec<Value> = args.iter().map(|a| json!({"value": a})).collect();
    Ok(call_on(p, e, f, json!(args), true)?["value"].clone())
}

/// An agent's own function on the element with one argument; an error comes with its whole stack.
pub fn run(p: Page, e: &Elem, f: &str, arg: &Value) -> Result<Value, String> {
    let o = object(p, e)?;
    let v = (p.call)(
        &e.session,
        "Runtime.callFunctionOn",
        json!({"functionDeclaration": f, "objectId": o, "arguments": [{"value": arg}], "returnByValue": true,
               "awaitPromise": true, "userGesture": true, "objectGroup": GROUP}),
    )?;
    if let Some(x) = v.get("exceptionDetails") {
        let d = x["exception"]["description"]
            .as_str()
            .or_else(|| x["exception"]["value"].as_str())
            .or_else(|| x["text"].as_str());
        return Err(d.unwrap_or("script failed").chars().take(4000).collect());
    }
    Ok(v["result"]["value"].clone())
}

pub fn describe(p: Page, e: &Elem) -> String {
    js(p, e, &format!("function(){{return {DESC_FN}(this)}}"), &[])
        .map(|v| str_of(&v))
        .unwrap_or_default()
}

/// Out-of-process iframes known for the tab.
#[derive(Debug, Clone)]
pub struct Frame {
    pub n: u32,
    pub id: String,
    pub session: String,
    /// Session of the page or frame that contains it.
    pub parent: String,
}

pub fn frames(p: Page) -> Vec<Frame> {
    frames_in(&(p.info)().unwrap_or_default())
}

fn frames_in(info: &Value) -> Vec<Frame> {
    info["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| Frame {
            n: f["n"].as_u64().unwrap_or(0) as u32,
            id: str_of(&f["id"]),
            session: str_of(&f["session"]),
            parent: str_of(&f["parent"]),
        })
        .collect()
}

/// The document of a session's own top frame.
fn document(p: Page, session: &str, frame: u32) -> Result<Elem, String> {
    let d = (p.call)(session, "DOM.getDocument", json!({"depth": 0}))?;
    let node = d["root"]["backendNodeId"].as_i64().ok_or("no document")?;
    Ok(Elem {
        session: session.into(),
        frame,
        node,
    })
}

/// The document inside an iframe element.
pub fn content(p: Page, iframe: &Elem) -> Result<Elem, String> {
    let d = (p.call)(
        &iframe.session,
        "DOM.describeNode",
        json!({"backendNodeId": iframe.node}),
    )?;
    if let Some(node) = d["node"]["contentDocument"]["backendNodeId"].as_i64() {
        return Ok(Elem {
            node,
            ..iframe.clone()
        });
    }
    let id = str_of(&d["node"]["frameId"]);
    let f = frames(p)
        .into_iter()
        .find(|f| !id.is_empty() && f.id == id)
        .ok_or("the frame is not loaded")?;
    document(p, &f.session, f.n)
}

fn child_ids(tree: &Value, out: &mut Vec<String>) {
    for c in tree["childFrames"].as_array().into_iter().flatten() {
        out.push(str_of(&c["frame"]["id"]));
        child_ids(c, out);
    }
}

/// Every document of the page except the top one.
fn inner_documents(p: Page) -> Vec<Elem> {
    let mut out = vec![];
    let mut sessions = vec![(String::new(), 0)];
    for f in frames(p) {
        out.extend(document(p, &f.session, f.n));
        sessions.push((f.session, f.n));
    }
    for (session, frame) in sessions {
        let tree = (p.call)(&session, "Page.getFrameTree", json!({})).unwrap_or_default();
        let mut ids = vec![];
        child_ids(&tree["frameTree"], &mut ids);
        for id in ids.iter().take(30) {
            let owner = (p.call)(&session, "DOM.getFrameOwner", json!({"frameId": id}));
            let Some(node) = owner
                .ok()
                .and_then(|o| o["backendNodeId"].as_i64())
                .filter(|n| *n > 0)
            else {
                continue;
            };
            let d = (p.call)(&session, "DOM.describeNode", json!({"backendNodeId": node}));
            if let Some(node) = d
                .ok()
                .and_then(|d| d["node"]["contentDocument"]["backendNodeId"].as_i64())
            {
                out.push(Elem {
                    session: session.clone(),
                    frame,
                    node,
                });
            }
        }
    }
    out
}

fn find_js(p: Page, scope: &Elem, kind: &str, t: &Text) -> Result<Vec<Elem>, String> {
    let args = json!([{"value": kind}, {"value": t.text}, {"value": t.exact}, {"value": MAX}]);
    let list = call_on(p, scope, FIND_JS, args, false).map_err(|e| {
        if e.contains("SyntaxError") {
            format!("'{}' is not a valid CSS selector", t.text)
        } else {
            e
        }
    })?;
    elements(p, scope, &list)
}

/// The nodes of a JavaScript array of elements.
fn elements(p: Page, scope: &Elem, list: &Value) -> Result<Vec<Elem>, String> {
    let Some(id) = list["objectId"].as_str() else {
        return Ok(vec![]);
    };
    let props = (p.call)(
        &scope.session,
        "Runtime.getProperties",
        json!({"objectId": id, "ownProperties": true}),
    )?;
    let mut out = vec![];
    for x in props["result"].as_array().into_iter().flatten() {
        let index = x["name"]
            .as_str()
            .is_some_and(|n| n.parse::<usize>().is_ok());
        let Some(o) = x["value"]["objectId"].as_str().filter(|_| index) else {
            continue;
        };
        let d = (p.call)(&scope.session, "DOM.describeNode", json!({"objectId": o}))?;
        if let Some(node) = d["node"]["backendNodeId"].as_i64() {
            out.push(Elem {
                node,
                ..scope.clone()
            });
        }
    }
    Ok(out)
}

fn find_role(
    p: Page,
    scope: &Elem,
    role: &str,
    name: Option<&Text>,
    props: &[(String, String)],
) -> Result<Vec<Elem>, String> {
    // Chromium's own name for images; `img` is the ARIA one.
    let role = if role == "img" { "image" } else { role };
    if props.is_empty() {
        let (text, exact) = name.map_or((Value::Null, true), |t| (json!(t.text), t.exact));
        let args = json!([{"value": role}, {"value": text}, {"value": exact}, {"value": MAX}]);
        // Undefined for a role it does not know, or a page that changed under it.
        if let Ok(list) = call_on(p, scope, ROLE_JS, args, false) {
            let known = list["subtype"] == "array";
            let hits = elements(p, scope, &list)?;
            // In another site's frame the tree is slow and scrolls the page: only for roles the script does not know.
            if known && (!hits.is_empty() || !scope.session.is_empty()) {
                return Ok(hits);
            }
        }
    }
    let v = ax(
        p,
        &scope.session,
        "Accessibility.queryAXTree",
        json!({"backendNodeId": scope.node, "role": role}),
    )?;
    Ok(v["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|n| n["ignored"] != true)
        .filter(|n| name.is_none_or(|t| t.matches(n["name"]["value"].as_str().unwrap_or(""))))
        .filter(|n| {
            props.iter().all(|(k, want)| {
                let have = n["properties"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|x| x["name"] == k.as_str())
                    .map(|x| match &x["value"]["value"] {
                        Value::String(s) => s.clone(),
                        v => v.to_string(),
                    });
                have.as_deref().unwrap_or("false") == want
            })
        })
        .filter_map(|n| n["backendDOMNodeId"].as_i64())
        .take(MAX)
        .map(|node| Elem {
            node,
            ..scope.clone()
        })
        .collect())
}

/// Hidden twins (a mobile menu, a closed dialog) only count when nothing visible matches.
fn prefer_visible(p: Page, all: Vec<Elem>) -> Vec<Elem> {
    if all.len() < 2 {
        return all;
    }
    let seen: Vec<Elem> = all.iter().filter(|e| visible(p, e)).cloned().collect();
    if seen.is_empty() {
        all
    } else {
        seen
    }
}

fn walk(p: Page, start: Elem, steps: &[Step]) -> Result<Vec<Elem>, String> {
    let mut at = vec![start];
    for s in steps {
        let mut next: Vec<Elem> = vec![];
        match s {
            Step::Nth(n) => {
                let seen = prefer_visible(p, std::mem::take(&mut at));
                let i = if *n < 0 { seen.len() as i64 + n } else { *n };
                next.extend(usize::try_from(i).ok().and_then(|i| seen.get(i).cloned()));
            }
            Step::Frame(css) => {
                let t = Text {
                    text: css.clone(),
                    exact: true,
                };
                for a in &at {
                    for f in find_js(p, a, "css", &t)? {
                        next.extend(content(p, &f));
                    }
                }
            }
            Step::Js { kind, text } => {
                for a in &at {
                    next.extend(find_js(p, a, kind, text)?);
                }
            }
            Step::Role { role, name, props } => {
                for a in &at {
                    next.extend(find_role(p, a, role, name.as_ref(), props)?);
                }
            }
        }
        let mut uniq: Vec<Elem> = vec![];
        for e in next {
            if !uniq.contains(&e) {
                uniq.push(e);
            }
        }
        at = uniq;
        if at.is_empty() {
            break;
        }
    }
    Ok(at)
}

/// Every match, hidden ones too: the top document first; if it has none, the first frame that has some.
pub fn matches(p: Page, target: &str) -> Result<Vec<Elem>, String> {
    if let Some((frame, node)) = parse_ref(target) {
        let i = (p.info)()?;
        // The numbers start again in the next document, where this one may be another element.
        if i["doc"] != i["refs"] {
            return Ok(vec![]);
        }
        let session = match frame {
            0 => String::new(),
            n => match frames_in(&i).into_iter().find(|f| f.n == n) {
                Some(f) => f.session,
                None => return Ok(vec![]),
            },
        };
        let e = Elem {
            session,
            frame,
            node,
        };
        return Ok(match object(p, &e) {
            Ok(_) => vec![e],
            Err(x) if fatal(&x) => return Err(x),
            Err(_) => vec![],
        });
    }
    let steps = parse(target)?;
    let hits = walk(p, document(p, "", 0)?, &steps)?;
    if !hits.is_empty() || matches!(steps[0], Step::Frame(_)) {
        return Ok(hits);
    }
    for d in inner_documents(p) {
        let hits = walk(p, d, &steps).unwrap_or_default();
        if !hits.is_empty() {
            return Ok(hits);
        }
    }
    Ok(vec![])
}

fn visible(p: Page, e: &Elem) -> bool {
    state(p, e, &["visible"]).is_ok_and(|s| s.is_empty())
}

/// What `target` means: its matches, the visible ones when there are any. `deep`: when the top document only has hidden
/// ones, look for a visible one in the frames as well.
pub fn find_all(p: Page, target: &str, deep: bool) -> Result<Vec<Elem>, String> {
    let hits = prefer_visible(p, matches(p, target)?);
    if !deep || parse_ref(target).is_some() || hits.first().is_none_or(|e| visible(p, e)) {
        return Ok(hits);
    }
    let steps = parse(target)?;
    if !matches!(steps[0], Step::Frame(_)) {
        for d in inner_documents(p) {
            let mut seen = walk(p, d, &steps).unwrap_or_default();
            seen.retain(|e| visible(p, e));
            if !seen.is_empty() {
                return Ok(seen);
            }
        }
    }
    Ok(hits)
}

/// Errors that waiting cannot fix.
pub fn fatal(e: &str) -> bool {
    ["unknown tab", "tab was closed", "tab is not loaded"].contains(&e)
        || e.starts_with("the page opened a")
        || e.starts_with("AI Agent Control is off")
        || e.starts_with("the user has taken over")
        || e.contains("is not a ref")
        || e.contains("is not a valid CSS selector")
        || e.contains("unknown role option")
        || e.contains("bad role")
}

pub fn state(p: Page, e: &Elem, need: &[&str]) -> Result<String, String> {
    js(p, e, STATE_JS, &[json!(need)]).map(|v| str_of(&v))
}

fn quads(p: Page, session: &str, node: &Value) -> Value {
    (p.call)(
        session,
        "DOM.getContentQuads",
        json!({"backendNodeId": node}),
    )
    .unwrap_or_default()
}

/// Bring a node into view. When that moved it, wait until the new position is drawn: a click sent earlier would
/// land on what used to be at that point.
fn reveal(p: Page, session: &str, node: &Value) -> Result<(), String> {
    let before = quads(p, session, node);
    (p.call)(
        session,
        "DOM.scrollIntoViewIfNeeded",
        json!({"backendNodeId": node}),
    )?;
    if quads(p, session, node) != before {
        drawn(p, session);
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// Wait for two drawn frames, but not long: nothing is drawn in a tab that is out of view.
fn drawn(p: Page, session: &str) {
    let _ = (p.call)(
        session,
        "Runtime.evaluate",
        json!({"expression": "new Promise(r=>{requestAnimationFrame(()=>requestAnimationFrame(()=>r(true)));setTimeout(()=>r(false),150)})",
               "awaitPromise": true, "returnByValue": true}),
    );
}

/// Is any part of this frame inside its parent's window, all the way up? Asked from outside: scripts and timers in a
/// frame that is not drawn hardly run.
fn on_screen(p: Page, session: &str, all: &[Frame], depth: u32) -> Option<bool> {
    if session.is_empty() || depth > 8 {
        return Some(true);
    }
    let f = all.iter().find(|f| f.session == session)?;
    let owner = (p.call)(&f.parent, "DOM.getFrameOwner", json!({"frameId": f.id})).ok()?;
    let node = json!({"backendNodeId": owner["backendNodeId"]});
    let b = (p.call)(&f.parent, "DOM.getBoxModel", node).ok()?;
    let v = (p.call)(
        &f.parent,
        "Runtime.evaluate",
        json!({"expression": "[innerWidth,innerHeight]", "returnByValue": true}),
    )
    .ok()?;
    let (q, v) = (&b["model"]["content"], &v["result"]["value"]);
    let (x, y, x2, y2) = (
        q[0].as_f64()?,
        q[1].as_f64()?,
        q[4].as_f64()?,
        q[5].as_f64()?,
    );
    let seen = x2 > 1.0 && y2 > 1.0 && x < v[0].as_f64()? - 1.0 && y < v[1].as_f64()? - 1.0;
    Some(seen && on_screen(p, &f.parent, all, depth + 1)?)
}

/// Run an accessibility query in a session. In a cross-site frame that is out of view it would wait for ever, so the
/// frame is scrolled into view for the query and the page put back afterwards.
pub fn ax(p: Page, session: &str, method: &str, params: Value) -> Result<Value, String> {
    let all = if session.is_empty() {
        vec![]
    } else {
        frames(p)
    };
    match on_screen(p, session, &all, 0) {
        Some(true) => return (p.call)(session, method, params),
        Some(false) => {}
        None => return Err("the frame is not visible".into()),
    }
    let js = |x: &str| {
        (p.call)(
            "",
            "Runtime.evaluate",
            json!({"expression": x, "returnByValue": true}),
        )
    };
    let was = js("[scrollX,scrollY]")?["result"]["value"].clone();
    let r = offset(p, session, &all, true, 0).and_then(|_| (p.call)(session, method, params));
    if let (Some(x), Some(y)) = (was[0].as_f64(), was[1].as_f64()) {
        let _ = js(&format!(
            "scrollTo({{left:{x},top:{y},behavior:'instant'}})"
        ));
    }
    r
}

/// Offset of a frame's top left corner from the page's, in CSS px. `show` also scrolls the frame into view.
fn offset(
    p: Page,
    session: &str,
    all: &[Frame],
    show: bool,
    depth: u32,
) -> Result<(f64, f64), String> {
    if session.is_empty() || depth > 8 {
        return Ok((0.0, 0.0));
    }
    let f = all
        .iter()
        .find(|f| f.session == session)
        .ok_or("the frame is gone")?;
    let owner = (p.call)(&f.parent, "DOM.getFrameOwner", json!({"frameId": f.id}))?;
    let node = owner["backendNodeId"].clone();
    // The outer frames first: a frame that is not drawn cannot be scrolled reliably.
    let (x, y) = offset(p, &f.parent, all, show, depth + 1)?;
    if show {
        let _ = reveal(p, &f.parent, &node);
    }
    let b = (p.call)(&f.parent, "DOM.getBoxModel", json!({"backendNodeId": node}))?;
    let q = &b["model"]["content"];
    Ok((
        x + q[0].as_f64().unwrap_or(0.0),
        y + q[1].as_f64().unwrap_or(0.0),
    ))
}

/// First visible box of the element in its own frame's viewport: x, y, width, height.
fn rect(p: Page, e: &Elem) -> Result<[f64; 4], String> {
    let v = (p.call)(
        &e.session,
        "DOM.getContentQuads",
        json!({"backendNodeId": e.node}),
    )?;
    v["quads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| {
            let n: Vec<f64> = q.as_array()?.iter().filter_map(Value::as_f64).collect();
            if n.len() < 8 {
                return None;
            }
            let min = |i: usize| (0..4).map(|k| n[i + 2 * k]).fold(f64::MAX, f64::min);
            let max = |i: usize| (0..4).map(|k| n[i + 2 * k]).fold(f64::MIN, f64::max);
            Some([min(0), min(1), max(0) - min(0), max(1) - min(1)])
        })
        .find(|r| r[2] * r[3] >= 1.0)
        .ok_or_else(|| "not visible".into())
}

/// The element's box in page viewport coordinates, after scrolling it into view.
pub fn page_rect(p: Page, e: &Elem) -> Result<[f64; 4], String> {
    let (ox, oy) = show(p, e)?;
    let r = rect(p, e)?;
    Ok([r[0] + ox, r[1] + oy, r[2], r[3]])
}

/// Bring the element into view; returns its frame's offset. Measured last: showing the element may scroll outer frames.
fn show(p: Page, e: &Elem) -> Result<(f64, f64), String> {
    let all = frames_of(p, e);
    offset(p, &e.session, &all, true, 0)?;
    reveal(p, &e.session, &json!(e.node))?;
    offset(p, &e.session, &all, false, 0)
}

fn frames_of(p: Page, e: &Elem) -> Vec<Frame> {
    if e.session.is_empty() {
        vec![]
    } else {
        frames(p)
    }
}

/// Where to click: the middle of the visible part, in page coordinates. Err when something else is on top.
fn point(p: Page, e: &Elem, check_hit: bool) -> Result<(f64, f64), String> {
    let (ox, oy) = show(p, e).map_err(|x| if fatal(&x) { x } else { "not visible".into() })?;
    let r = rect(p, e)?;
    let v = (p.call)(
        &e.session,
        "Runtime.evaluate",
        json!({"expression": "[innerWidth,innerHeight,scrollX,scrollY]", "returnByValue": true}),
    )?;
    let v: Vec<f64> = v["result"]["value"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect();
    let mid = |from: f64, len: f64, size: Option<&f64>| {
        let (a, b) = match size.filter(|s| **s > 0.0) {
            Some(s) => (from.max(0.0), (from + len).min(*s)),
            None => (from, from + len),
        };
        (b > a).then_some((a + b) / 2.0)
    };
    let (Some(x), Some(y)) = (mid(r[0], r[2], v.first()), mid(r[1], r[3], v.get(1))) else {
        return Err("outside the visible page".into());
    };
    if check_hit {
        let at = json!({"x": (x + v.get(2).unwrap_or(&0.0)).round() as i64,
                        "y": (y + v.get(3).unwrap_or(&0.0)).round() as i64});
        let hit = (p.call)(&e.session, "DOM.getNodeForLocation", at).map_err(|x| {
            if fatal(&x) {
                x
            } else {
                "covered".into()
            }
        })?;
        let hit = Elem {
            node: hit["backendNodeId"].as_i64().unwrap_or(0),
            ..e.clone()
        };
        if hit.node != e.node {
            let o = object(p, &hit)?;
            let why = call_on(p, e, &hit_js(), json!([{"objectId": o}]), true)?;
            let why = str_of(&why["value"]);
            if !why.is_empty() {
                return Err(why);
            }
        }
    }
    Ok((x + ox, y + oy))
}

/// What an action asks of its element.
pub struct Need {
    pub checks: &'static [&'static str],
    /// Work out a point and make sure the element is what a click there reaches.
    pub point: bool,
}

pub const CLICK: Need = Need {
    checks: &["visible", "enabled", "stable"],
    point: true,
};
pub const HOVER: Need = Need {
    checks: &["visible", "stable"],
    point: true,
};
pub const FILL: Need = Need {
    checks: &["visible", "enabled", "editable"],
    point: false,
};
pub const SELECT: Need = Need {
    checks: &["visible", "enabled"],
    point: false,
};
pub const VISIBLE: Need = Need {
    checks: &["visible", "stable"],
    point: false,
};
pub const ATTACHED: Need = Need {
    checks: &[],
    point: false,
};

/// How long an action waits for its element unless told otherwise.
pub const WAIT: Duration = Duration::from_secs(5);

/// Ways to name an element that a person would also use, best first. Checked by `suggest`.
const NAMES_JS: &str = r#"function(){const e=this.nodeType===1?this:this.parentElement,out=[];const q=s=>JSON.stringify(s.replace(/\s+/g,' ').trim());
const a=n=>(e.getAttribute(n)||'').trim();const short=s=>{s=(s||'').replace(/\s+/g,' ').trim();return s&&s.length<=80?s:''};
const t=a('data-testid')||a('data-test-id')||a('data-test');if(t)out.push('testid='+q(t));
const lab=short([...(e.labels||[])].map(x=>x.textContent).join(' '))||short(a('aria-label'));if(lab&&e.matches('input,select,textarea'))out.push('label='+q(lab));
if(short(a('placeholder')))out.push('placeholder='+q(a('placeholder')));
if(e.id&&!/\d{3,}|:/.test(e.id))out.push('id='+q(e.id));
if(short(e.innerText))out.push('text='+q(e.innerText));
if(short(a('alt')))out.push('alt='+q(a('alt')));if(short(a('title')))out.push('title='+q(a('title')));
const path=[];for(let n=e;n&&n.nodeType===1&&path.length<12;n=n.parentElement){if(n.id&&n!==e){path.unshift('#'+CSS.escape(n.id));break}
const same=n.parentElement?[...n.parentElement.children].filter(c=>c.tagName===n.tagName):[n];path.unshift(n.tagName.toLowerCase()+(same.length>1?':nth-of-type('+(same.indexOf(n)+1)+')':''))}
out.push('css='+path.join(' > '));return out}"#;

/// The first name that means this element and nothing else.
pub fn suggest(p: Page, r: &str) -> Result<String, String> {
    let (e, _) = ready(p, r, &ATTACHED, false, WAIT)?;
    let mut names: Vec<String> = vec![];
    let tree = ax(
        p,
        &e.session,
        "Accessibility.queryAXTree",
        json!({"backendNodeId": e.node}),
    )
    .unwrap_or_default();
    let own = tree["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|n| n["backendDOMNodeId"] == e.node && n["ignored"] != true);
    if let Some(n) = own {
        let (role, name) = (str_of(&n["role"]["value"]), str_of(&n["name"]["value"]));
        let plain = !role.is_empty() && role.chars().all(|c| c.is_ascii_alphabetic());
        if plain && role != "generic" && !name.trim().is_empty() && name.len() <= 80 {
            names.push(format!("{role} {}", json!(name.trim())));
        }
    }
    let more = js(p, &e, NAMES_JS, &[])?;
    let more = more.as_array().into_iter().flatten().map(str_of);
    names.extend(more);
    // A test id is the most stable name.
    names.sort_by_key(|n| !n.starts_with("testid="));
    for n in &names {
        if matches!(find_all(p, n, false).as_deref(), Ok([one]) if *one == e) {
            return Ok(n.clone());
        }
    }
    Err(format!(
        "no single name fits {r}; use the ref, or one of these with ' >> nth=N': {}",
        names.join(" | ")
    ))
}

fn stale(r: &str) -> String {
    format!("ref {r} is stale, take a new snapshot (or use a locator such as button \"Save\")")
}

/// The one element `target` means. `Ok(Err(why))` = not there yet.
fn one(p: Page, target: &str, deep: bool) -> Result<Result<Elem, String>, String> {
    let mut all = match find_all(p, target, deep) {
        Ok(a) => a,
        Err(e) if fatal(&e) => return Err(e),
        Err(e) => return Ok(Err(e)), // the page is changing under us
    };
    match all.len() {
        0 if parse_ref(target).is_some() => Err(stale(target)),
        0 => Ok(Err("no element matches".into())),
        1 => Ok(Ok(all.remove(0))),
        n => {
            let list: Vec<String> = all
                .iter()
                .take(6)
                .enumerate()
                .map(|(i, e)| format!("nth={i}: {} [ref={}]", describe(p, e), e.name()))
                .collect();
            Err(format!(
                "{target} matches {n} elements; add ' >> nth=N' or be more specific:\n{}",
                list.join("\n")
            ))
        }
    }
}

/// Wait until `target` is one element that passes the checks. Returns it with its click point (0,0 without one).
pub fn ready(
    p: Page,
    target: &str,
    need: &Need,
    force: bool,
    wait: Duration,
) -> Result<(Elem, (f64, f64)), String> {
    let end = Instant::now() + wait;
    // About a tenth of the time so far, as in `poll`.
    let from = Instant::now();
    let pause = || (from.elapsed().as_millis() as u64 / 10).clamp(2, 200);
    let mut deep = false;
    loop {
        let why = match one(p, target, deep)? {
            Err(why) => why,
            Ok(e) => {
                let checks: &[&str] = if force { &[] } else { need.checks };
                let bad = if checks.is_empty() {
                    Ok(String::new())
                } else {
                    state(p, &e, checks)
                };
                match bad {
                    Ok(s) if s.is_empty() => {
                        if !need.point {
                            return Ok((e, (0.0, 0.0)));
                        }
                        match point(p, &e, !force) {
                            Ok(at) => return Ok((e, at)),
                            Err(x) => x,
                        }
                    }
                    Ok(s) => s,
                    Err(x) => x,
                }
            }
        };
        if fatal(&why) {
            return Err(why);
        }
        if why == "gone" && parse_ref(target).is_some() {
            return Err(stale(target)); // it does not come back
        }
        deep |= why == "not visible";
        if Instant::now() >= end {
            return Err(format!(
                "{target}: {why} (waited {:.0} s)",
                wait.as_secs_f64()
            ));
        }
        std::thread::sleep(Duration::from_millis(pause()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str, exact: bool) -> Text {
        Text {
            text: s.into(),
            exact,
        }
    }
    fn js_step(kind: &'static str, s: &str, exact: bool) -> Step {
        Step::Js {
            kind,
            text: t(s, exact),
        }
    }

    #[test]
    fn refs() {
        assert_eq!(parse_ref("e12"), Some((0, 12)));
        assert_eq!(parse_ref("f2e7"), Some((2, 7)));
        for bad in ["12", "e0", "ex", "f0e1", "fe1", "f1", "", "e-1"] {
            assert_eq!(parse_ref(bad), None, "{bad}");
        }
        assert_eq!(
            (make_ref(0, 5), make_ref(3, 5)),
            ("e5".into(), "f3e5".into())
        );
    }

    #[test]
    fn locators() {
        assert_eq!(
            parse("button \"Save\"").unwrap(),
            [Step::Role {
                role: "button".into(),
                name: Some(t("Save", true)),
                props: vec![]
            }]
        );
        assert_eq!(
            parse("role=checkbox[name=\"I [agree] >> ok\"i][checked]").unwrap(),
            [Step::Role {
                role: "checkbox".into(),
                name: Some(t("I [agree] >> ok", false)),
                props: vec![("checked".into(), "true".into())]
            }]
        );
        assert_eq!(
            parse("text=Sign in").unwrap(),
            [js_step("text", "Sign in", false)]
        );
        assert_eq!(
            parse("text=\"Sign in\"").unwrap(),
            [js_step("text", "Sign in", true)]
        );
        assert_eq!(
            parse("text=Don't stop >> nth=-1").unwrap()[1],
            Step::Nth(-1)
        );
        assert_eq!(parse("#a[data-x='1 >> 2']").unwrap().len(), 1);
        assert_eq!(
            parse("frame=#pay >> css=.card >> label=Email >> first").unwrap(),
            [
                Step::Frame("#pay".into()),
                js_step("css", ".card", true),
                js_step("label", "Email", false),
                Step::Nth(0)
            ]
        );
        for bad in [
            "Save",
            "",
            "nth=1",
            "frame=#a",
            "role=",
            "role=button[bogus=1]",
            "text=",
            "e0",
            "text=a >> nth=x",
            "foo bar",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn text_matching() {
        assert!(t("sign in", false).matches("  Sign\n in now"));
        assert!(!t("sign in", true).matches("Sign in"));
        assert!(t("Sign  in", true).matches("Sign in"));
    }
}
