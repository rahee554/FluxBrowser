//! Ready-made jobs an agent can run in one call, and the agent's own saved ones (docs/MCP.md "Scripts").
use crate::{b64_len, cmd, data_root, do_steps, eval, flow, run_steps, s, truncate, untrusted};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

type Out = Result<Vec<Value>, String>;

/// Name, what it does, arguments (`?` = optional).
const BUILT_IN: [(&str, &str, &str); 11] = [
    ("log_in", "Fill in the sign-in form and send it. Works for forms on one page and on two", "user, password, url?"),
    ("search", "Use the page's own search box", "text"),
    ("fill", "Fill a form by its labels: {\"Email\":\"a@b.c\",\"I agree\":true}", "values, submit?"),
    ("cookie_banner", "Answer a cookie banner: reject (default) or accept", "choice?"),
    ("article", "Title, author, date and text of the main article", ""),
    ("table", "A table as rows. index 0 is the first table on the page", "index?"),
    ("links", "Links of the page, optionally only those that contain a text", "contains?"),
    ("forms", "Every form field: label, type, name, whether it is required", ""),
    ("scroll_to_end", "Scroll until nothing more loads (at most 20 s)", ""),
    ("check_page", "Look for problems: console errors, broken pictures, missing labels and titles, sideways scrolling", ""),
    ("screens", "Pictures of the page at several screen sizes, then back to normal. Default: phone, tablet, laptop, wide", "sizes?: [\"390x844\"]"),
];

const USER: &str = "css=input[autocomplete~=username],input[type=email],input[name*=user i],input[name*=login i],input[name*=email i],input[id*=user i],input[id*=email i] >> first";
const PASSWORD: &str = "css=input[type=password] >> first";
const PASSWORD_SHOWN: &str = "[...document.querySelectorAll('input[type=password]')].some(e=>e.checkVisibility({visibilityProperty:true}))";
const SEARCH: &str = "css=input[type=search],[role=searchbox],input[name=q],textarea[name=q],input[name=search],input[name=query],input[aria-label*=search i],input[placeholder*=search i] >> first";

const BANNER: &str = r#"(()=>{const want=WANT;
const yes=/^(accept|allow|agree|i agree|ok|got it|akzeptieren|alle akzeptieren|accepter|tout accepter|aceptar|accetta)( (all|cookies|all cookies|everything|and close|& close))?$/i;
const no=/^(reject|decline|deny|refuse|disagree|ablehnen|alle ablehnen|refuser|tout refuser|rechazar|rifiuta)( (all|cookies|all cookies|optional cookies|non-essential( cookies)?))?$|^(only |use |accept |allow )?(strictly )?(necessary|essential|required)( cookies)?( only)?$|^continue without (accepting|agreeing)$/i;
const all=[];const walk=r=>{for(const e of r.querySelectorAll('*')){if(e.shadowRoot)walk(e.shadowRoot);if(e.matches('button,[role=button],a,input[type=button],input[type=submit]'))all.push(e)}};walk(document);
const hit=all.find(e=>e.checkVisibility()&&(want==='accept'?yes:no).test((e.innerText||e.value||e.getAttribute('aria-label')||'').replace(/\s+/g,' ').trim()));
if(!hit)return 'no cookie banner with that choice was found';const t=(hit.innerText||hit.value||'').trim();hit.click();return 'pressed "'+t.slice(0,60)+'"'})()"#;

const ARTICLE: &str = r#"(()=>{const m=(...n)=>{for(const x of n){const e=document.querySelector('meta[property="'+x+'"],meta[name="'+x+'"]');if(e&&e.content)return e.content}return ''};
const c=[...document.querySelectorAll('article,main,[role=main]')].sort((a,b)=>b.innerText.length-a.innerText.length)[0]||document.body;
const h=document.querySelector('article h1,main h1,h1');const time=document.querySelector('time[datetime]');
return {title:h?h.innerText:document.title,author:m('author','article:author'),date:m('article:published_time','date')||(time?time.dateTime:''),text:c.innerText.replace(/\n{3,}/g,'\n\n').trim()}})()"#;

const TABLE: &str = r#"(()=>{const all=[...document.querySelectorAll('table,[role=table],[role=grid]')].filter(t=>t.checkVisibility());const t=all[INDEX];
if(!t)return {error:'the page has '+all.length+' table(s)'};
const rows=[...t.querySelectorAll('tr,[role=row]')].map(r=>[...r.querySelectorAll('th,td,[role=cell],[role=gridcell],[role=columnheader],[role=rowheader]')].map(c=>c.innerText.replace(/\s+/g,' ').trim()));
return {tables:all.length,rows:rows.filter(r=>r.length)}})()"#;

const LINKS: &str = r#"(()=>{const w=WANT.toLowerCase(),seen=new Set();return [...document.links].filter(a=>/^(https?|mailto|tel):/.test(a.protocol)).map(a=>({text:(a.innerText||a.getAttribute('aria-label')||a.title||'').replace(/\s+/g,' ').trim().slice(0,120),url:a.href}))
.filter(l=>(l.text+' '+l.url).toLowerCase().includes(w)&&!seen.has(l.url+l.text)&&seen.add(l.url+l.text)).slice(0,300)})()"#;

const FORMS: &str = r#"(()=>[...document.querySelectorAll('input:not([type=hidden]),select,textarea,[contenteditable=true]')].filter(e=>e.checkVisibility()).slice(0,200).map(e=>{
const o={label:([...(e.labels||[])].map(l=>l.innerText).join(' ')||e.getAttribute('aria-label')||e.placeholder||'').replace(/\s+/g,' ').trim().slice(0,100),type:e.tagName==='SELECT'?'select':e.tagName==='TEXTAREA'?'textarea':e.type||'text',name:e.name||e.id||''};
if(e.required)o.required=true;if(e.disabled)o.disabled=true;if(e.tagName==='SELECT')o.options=[...e.options].slice(0,20).map(x=>x.label);return o}))()"#;

const TO_END: &str = r#"(async()=>{const end=Date.now()+20000,d=document.scrollingElement||document.documentElement;let last=-1,still=0,n=0;
while(Date.now()<end&&still<4){d.scrollTo({top:d.scrollHeight,behavior:'instant'});await new Promise(r=>setTimeout(r,350));if(d.scrollHeight===last)still++;else{still=0;n++;last=d.scrollHeight}}
return (still<4?'still loading after 20 s':'reached the end')+', page is '+d.scrollHeight+' px high'})()"#;

const CHECK: &str = r#"(()=>{const out=[],q=s=>[...document.querySelectorAll(s)],name=e=>e.tagName.toLowerCase()+(e.id?'#'+e.id:'')+(e.name?'[name='+e.name+']':'');
const add=(what,l)=>{if(l.length)out.push(what+': '+l.length+' ('+l.slice(0,5).join(', ')+')')};
if(!document.title.trim())out.push('the page has no title');if(!document.documentElement.lang)out.push('the page does not say its language');
if(!document.querySelector('meta[name=viewport]'))out.push('no viewport meta tag: phones show the desktop layout');
if(q('h1').length!==1)out.push('h1 headings: '+q('h1').length+' (one is usual)');
add('broken pictures',q('img').filter(i=>i.complete&&!i.naturalWidth&&i.currentSrc).map(i=>i.currentSrc.slice(-60)));
add('pictures without alt text',q('img:not([alt])').map(i=>(i.currentSrc||'img').slice(-60)));
add('fields without a label',q('input:not([type=hidden]):not([type=submit]):not([type=button]),select,textarea').filter(e=>!(e.labels||[]).length&&!e.getAttribute('aria-label')&&!e.getAttribute('aria-labelledby')&&!e.title).map(name));
add('buttons without a name',q('button,[role=button]').filter(e=>!e.innerText.trim()&&!e.getAttribute('aria-label')&&!e.getAttribute('aria-labelledby')&&!e.title&&!e.querySelector('img[alt]:not([alt=""]),svg title')).map(name));
const ids=q('[id]').map(e=>e.id);add('ids used twice',[...new Set(ids.filter((x,i)=>ids.indexOf(x)!==i))]);
const w=document.documentElement;if(w.scrollWidth>w.clientWidth+1)out.push('the page scrolls sideways: '+w.scrollWidth+' px in a '+w.clientWidth+' px window');
return out})()"#;

fn text(t: impl Into<String>) -> Out {
    Ok(vec![json!({"type":"text","text":t.into()})])
}

/// `390x844` or `390x844@3`: width, height, pixel ratio.
fn size(s: &str) -> Result<(u64, u64, f64), String> {
    let bad = || format!("'{s}' is not a size such as 390x844 or 390x844@3");
    let (wh, dpr) = s.split_once('@').unwrap_or((s, "1"));
    let (w, h) = wh.split_once('x').ok_or_else(bad)?;
    match (w.trim().parse(), h.trim().parse(), dpr.trim().parse()) {
        (Ok(w), Ok(h), Ok(d)) => Ok((w, h, d)),
        _ => Err(bad()),
    }
}

fn screens(tab: &str, a: &Value) -> Out {
    let asked: Vec<&str> = match a["sizes"].as_array() {
        Some(v) => v.iter().filter_map(Value::as_str).collect(),
        None => vec!["390x844", "820x1180", "1366x768", "1920x1080"],
    };
    if asked.is_empty() || asked.len() > 8 {
        return Err("pass 1-8 sizes".into());
    }
    let sizes = asked
        .iter()
        .map(|x| size(x))
        .collect::<Result<Vec<_>, _>>()?;
    let tabs = crate::state()?["tabs"].clone();
    let was = tabs
        .as_array()
        .and_then(|t| t.iter().find(|t| t["id"] == tab))
        .map_or(Value::Null, |t| t["emulation"].clone());
    let set = |e: Value| cmd("set_emulation", json!({"ids":[tab],"emulation":e})).map(|_| ());
    let mut out = vec![];
    let r = sizes.iter().zip(&asked).try_for_each(|(&(w, h, d), name)| {
        set(json!({"width":w,"height":h,"device_scale_factor":d,"mobile":w < 900}))?;
        // Let the layout settle: two drawn frames.
        eval(tab, "new Promise(r=>{requestAnimationFrame(()=>requestAnimationFrame(()=>r(1)));setTimeout(()=>r(0),400)})")?;
        let v = cmd("capture", json!({"id":tab,"jpeg":70,"save":true}))?;
        out.push(json!({"type":"text","text":format!("{name}{}", v["path"].as_str().map_or(String::new(), |p| format!(" saved: {p}")))}));
        out.push(json!({"type":"image","data":v["data"],"mimeType":"image/jpeg"}));
        Ok(())
    });
    let back = set(match &was {
        Value::Null => Value::Null,
        e => {
            json!({"width":e["width"],"height":e["height"],"device_scale_factor":e["device_scale_factor"],"mobile":e["mobile"],"user_agent":e["user_agent"]})
        }
    });
    r.and(back).map(|()| out)
}

fn log_in(tab: &str, a: &Value) -> Out {
    let (user, password) = (s(a, "user")?, s(a, "password")?);
    if let Some(u) = a["url"].as_str() {
        cmd("navigate", json!({"id":tab,"url":u}))?;
        flow("wait_load", json!({"id":tab}))?;
    }
    let fill = |r: &str, t: &str, submit: bool| {
        flow(
            "fill_form",
            json!({"id":tab,"fields":[{"ref":r,"text":t}],"submit":submit}),
        )
    };
    let two = eval(tab, PASSWORD_SHOWN)? != true;
    fill(USER, user, two).map_err(|e| format!("the field for the user name: {e}"))?;
    fill(PASSWORD, password, true).map_err(|e| format!("the password field: {e}"))?;
    let _ = flow("wait_load", json!({"id":tab,"quick":true}));
    let still = eval(tab, PASSWORD_SHOWN).is_ok_and(|v| v == true);
    text(if still {
        "sent, but a password field is still showing: the site may have refused it. Take a snapshot"
    } else {
        "signed in, or on to the next step: check with a snapshot"
    })
}

fn check_page(tab: &str) -> Out {
    let mut l: Vec<String> = eval(tab, CHECK)?
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(String::from))
        .collect();
    let logs = cmd("console_logs", json!({"id":tab,"level":"error"}))?;
    let errors: Vec<&str> = logs["logs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect();
    if !errors.is_empty() {
        l.push(format!("console errors: {}", errors.len()));
        l.extend(errors.iter().take(5).map(|e| format!("  {e}")));
    }
    text(if l.is_empty() {
        "no problems found".into()
    } else {
        untrusted(truncate(l.join("\n")))
    })
}

fn built_in(name: &str, tab: &str, a: &Value) -> Option<Out> {
    let page = |js: &str| -> Out {
        let v = eval(tab, js)?;
        match v["error"].as_str() {
            Some(e) => Err(e.into()),
            None => text(untrusted(truncate(match v.as_str() {
                Some(t) => t.into(),
                None => v.to_string(),
            }))),
        }
    };
    let steps = |v: Value| run_steps(&json!({"tab_id":tab,"steps":v}));
    Some(match name {
        "log_in" => log_in(tab, a),
        "search" => s(a, "text").and_then(|t| {
            steps(json!([{"tool":"fill_form","args":{"fields":[{"ref":SEARCH,"text":t}],"submit":true}}]))
        }),
        "fill" => {
            let fields: Vec<Value> = a["values"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| {
                    let r = format!("label={}", json!(k));
                    match v {
                        Value::Bool(b) => json!({"ref":r,"checked":b}),
                        v => json!({"ref":r,"text":v.as_str().map_or(v.to_string(), String::from)}),
                    }
                })
                .collect();
            if fields.is_empty() {
                return Some(Err("pass values: {\"Label\":\"text\"}".into()));
            }
            steps(json!([{"tool":"fill_form","args":{"fields":fields,"submit":a["submit"] == true}}]))
        }
        "cookie_banner" => match a["choice"].as_str().unwrap_or("reject") {
            c @ ("accept" | "reject") => page(&BANNER.replace("WANT", &json!(c).to_string())),
            _ => Err("choice must be reject or accept".into()),
        },
        "article" => page(ARTICLE),
        "table" => page(&TABLE.replace("INDEX", &a["index"].as_u64().unwrap_or(0).to_string())),
        "links" => page(&LINKS.replace("WANT", &json!(a["contains"].as_str().unwrap_or("")).to_string())),
        "forms" => page(FORMS),
        "scroll_to_end" => page(TO_END),
        "check_page" => check_page(tab),
        "screens" => screens(tab, a),
        _ => return None,
    })
}

// ---------- the agent's own ----------

fn file(name: &str) -> Result<PathBuf, String> {
    let ok = (1..=40).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c));
    if !ok {
        return Err("a script name has 1-40 characters: a-z, 0-9, _ and -".into());
    }
    Ok(data_root().join("scripts").join(format!("{name}.json")))
}

fn load(name: &str) -> Result<Value, String> {
    let t = std::fs::read_to_string(file(name)?)
        .map_err(|_| format!("there is no script '{name}'; script list shows them all"))?;
    serde_json::from_str(&t).map_err(|e| format!("the script file is damaged: {e}"))
}

pub fn save(name: &str, about: &str, steps: &Value) -> Result<String, String> {
    if BUILT_IN.iter().any(|b| b.0 == name) {
        return Err(format!(
            "'{name}' is a built-in script; choose another name"
        ));
    }
    crate::check_steps(steps, MAX_SHOTS)?;
    let f = file(name)?;
    let body = json!({"about":about,"steps":steps});
    std::fs::create_dir_all(f.parent().unwrap_or(&f))
        .and_then(|()| std::fs::write(&f, serde_json::to_string_pretty(&body).unwrap()))
        .map_err(|e| format!("could not save the script: {e}"))?;
    let need = holes(steps);
    Ok(format!(
        "saved as '{name}'{}",
        if need.is_empty() {
            String::new()
        } else {
            format!("; it needs args: {}", need.join(", "))
        }
    ))
}

/// Names in `{{name}}` anywhere in the steps.
fn holes(v: &Value) -> Vec<String> {
    let t = v.to_string();
    let mut out: Vec<String> = t
        .split("{{")
        .skip(1)
        .filter_map(|p| p.split_once("}}").map(|x| x.0.trim().to_string()))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Put the arguments in place of `{{name}}`. A value that is only that keeps its type.
fn put(v: &Value, a: &Map<String, Value>) -> Value {
    match v {
        Value::String(t) => {
            let whole = t.strip_prefix("{{").and_then(|x| x.strip_suffix("}}"));
            if let Some(x) = whole.and_then(|k| a.get(k.trim())) {
                return x.clone();
            }
            // In one pass: an argument that itself contains {{...}} is text.
            let mut out = String::new();
            let mut rest = t.as_str();
            while let Some((before, after)) = rest.split_once("{{") {
                out += before;
                let Some((k, tail)) = after.split_once("}}") else {
                    out += "{{";
                    rest = after;
                    continue;
                };
                match a.get(k.trim()) {
                    Some(Value::String(x)) => out += x,
                    Some(x) => out += &x.to_string(),
                    None => out += &format!("{{{{{k}}}}}"),
                }
                rest = tail;
            }
            Value::String(out + rest)
        }
        Value::Array(l) => l.iter().map(|x| put(x, a)).collect(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), put(x, a))).collect()),
        v => v.clone(),
    }
}

fn list() -> String {
    let mut out = String::from("Built in:\n");
    for (n, about, args) in BUILT_IN {
        out += &format!("- {n}({args}): {about}\n");
    }
    let mut own: Vec<String> = std::fs::read_dir(data_root().join("scripts"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            f.file_name()
                .to_str()?
                .strip_suffix(".json")
                .map(String::from)
        })
        .collect();
    own.sort();
    if !own.is_empty() {
        out += "Saved:\n";
    }
    for n in own {
        let v = load(&n).unwrap_or_default();
        out += &format!(
            "- {n}({}): {}\n",
            holes(&v["steps"]).join(", "),
            v["about"].as_str().unwrap_or("")
        );
    }
    out
}

pub fn call(a: &Value) -> Out {
    let none = json!({});
    let args = if a["args"].is_object() {
        &a["args"]
    } else {
        &none
    };
    match s(a, "action")? {
        // Recorded locators and names come from pages.
        "list" => text(untrusted(list())),
        "show" => match s(a, "name")? {
            n if BUILT_IN.iter().any(|b| b.0 == n) => {
                text("built in; script list shows its arguments")
            }
            n => text(untrusted(serde_json::to_string_pretty(&load(n)?).unwrap())),
        },
        "save" => text(save(
            s(a, "name")?,
            a["about"].as_str().unwrap_or(""),
            &a["steps"],
        )?),
        "delete" => {
            std::fs::remove_file(file(s(a, "name")?)?)
                .map_err(|_| "there is no saved script with that name")?;
            text("deleted")
        }
        "run" => {
            let (name, tab) = (s(a, "name")?, s(a, "tab_id")?);
            if let Some(r) = built_in(name, tab, args) {
                return r;
            }
            let own = load(name)?;
            let map = args.as_object().cloned().unwrap_or_default();
            let missing: Vec<String> = holes(&own["steps"])
                .into_iter()
                .filter(|h| !map.contains_key(h))
                .collect();
            if !missing.is_empty() {
                return Err(format!("the script needs args: {}", missing.join(", ")));
            }
            // A value pasted into code would be run as code.
            let pasted = own["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|s| s["tool"] == "eval_js" && !holes(&s["args"]["script"]).is_empty());
            if pasted {
                return Err("an eval_js script takes no {{name}}: pass the value as \"args\":\"{{name}}\" and read `args`".into());
            }
            let steps = put(&own["steps"], &map);
            do_steps(
                &json!({ "tab_id": tab }),
                crate::check_steps(&steps, MAX_SHOTS)?,
            )
        }
        x => Err(format!(
            "unknown action '{x}' (list, show, run, save, delete)"
        )),
    }
}

// ---------- recording ----------

const MAX_SHOTS: usize = 200;
/// Most picture data one recording holds.
const MAX_BYTES: usize = 60 << 20;

struct Shot {
    title: String,
    ms: u128,
    error: Option<String>,
    picture: String,
}

struct Rec {
    tab: String,
    shots: Vec<Shot>,
    steps: Vec<Value>,
    bytes: usize,
}

static REC: std::sync::Mutex<Option<Rec>> = std::sync::Mutex::new(None);

fn rec() -> std::sync::MutexGuard<'static, Option<Rec>> {
    REC.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn recording(tab: &Value) -> bool {
    rec()
        .as_ref()
        .is_some_and(|r| *tab == r.tab.as_str() && r.shots.len() < MAX_SHOTS && r.bytes < MAX_BYTES)
}

/// Does the name of a field say that its content is secret? Whole words only: "Shipping" has no pin.
fn secret_name(r: &str) -> bool {
    let words = [
        "pass", "password", "passwort", "passwd", "passcode", "pwd", "secret", "token", "otp",
        "pin", "cvc", "cvv",
    ];
    r.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| words.contains(&w) || w.contains("password"))
}

const SECRET: &str = r#"e=>{if(!e||/^I?FRAME$/.test(e.tagName))return true;while(e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;
if(!e.matches('input,textarea,select'))e=e.control||e.querySelector('input,textarea,select')||e;
return e.type==='password'||/password|one-time-code|^cc-/.test(e.autocomplete||'')||getComputedStyle(e).webkitTextSecurity!=='none'}"#;

/// Is this field (or without `r` the focused one) for a secret? Asked of the page; no clear answer counts as yes.
fn secret_field(tab: &Value, r: Option<&str>) -> bool {
    let v = match r {
        Some(r) => {
            cmd("eval_on", json!({"id":tab,"ref":r,"script":SECRET})).map(|v| v["result"].clone())
        }
        None => tab
            .as_str()
            .ok_or_else(String::new)
            .and_then(|t| eval(t, &format!("({SECRET})(document.activeElement)"))),
    };
    r.is_some_and(secret_name) || v.map_or(true, |v| v != false)
}

/// A snapshot ref (`e12`, `f2e7`): it dies with the page.
fn is_ref(r: &str) -> bool {
    let t = r
        .strip_prefix('f')
        .map_or(r, |t| t.trim_start_matches(|c: char| c.is_ascii_digit()));
    t.strip_prefix('e')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

/// The step as it can be run again: names instead of refs, and no secrets.
pub fn replayable(tool: &str, a: &Value) -> Value {
    let tab = &a["tab_id"];
    let name =
        |r: &str| flow("locator", json!({"id":tab,"ref":r})).unwrap_or_else(|_| r.to_string());
    redo(tool, a, &name, &|r| secret_field(tab, r))
}

fn redo(
    tool: &str,
    a: &Value,
    name: &dyn Fn(&str) -> String,
    hidden: &dyn Fn(Option<&str>) -> bool,
) -> Value {
    let mut b = a.clone();
    let Some(o) = b.as_object_mut() else {
        return json!({"tool":tool,"args":{}});
    };
    o.remove("tab_id");
    o.remove("snapshot");
    let types = o.contains_key("text") && tool == "type";
    let key = tool == "press_key"
        && o.get("key")
            .and_then(Value::as_str)
            .is_some_and(|k| k.chars().count() == 1);
    if (types || key) && hidden(o.get("ref").and_then(Value::as_str)) {
        o.insert(
            if key { "key" } else { "text" }.into(),
            json!("{{password}}"),
        );
    }
    for f in o
        .get_mut("fields")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if f["text"].is_string() && hidden(f["ref"].as_str()) {
            f["text"] = json!("{{password}}");
        }
        if let Some(r) = f["ref"].as_str().filter(|r| is_ref(r)) {
            f["ref"] = json!(name(r));
        }
    }
    for k in ["ref", "from_ref", "to_ref"] {
        if let Some(r) = o
            .get(k)
            .and_then(Value::as_str)
            .filter(|r| is_ref(r))
            .map(name)
        {
            o.insert(k.into(), json!(r));
        }
    }
    json!({"tool":tool,"args":b})
}

/// Remember a finished step with a picture of the page after it.
pub fn note(step: Value, ms: u128, error: Option<String>) {
    let tab = match rec().as_ref() {
        Some(r) => r.tab.clone(),
        None => return,
    };
    let _ = flow(
        "wait_load",
        json!({"id":tab,"timeout_ms":3000,"quick":true}),
    );
    let picture = cmd("capture", json!({"id":tab,"jpeg":55}))
        .ok()
        .and_then(|v| v["data"].as_str().map(String::from))
        .unwrap_or_default();
    if let Some(r) = rec().as_mut() {
        r.bytes += b64_len(&picture);
        r.shots.push(Shot {
            title: format!("{} {}", step["tool"].as_str().unwrap_or(""), step["args"]),
            ms,
            picture,
            error: error.clone(),
        });
        if error.is_none() {
            r.steps.push(step);
        }
    }
}

fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn html(r: &Rec) -> String {
    let mut list = String::new();
    for (i, x) in r.shots.iter().enumerate() {
        let title: String = x.title.chars().take(300).collect();
        list += &format!(
            "<li{}><button data-i=\"{i}\"><b>{}</b> {}<small>{} ms{}</small></button><img hidden alt=\"The page after step {}\" src=\"data:image/jpeg;base64,{}\"></li>\n",
            if x.error.is_some() { " class=bad" } else { "" },
            i + 1,
            esc(&title),
            x.ms,
            x.error.as_ref().map_or(String::new(), |e| format!(": {}", esc(e))),
            i + 1,
            x.picture
        );
    }
    include_str!("recording.html").replace("<!--STEPS-->", &list)
}

pub fn record(a: &Value) -> Out {
    match s(a, "action")? {
        "start" => {
            let tab = s(a, "tab_id")?;
            if cmd("page_info", json!({"id":tab}))?["result"]["private"] == true {
                return Err("private tabs are not recorded".into());
            }
            *rec() = Some(Rec {
                tab: tab.into(),
                shots: vec![],
                steps: vec![],
                bytes: 0,
            });
            text("recording: clicks, typing and the other page actions in this tab are kept with a picture, until record stop")
        }
        "stop" => {
            let r = rec().take().ok_or("nothing is being recorded")?;
            if r.shots.is_empty() {
                return text("nothing happened in the tab, so nothing was saved");
            }
            let dir = data_root().join("exports");
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis());
            let f = dir.join(format!("recording-{ms}.html"));
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(&f, html(&r)))
                .map_err(|e| format!("could not save the recording: {e}"))?;
            let mut t = format!("{} steps, saved: {}", r.shots.len(), f.display());
            if let Some(n) = a["save_as"].as_str() {
                t += &format!(
                    "\nscript: {}",
                    save(n, "Recorded", &json!(r.steps)).unwrap_or_else(|e| e)
                );
            }
            text(t)
        }
        x => Err(format!("unknown action '{x}' (start, stop)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_go_into_the_steps() {
        let a = json!({"n":3,"who":"Ann {{n}}","on":true});
        let v = json!([{"tool":"click","args":{"ref":"{{who}}!","x":"{{n}}","checked":"{{on}}","t":"a {{n}} {{gone}} {{"}}]);
        assert_eq!(holes(&json!(["{{b}} {{ a }}", {"x":"{{b}}"}])), ["a", "b"]);
        let r = put(&v, a.as_object().unwrap());
        // An argument is text, also when it looks like a placeholder; a lone one keeps its type.
        assert_eq!(
            r[0]["args"],
            json!({"ref":"Ann {{n}}!","x":3,"checked":true,"t":"a 3 {{gone}} {{"})
        );
    }

    #[test]
    fn names_and_sizes() {
        for bad in ["", "../x", "A", "a b", "a.b", &"x".repeat(41)] {
            assert!(file(bad).is_err(), "{bad}");
        }
        assert!(file("sign-in_2").is_ok());
        assert_eq!(size("390x844@3"), Ok((390, 844, 3.0)));
        assert!(size("390").is_err() && size("axb").is_err());
        assert!(save("log_in", "", &json!([]))
            .unwrap_err()
            .contains("built-in"));
    }

    #[test]
    fn recordings_hold_no_secrets_and_no_markup() {
        let name = |r: &str| format!("testid={r}");
        let run = |t, a: Value, hidden: bool| redo(t, &a, &name, &|_| hidden)["args"].clone();
        assert_eq!(
            run(
                "type",
                json!({"tab_id":"t","ref":"e12","text":"hunter2","snapshot":true}),
                true
            ),
            json!({"ref":"testid=e12","text":"{{password}}"})
        );
        // Into the focused element, and key by key.
        assert_eq!(
            run("type", json!({"text":"hunter2"}), true)["text"],
            "{{password}}"
        );
        assert_eq!(
            run("press_key", json!({"key":"h"}), true)["key"],
            "{{password}}"
        );
        assert_eq!(
            run("press_key", json!({"key":"Enter"}), true)["key"],
            "Enter"
        );
        let f = json!({"fields":[{"ref":"f2e7","text":"x"},{"ref":"#a","checked":true}]});
        assert_eq!(
            run("fill_form", f.clone(), false)["fields"][0],
            json!({"ref":"testid=f2e7","text":"x"})
        );
        assert_eq!(
            run("fill_form", f, true)["fields"][0]["text"],
            "{{password}}"
        );
        for n in [
            "label=Password",
            "#pwd",
            "css=[name=user-pin]",
            "userpassword",
        ] {
            assert!(secret_name(n), "{n}");
        }
        for n in ["Shipping address", "opinion", "discard", "Business card"] {
            assert!(!secret_name(n), "{n}");
        }
        assert!(
            is_ref("e1") && is_ref("f2e7") && !is_ref("e") && !is_ref("email") && !is_ref("fee1")
        );
        let r = Rec {
            tab: "t".into(),
            shots: vec![Shot {
                title: "<script>".into(),
                ms: 1,
                error: Some("<b>".into()),
                picture: "AA".into(),
            }],
            steps: vec![],
            bytes: 0,
        };
        let h = html(&r);
        assert!(h.contains("&lt;script&gt;") && h.contains("&lt;b&gt;") && !h.contains("<b>:"));
    }
}
