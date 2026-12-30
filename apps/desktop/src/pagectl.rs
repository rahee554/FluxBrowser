//! Playwright-style page control over CDP for agents (docs/MCP.md): snapshot with refs, locators, actions that
//! wait until the element is usable, assertions. Flows run on the automation thread through `Page` (one round
//! trip to the UI thread per CDP call), so they are testable with a fake.
#[path = "pagectl/keys.rs"]
mod keys;
#[path = "pagectl/locate.rs"]
pub mod locate;

use locate::{ready, Elem, Need, WAIT};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// (frame session, "" = the page itself; CDP method; params) -> result.
pub type Call<'a> = &'a dyn Fn(&str, &str, Value) -> Result<Value, String>;
/// What the browser knows about the tab: `{frames, drag, dialog, loading, booting, url, title}`.
pub type Info<'a> = &'a dyn Fn() -> Result<Value, String>;

#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub call: Call<'a>,
    pub info: Info<'a>,
    /// The load that was asked for has begun, or is over already.
    pub began: bool,
}

const SNAPSHOT_MAX: usize = 16_000;
/// Roles that only add noise; their children are still walked.
const SKIP: [&str; 7] = [
    "generic",
    "none",
    "presentation",
    "InlineTextBox",
    "LineBreak",
    "paragraph",
    "Section",
];
/// Roles kept by `interactive: true`.
const INTERACTIVE: [&str; 22] = [
    "button",
    "link",
    "textbox",
    "searchbox",
    "combobox",
    "listbox",
    "option",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "spinbutton",
    "tab",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "treeitem",
    "gridcell",
    "heading",
    "dialog",
    "alert",
    "Iframe",
];
const FRAMES_MAX: u32 = 20;

/// A `timeout_ms` argument as a duration (default `WAIT`, at most a minute).
fn wait_of(ms: Option<u64>) -> Duration {
    ms.map_or(WAIT, |m| Duration::from_millis(m.min(60_000)))
}

// ---------- snapshot ----------

fn text(v: &Value) -> String {
    let s = v["value"].as_str().map_or_else(
        || {
            if v["value"].is_null() {
                String::new()
            } else {
                v["value"].to_string()
            }
        },
        String::from,
    );
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 120 {
        format!("{}...", s.chars().take(120).collect::<String>())
    } else {
        s
    }
}

struct Snap<'a> {
    page: Page<'a>,
    max: usize,
    out: String,
    interactive: bool,
    frames_left: u32,
}

impl Snap<'_> {
    fn full(&self) -> bool {
        self.out.len() > self.max
    }

    /// The accessibility tree of `doc`'s session (of one same-process frame when `frame_id` is given).
    fn tree(&mut self, doc: &Elem, frame_id: Option<&str>, depth: usize) -> Result<(), String> {
        let params = frame_id.map_or(json!({}), |f| json!({"frameId": f}));
        let ax = locate::ax(
            self.page,
            &doc.session,
            "Accessibility.getFullAXTree",
            params,
        )?;
        let nodes = ax["nodes"].as_array().cloned().unwrap_or_default();
        self.nodes(&nodes, doc, None, depth);
        Ok(())
    }

    /// Print from the root, or from the node of `from`. False = `from` is not in the tree.
    fn nodes(&mut self, nodes: &[Value], doc: &Elem, from: Option<i64>, depth: usize) -> bool {
        let map: HashMap<&str, &Value> = nodes
            .iter()
            .filter_map(|n| Some((n["nodeId"].as_str()?, n)))
            .collect();
        let start = nodes.iter().find(|n| match from {
            Some(id) => n["backendDOMNodeId"] == id,
            None => n.get("parentId").is_none(),
        });
        if let Some(n) = start {
            self.walk(&map, n, doc, depth, "");
        }
        start.is_some()
    }

    fn walk(
        &mut self,
        map: &HashMap<&str, &Value>,
        n: &Value,
        doc: &Elem,
        depth: usize,
        parent_name: &str,
    ) {
        if self.full() || depth > 40 {
            return;
        }
        let role = n["role"]["value"].as_str().unwrap_or("");
        let name = text(&n["name"]);
        let node = n["backendDOMNodeId"].as_i64();
        let mut printed = false;
        let wanted = !self.interactive || INTERACTIVE.contains(&role) || role == "RootWebArea";
        if !n["ignored"].as_bool().unwrap_or(false) && !SKIP.contains(&role) && wanted {
            let pad = "  ".repeat(depth);
            if role == "StaticText" {
                if !name.is_empty() && name != parent_name {
                    self.out.push_str(&format!("{pad}- text \"{name}\"\n"));
                    printed = true;
                }
            } else {
                let mut line = format!("{pad}- {role}");
                if !name.is_empty() {
                    line += &format!(" \"{name}\"");
                }
                if let Some(id) = node {
                    line += &format!(" [ref={}]", locate::make_ref(doc.frame, id));
                }
                let val = text(&n["value"]);
                if !val.is_empty() {
                    line += &format!(" value=\"{val}\"");
                }
                for p in n["properties"].as_array().into_iter().flatten() {
                    let (k, v) = (p["name"].as_str().unwrap_or(""), &p["value"]["value"]);
                    match (k, v) {
                        (
                            "focused" | "disabled" | "selected" | "expanded" | "required",
                            Value::Bool(true),
                        ) => line += &format!(" {k}"),
                        ("checked", v) if !matches!(v, Value::Bool(false)) => {
                            line += &format!(" checked={}", v.as_str().unwrap_or("true"))
                        }
                        _ => {}
                    }
                }
                self.out.push_str(&line);
                self.out.push('\n');
                printed = true;
            }
        }
        let next = if printed { depth + 1 } else { depth };
        if let (true, Some(id)) = (role.eq_ignore_ascii_case("iframe"), node) {
            return self.frame(
                &Elem {
                    node: id,
                    ..doc.clone()
                },
                next,
            );
        }
        let pn = if printed { name.as_str() } else { parent_name };
        for c in n["childIds"].as_array().into_iter().flatten() {
            if let Some(child) = c.as_str().and_then(|c| map.get(c)) {
                self.walk(map, child, doc, next, pn);
            }
        }
    }

    /// The content of an iframe element, in this process or another one.
    fn frame(&mut self, owner: &Elem, depth: usize) {
        if self.frames_left == 0 {
            self.out += &format!("{}- text \"(frame not shown)\"\n", "  ".repeat(depth));
            return;
        }
        self.frames_left -= 1;
        let d = (self.page.call)(
            &owner.session,
            "DOM.describeNode",
            json!({"backendNodeId": owner.node}),
        )
        .unwrap_or_default();
        let id = d["node"]["frameId"].as_str().unwrap_or("").to_string();
        let mut shown = Ok(());
        if !d["node"]["contentDocument"].is_null() {
            shown = self.tree(&owner.clone(), Some(&id), depth);
        } else if let Some(f) = locate::frames(self.page).into_iter().find(|f| f.id == id) {
            let doc = Elem {
                session: f.session,
                frame: f.n,
                node: 0,
            };
            shown = self.tree(&doc, None, depth);
        }
        if let Err(e) = shown {
            self.out += &format!("{}- text \"({e})\"\n", "  ".repeat(depth));
        }
    }
}

/// The lines of a snapshot that contain `find` (any case), each below the lines it is inside of.
fn only(body: &str, find: &str) -> (String, usize) {
    let want = find.to_lowercase();
    let depth = |l: &str| l.len() - l.trim_start().len();
    let (mut out, mut above, mut hits) = (String::new(), Vec::<(usize, &str, bool)>::new(), 0);
    for l in body.lines() {
        above.retain(|a| a.0 < depth(l));
        let hit = l.to_lowercase().contains(&want);
        if hit {
            hits += 1;
        }
        if hit && hits <= FIND_MAX {
            for a in above.iter_mut().filter(|a| !a.2) {
                a.2 = true;
                out += a.1;
                out.push('\n');
            }
            out += l;
            out.push('\n');
        }
        above.push((depth(l), l, hit));
    }
    (out, hits)
}

const FIND_MAX: usize = 50;

pub fn snapshot(
    p: Page,
    target: Option<&str>,
    interactive: bool,
    find: Option<&str>,
) -> Result<String, String> {
    let find = find.map(str::trim).filter(|f| !f.is_empty());
    let mut s = Snap {
        page: p,
        // Looking for something: the part that would be cut off counts too.
        max: SNAPSHOT_MAX * if find.is_some() { 25 } else { 1 },
        out: String::new(),
        interactive,
        frames_left: FRAMES_MAX,
    };
    if let Some(t) = target {
        let (e, _) = ready(p, t, &locate::ATTACHED, false, WAIT)?;
        // The tree that holds the element: its session's own, or that of a same-process frame.
        let ax = locate::ax(p, &e.session, "Accessibility.getFullAXTree", json!({}))?;
        let nodes = ax["nodes"].as_array().cloned().unwrap_or_default();
        if !s.nodes(&nodes, &e, Some(e.node), 0) {
            let part = (p.call)(
                &e.session,
                "Accessibility.queryAXTree",
                json!({"backendNodeId": e.node}),
            )?;
            for n in part["nodes"].as_array().into_iter().flatten() {
                s.walk(&HashMap::new(), n, &e, 0, "");
            }
        }
    } else {
        let doc = Elem {
            session: String::new(),
            frame: 0,
            node: 0,
        };
        s.tree(&doc, None, 0)?;
    }
    let mut body = s.out;
    if let Some(f) = find {
        let (part, hits) = only(&body, f);
        body = match hits {
            0 => format!("nothing on the page contains \"{f}\"\n"),
            n if n > FIND_MAX => format!("{part}... [{FIND_MAX} of {n} matches shown]\n"),
            _ => part,
        };
    }
    if body.len() > SNAPSHOT_MAX {
        let mut n = SNAPSHOT_MAX;
        while !body.is_char_boundary(n) {
            n -= 1;
        }
        body.truncate(n);
        body.push_str(
            "\n... [snapshot truncated: pass ref for one part of the page, or interactive:true]\n",
        );
    }
    let i = (p.info)().unwrap_or_default();
    Ok(format!(
        "page: {} <{}>{}\n{body}",
        i["title"].as_str().unwrap_or(""),
        i["url"].as_str().unwrap_or(""),
        if i["loading"] == true {
            " (still loading)"
        } else {
            ""
        }
    ))
}

fn eval_value(p: Page, expr: &str) -> Result<Value, String> {
    let v = (p.call)(
        "",
        "Runtime.evaluate",
        json!({"expression": expr, "returnByValue": true}),
    )?;
    Ok(v["result"]["value"].clone())
}

// ---------- mouse ----------

fn mouse(p: Page, kind: &str, x: f64, y: f64, extra: Value) -> Result<(), String> {
    let mut m = json!({"type": kind, "x": x, "y": y});
    if let (Some(o), Some(e)) = (m.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    (p.call)("", "Input.dispatchMouseEvent", m).map(|_| ())
}

#[derive(Default, serde::Deserialize, Clone)]
pub struct ClickOpts {
    /// left (default), right, middle.
    pub button: Option<String>,
    #[serde(default)]
    pub double: bool,
    /// Alt, Control, Meta, Shift.
    #[serde(default)]
    pub modifiers: Vec<String>,
    /// Skip the checks (visible, enabled, not covered).
    #[serde(default)]
    pub force: bool,
    pub timeout_ms: Option<u64>,
}

fn click_at(p: Page, (x, y): (f64, f64), o: &ClickOpts) -> Result<(), String> {
    let button = o.button.as_deref().unwrap_or("left");
    let buttons = match button {
        "left" => 1,
        "right" => 2,
        "middle" => 4,
        b => return Err(format!("unknown button '{b}' (left, right, middle)")),
    };
    let mut bits = 0;
    for m in &o.modifiers {
        bits |= keys::modifier(m)
            .ok_or_else(|| format!("unknown modifier '{m}' (Alt, Control, Meta, Shift)"))?;
    }
    mouse(p, "mouseMoved", x, y, json!({"modifiers": bits}))?;
    for count in 1..=if o.double { 2 } else { 1 } {
        for (kind, held) in [("mousePressed", buttons), ("mouseReleased", 0)] {
            mouse(
                p,
                kind,
                x,
                y,
                json!({"button": button, "buttons": held, "clickCount": count, "modifiers": bits}),
            )?;
        }
    }
    Ok(())
}

pub fn click(p: Page, r: &str, o: &ClickOpts) -> Result<String, String> {
    let (e, at) = ready(p, r, &locate::CLICK, o.force, wait_of(o.timeout_ms))?;
    let what = locate::describe(p, &e);
    click_at(p, at, o)?;
    Ok(format!("clicked {what} [ref={}]", e.name()))
}

/// What the user is told about an element before it is pressed (app/guard.rs).
pub fn name_of(p: Page, r: &str) -> Result<String, String> {
    let (e, _) = ready(p, r, &locate::VISIBLE, false, WAIT)?;
    let own = locate::describe(p, &e);
    // An icon or a line of text inside the button.
    let outer = locate::js(
        p,
        &e,
        &format!("function(){{return ({PRESSED})(this)}}"),
        &[],
    )?;
    let outer = outer.as_str().unwrap_or("");
    Ok(match outer.is_empty() || own.contains(outer) {
        true => own,
        false => format!("{own} in \"{outer}\""),
    })
}

/// The text of the button or link around an element.
const PRESSED: &str = r#"e=>{const b=e&&e.closest&&e.closest('button,a,summary,label,input,[role=button],[role=link],[role=menuitem]');
if(!b)return '';return (b.getAttribute('aria-label')||b.innerText||b.value||b.title||'').trim().replace(/\s+/g,' ').slice(0,80)}"#;

/// What is pressed at a point of the page.
pub fn name_at(p: Page, x: f64, y: f64) -> Result<String, String> {
    if !(x.is_finite() && y.is_finite()) {
        return Err("x and y must be numbers".into());
    }
    let js = format!("(()=>{{let e=document.elementFromPoint({x},{y});while(e&&e.shadowRoot){{const i=e.shadowRoot.elementFromPoint({x},{y});if(!i||i===e)break;e=i}}return ({PRESSED})(e)}})()");
    let v = eval_value(p, &js)?;
    Ok(format!("\"{}\"", v.as_str().unwrap_or("")))
}

/// The button that Enter presses in the form of `r`, or of the focused field.
pub fn name_of_submit(p: Page, r: Option<&str>) -> Result<String, String> {
    let f = format!(
        r#"e=>{{const f=e&&(e.form||(e.closest&&e.closest('form')));
if(e&&e.matches&&e.matches('button,summary,a[href],[role=button],[role=menuitem],input[type=button],input[type=submit],input[type=image],input[type=reset]'))return ({PRESSED})(e);
const b=f&&[...f.elements].find(b=>b.matches('button:not([type=button]):not([type=reset]),input[type=submit],input[type=image]'));
return ({PRESSED})(b||e)}}"#
    );
    let v = match r {
        Some(r) => {
            let (e, _) = ready(p, r, &locate::ATTACHED, false, WAIT)?;
            locate::js(p, &e, &format!("function(){{return ({f})(this)}}"), &[])?
        }
        None => eval_value(
            p,
            &format!("(()=>{{let e=document.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;return ({f})(e)}})()"),
        )?,
    };
    Ok(format!("\"{}\"", v.as_str().unwrap_or("")))
}

pub fn hover(p: Page, r: &str) -> Result<String, String> {
    let (e, (x, y)) = ready(p, r, &locate::HOVER, false, WAIT)?;
    mouse(p, "mouseMoved", x, y, json!({}))?;
    Ok(format!(
        "hovering {} [ref={}]",
        locate::describe(p, &e),
        e.name()
    ))
}

/// Mouse at page coordinates (canvas, maps): `move`, `click`, `double_click`, `right_click`, `down`, `up`.
pub fn mouse_at(p: Page, action: &str, x: f64, y: f64) -> Result<String, String> {
    if !(x.is_finite() && y.is_finite()) {
        return Err("x and y must be numbers".into());
    }
    let left = |held| json!({"button": "left", "buttons": held, "clickCount": 1});
    let o = ClickOpts {
        double: action == "double_click",
        button: (action == "right_click").then(|| "right".into()),
        ..Default::default()
    };
    match action {
        "move" => mouse(p, "mouseMoved", x, y, json!({}))?,
        "down" => mouse(p, "mousePressed", x, y, left(1))?,
        "up" => mouse(p, "mouseReleased", x, y, left(0))?,
        "click" | "double_click" | "right_click" => click_at(p, (x, y), &o)?,
        a => return Err(format!("unknown mouse action '{a}'")),
    }
    Ok(format!("mouse {action} at ({x:.0},{y:.0})"))
}

/// With no amount: bring `r` into view. With one: wheel over `r`, or over the middle of the page.
pub fn scroll(p: Page, r: Option<&str>, dx: f64, dy: f64) -> Result<String, String> {
    if !(dx.is_finite() && dy.is_finite()) {
        return Err("dx/dy must be finite numbers".into());
    }
    if dx == 0.0 && dy == 0.0 {
        let r = r.ok_or("pass ref, dx or dy")?;
        let (e, _) = ready(p, r, &locate::ATTACHED, false, WAIT)?;
        locate::page_rect(p, &e)?;
        return Ok(format!("scrolled {r} into view"));
    }
    let (x, y) = match r {
        Some(r) => ready(p, r, &locate::HOVER, false, WAIT)?.1,
        None => {
            let v = eval_value(p, "[innerWidth/2,innerHeight/2]")?;
            (
                v[0].as_f64().unwrap_or(100.0),
                v[1].as_f64().unwrap_or(100.0),
            )
        }
    };
    mouse(p, "mouseWheel", x, y, json!({"deltaX": dx, "deltaY": dy}))?;
    Ok(format!("scrolled by ({dx:.0},{dy:.0})"))
}

/// Drag one element onto another: HTML5 drag and drop when the page starts one, else plain mouse moves.
pub fn drag(p: Page, from: &str, to: &str) -> Result<String, String> {
    ready(p, to, &locate::HOVER, false, WAIT)?; // it exists before anything is picked up
    let (e, (x1, y1)) = ready(p, from, &locate::HOVER, false, WAIT)?;
    let native = locate::js(
        p,
        &e,
        "function(){const e=this.nodeType===1?this:this.parentElement;return !!e.closest('[draggable=true]')||e.draggable===true}",
        &[],
    )? == true;
    let hold = json!({"button": "left", "buttons": 1});
    if native {
        (p.call)("", "Input.setInterceptDrags", json!({"enabled": true}))?;
    }
    let r = (|| {
        mouse(p, "mouseMoved", x1, y1, json!({}))?;
        mouse(
            p,
            "mousePressed",
            x1,
            y1,
            json!({"button": "left", "buttons": 1, "clickCount": 1}),
        )?;
        // Enough movement for the page (or the engine) to see a drag, before the target is measured.
        mouse(p, "mouseMoved", x1 + 6.0, y1 + 6.0, hold.clone())?;
        mouse(p, "mouseMoved", x1 + 12.0, y1 + 12.0, hold.clone())?;
        // The target may sit under the dragged element or be a list that reorders: no cover check here.
        let (_, (x2, y2)) = ready(p, to, &locate::HOVER, true, WAIT)?;
        if native {
            let end = Instant::now() + Duration::from_secs(2);
            let data = loop {
                let d = (p.info)()?["drag"].clone();
                if !d.is_null() || Instant::now() >= end {
                    break d;
                }
                std::thread::sleep(Duration::from_millis(30));
            };
            if data.is_null() {
                return Err(format!("{from} did not start a drag"));
            }
            let mut data = data;
            if let Some(d) = data.as_object_mut() {
                d.remove("files"); // files only go to a page through `upload`
            }
            for kind in ["dragEnter", "dragOver", "drop"] {
                (p.call)(
                    "",
                    "Input.dispatchDragEvent",
                    json!({"type": kind, "x": x2, "y": y2, "data": data}),
                )?;
            }
            return Ok((x2, y2));
        }
        for i in 1..=8 {
            let f = f64::from(i) / 8.0;
            mouse(
                p,
                "mouseMoved",
                x1 + (x2 - x1) * f,
                y1 + (y2 - y1) * f,
                hold.clone(),
            )?;
        }
        Ok((x2, y2))
    })();
    // Never leave the button down.
    let (x, y) = *r.as_ref().unwrap_or(&(x1, y1));
    let up = mouse(
        p,
        "mouseReleased",
        x,
        y,
        json!({"button": "left", "buttons": 0, "clickCount": 1}),
    );
    if native {
        let _ = (p.call)("", "Input.setInterceptDrags", json!({"enabled": false}));
    }
    r?;
    up?;
    Ok(format!("dragged {from} to {to}"))
}

// ---------- forms and keyboard ----------

/// Playwright's rule for `<select>`: match by value, label or visible text, then `input` and `change` events.
const SELECT_JS: &str = r#"function(want){const e=this.tagName==='LABEL'?this.control:this;
if(!e||e.tagName!=='SELECT')return {error:'is not a <select>; click it and then the option'};
if(want.length>1&&!e.multiple)return {error:'takes one option only'};
const n=s=>(s||'').replace(/\s+/g,' ').trim();const pick=[];
for(const w of want){const o=[...e.options].find(o=>o.value===w)||[...e.options].find(o=>n(o.label)===n(w)||n(o.text)===n(w));
if(!o)return {error:"has no option '"+w+"'. Options: "+[...e.options].slice(0,30).map(o=>n(o.label||o.text).slice(0,60)).join(', ')};
if(o.matches(':disabled'))return {error:"option '"+w+"' is disabled"};pick.push(o)}
e.focus();for(const o of e.options)o.selected=pick.includes(o);
e.dispatchEvent(new Event('input',{bubbles:true,composed:true}));e.dispatchEvent(new Event('change',{bubbles:true}));
return {ok:true}}"#;

/// The element is waited for; `f` answers `{error}` or anything else.
fn on_field(p: Page, r: &str, need: &Need, f: &str, args: &[Value]) -> Result<Value, String> {
    let (e, _) = ready(p, r, need, false, WAIT)?;
    let v = locate::js(p, &e, f, args)?;
    match v["error"].as_str() {
        Some(x) => Err(format!("{r} {x}")),
        None => Ok(v),
    }
}

pub fn select_option(p: Page, r: &str, want: &[String]) -> Result<String, String> {
    on_field(p, r, &locate::SELECT, SELECT_JS, &[json!(want)])?;
    Ok(format!("selected '{}' in {r}", want.join("', '")))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    #[serde(rename = "ref")]
    pub r: String,
    /// Replace the content of a text field.
    pub text: Option<String>,
    /// Option of a `<select>` (value or visible text).
    pub option: Option<String>,
    /// Checkbox / radio / switch state.
    pub checked: Option<bool>,
}

pub const MAX_FIELDS: usize = 30;

/// Several fields in one call; stops at the first failure and says how many were done.
pub fn fill_form(p: Page, fields: &[Field], submit: bool) -> Result<String, String> {
    if fields.is_empty() || fields.len() > MAX_FIELDS {
        return Err(format!("pass 1-{MAX_FIELDS} fields"));
    }
    for f in fields {
        let n = usize::from(f.text.is_some())
            + usize::from(f.option.is_some())
            + usize::from(f.checked.is_some());
        if n != 1 {
            return Err(format!(
                "{}: pass exactly one of text, option, checked",
                f.r
            ));
        }
    }
    for (done, f) in fields.iter().enumerate() {
        fill_one(p, f).map_err(|e| format!("{e} ({done} of {} fields filled)", fields.len()))?;
    }
    if submit {
        focus(p, &fields[fields.len() - 1].r)?;
        keys::press(p, "Enter")?;
    }
    Ok(format!(
        "filled {} field(s){}",
        fields.len(),
        if submit { " + Enter" } else { "" }
    ))
}

/// Focus the field and select its content; fields without free text (date, colour, slider) are set at once.
const FILL_JS: &str = r#"function(v){let e=this.nodeType===1?this:this.parentElement;
if(!e.matches('input,textarea')&&!e.isContentEditable)e=e.control||e.querySelector('input,textarea,[contenteditable]')||e;
if(e.tagName==='INPUT'){if(/^(checkbox|radio|file|button|submit|reset|image)$/.test(e.type))return {error:'is a '+e.type+' field, not a text field'};
if(/^(color|date|time|datetime-local|month|range|week)$/.test(e.type)){e.focus();e.value=v;
if(e.value!==v)return {error:"does not accept '"+v+"' ("+e.type+' field)'};
e.dispatchEvent(new Event('input',{bubbles:true,composed:true}));e.dispatchEvent(new Event('change',{bubbles:true}));return {set:true}}}
else if(e.tagName!=='TEXTAREA'&&!e.isContentEditable)return {error:'is not a text field'};
e.focus();if(e.select)e.select();else getSelection().selectAllChildren(e);return {set:false}}"#;

const CHECKED_JS: &str = r#"function(){let e=this.nodeType===1?this:this.parentElement;e=e.matches('input,[aria-checked]')?e:e.control||e.querySelector('input,[aria-checked]')||e;
if(e.matches('input[type=checkbox],input[type=radio]'))return {on:e.checked};
if(e.hasAttribute('aria-checked'))return {on:e.getAttribute('aria-checked')==='true'};
return {error:'is not a checkbox, radio button or switch'}}"#;

fn fill_one(p: Page, f: &Field) -> Result<(), String> {
    if let Some(o) = &f.option {
        return select_option(p, &f.r, std::slice::from_ref(o)).map(|_| ());
    }
    if let Some(want) = f.checked {
        let on = |need| on_field(p, &f.r, need, CHECKED_JS, &[]).map(|v| v["on"] == true);
        if on(&locate::ATTACHED)? != want {
            click(p, &f.r, &ClickOpts::default())?;
            if on(&locate::ATTACHED)? != want {
                return Err(format!("{} did not change when clicked", f.r));
            }
        }
        return Ok(());
    }
    let text = f.text.as_deref().unwrap_or("");
    let (mut e, _) = ready(p, &f.r, &locate::FILL, false, WAIT)?;
    if !e.session.is_empty() && locate::js(p, &e, KEYS_JS, &[])? == "text" {
        click(p, &f.r, &ClickOpts::default())?;
        e = ready(p, &f.r, &locate::FILL, false, WAIT)?.0;
    }
    let v = locate::js(p, &e, FILL_JS, &[json!(text)])?;
    if let Some(x) = v["error"].as_str() {
        return Err(format!("{} {x}", f.r));
    }
    if v["set"] == true {
        return Ok(());
    }
    if text.is_empty() {
        keys::press(p, "Delete")
    } else {
        (p.call)("", "Input.insertText", json!({"text": text})).map(|_| ())
    }
}

/// Where the keyboard is, seen from one element: "here", "text" (a text field without it) or "other".
const KEYS_JS: &str = r#"function(){let e=this.nodeType===1?this:this.parentElement;if(e.tagName==='LABEL')e=e.control||e;
if(e.getRootNode().activeElement===e&&document.hasFocus())return 'here';
return e.isContentEditable||e.matches('textarea,input:not([type=checkbox],[type=radio],[type=button],[type=submit],[type=reset],[type=image],[type=file])')?'text':'other'}"#;

/// Keys go to the frame that has the focus. A field in another process only gets it from a real click. Anything but a
/// text field is not clicked: that would press the button or change the checkbox.
fn enter_frame(p: Page, r: &str) -> Result<(), String> {
    let (e, _) = ready(p, r, &locate::ATTACHED, false, WAIT)?;
    if !e.session.is_empty() && locate::js(p, &e, KEYS_JS, &[])? == "text" {
        click(p, r, &ClickOpts::default())?;
    }
    Ok(())
}

/// After the last character, where a person would go on typing.
const CARET_JS: &str = r#"function(){const e=this.control||this;if(e.isContentEditable){const s=getSelection();s.selectAllChildren(e);s.collapseToEnd()}
else if(typeof e.value==='string'&&e.setSelectionRange)try{e.setSelectionRange(e.value.length,e.value.length)}catch{}}"#;

fn focus(p: Page, r: &str) -> Result<(), String> {
    enter_frame(p, r)?;
    let (e, _) = ready(p, r, &locate::VISIBLE, false, WAIT)?;
    let was = locate::js(p, &e, KEYS_JS, &[])?;
    if was == "here" && e.session.is_empty() {
        return Ok(()); // the caret stays where the page or the last action put it
    }
    (p.call)(&e.session, "DOM.focus", json!({"backendNodeId": e.node})).map_err(|x| {
        if locate::fatal(&x) {
            x
        } else {
            format!("{r} cannot take the keyboard focus")
        }
    })?;
    if was == "other" {
        if !e.session.is_empty() && locate::js(p, &e, KEYS_JS, &[])? != "here" {
            return Err(format!(
                "keys do not reach {r} in another site's frame; use click"
            ));
        }
        return Ok(());
    }
    locate::js(p, &e, CARET_JS, &[]).map(|_| ())
}

/// Most characters sent as single key presses.
const SLOW_MAX: usize = 2000;

/// Type into `r`, or into whatever has the focus. `slowly` sends real key presses, one per character.
pub fn type_text(
    p: Page,
    r: Option<&str>,
    text: &str,
    slowly: bool,
    submit: bool,
) -> Result<String, String> {
    if slowly && text.chars().count() > SLOW_MAX {
        return Err(format!(
            "slowly takes at most {SLOW_MAX} characters; nothing was typed"
        ));
    }
    if let Some(r) = r {
        focus(p, r)?;
    }
    if slowly {
        for c in text.chars() {
            let k = match c {
                '\n' => "Enter".to_string(),
                '\t' => "Tab".to_string(),
                c => c.to_string(),
            };
            if keys::key_def(&k).is_some() {
                keys::press(p, &k)?;
            } else {
                (p.call)("", "Input.insertText", json!({"text": k}))?;
            }
        }
    } else {
        (p.call)("", "Input.insertText", json!({"text": text}))?;
    }
    if submit {
        keys::press(p, "Enter")?;
    }
    Ok(format!(
        "typed {} chars{}",
        text.chars().count(),
        if submit { " + Enter" } else { "" }
    ))
}

pub fn press_key(p: Page, key: &str, r: Option<&str>) -> Result<String, String> {
    keys::parse_combo(key)?;
    if let Some(r) = r {
        focus(p, r)?;
    }
    keys::press(p, key)?;
    Ok(format!("pressed {key}"))
}

/// May this file be sent to a website? `own` is Flux's data folder: cookies and sign-ins never leave it.
fn sendable(f: &str, own: &std::path::Path) -> Result<(), String> {
    // Network and device paths: only looking at one already contacts another computer.
    if f.starts_with(['\\', '/']) {
        return Err(format!(
            "only files on a drive of this computer can be added: {f}"
        ));
    }
    let path = std::path::Path::new(f);
    if !path.is_absolute() || !path.is_file() {
        return Err(format!("not an existing file (absolute path needed): {f}"));
    }
    let real = path.canonicalize().map_err(|e| format!("{f}: {e}"))?;
    if own.canonicalize().is_ok_and(|own| real.starts_with(own)) {
        return Err(format!("files of Flux itself cannot be added: {f}"));
    }
    Ok(())
}

/// Put files into a file field, without the file dialog.
pub fn upload(
    p: Page,
    r: Option<&str>,
    files: &[String],
    own: &std::path::Path,
) -> Result<String, String> {
    if files.is_empty() || files.len() > 20 {
        return Err("pass 1-20 files".into());
    }
    for f in files {
        sendable(f, own)?;
    }
    let r = r.unwrap_or("css=input[type=file]");
    let (e, _) = ready(p, r, &locate::ATTACHED, false, WAIT)?;
    let kind = locate::js(
        p,
        &e,
        "function(n){return this.tagName!=='INPUT'||this.type!=='file'?'is not a file field; use css=input[type=file]':n>1&&!this.multiple?'takes one file only':''}",
        &[json!(files.len())],
    )?;
    if let Some(why) = kind.as_str().filter(|k| !k.is_empty()) {
        return Err(format!("{r} {why}"));
    }
    (p.call)(
        &e.session,
        "DOM.setFileInputFiles",
        json!({"files": files, "backendNodeId": e.node}),
    )?;
    Ok(format!("{} file(s) added to {r}", files.len()))
}

// ---------- pictures, text, script ----------

/// Tallest full-page image, in CSS px.
const FULL_PAGE_MAX: f64 = 10_000.0;

/// Base64 picture of the visible page, of one element or of the whole page.
pub fn capture(
    p: Page,
    r: Option<&str>,
    full_page: bool,
    jpeg: Option<u8>,
) -> Result<String, String> {
    let shoot = |clip: Option<Value>| {
        // A PNG that is quick to make; it is a little larger.
        let mut a = json!({"format": "png", "optimizeForSpeed": true});
        if let Some(q) = jpeg {
            a["format"] = json!("jpeg");
            a["quality"] = json!(q.clamp(1, 100));
        }
        if let Some(c) = clip {
            a["captureBeyondViewport"] = json!(true);
            a["clip"] = c;
        }
        (p.call)("", "Page.captureScreenshot", a)?["data"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| "no image data".to_string())
    };
    if r.is_none() && !full_page {
        return shoot(None);
    }
    let b = match r {
        Some(r) => {
            let (e, _) = ready(p, r, &locate::VISIBLE, false, WAIT)?;
            Some(locate::page_rect(p, &e)?)
        }
        None => None,
    };
    let m = (p.call)("", "Page.getLayoutMetrics", json!({}))?;
    let clip = match b {
        Some([x, y, w, h]) => {
            let vp = &m["cssVisualViewport"];
            json!({"x": x + vp["pageX"].as_f64().unwrap_or(0.0),
                   "y": y + vp["pageY"].as_f64().unwrap_or(0.0),
                   "width": w.max(1.0), "height": h.clamp(1.0, FULL_PAGE_MAX), "scale": 1})
        }
        None => {
            let c = &m["cssContentSize"];
            json!({"x": 0, "y": 0, "scale": 1,
                   "width": c["width"].as_f64().unwrap_or(1.0).max(1.0),
                   "height": c["height"].as_f64().unwrap_or(1.0).clamp(1.0, FULL_PAGE_MAX)})
        }
    };
    shoot(Some(clip))
}

/// Outline an element in the window, so that a person sees what is meant. The page itself is not changed.
pub fn highlight(p: Page, r: Option<&str>) -> Result<String, String> {
    let Some(r) = r else {
        for s in
            std::iter::once(String::new()).chain(locate::frames(p).into_iter().map(|f| f.session))
        {
            let _ = (p.call)(&s, "Overlay.hideHighlight", json!({}));
        }
        return Ok("outline removed".into());
    };
    let (e, _) = ready(p, r, &locate::VISIBLE, false, WAIT)?;
    locate::page_rect(p, &e)?; // into view
    (p.call)(&e.session, "Overlay.enable", json!({}))?;
    let c = |a: f64| json!({"r": 59, "g": 111, "b": 224, "a": a});
    (p.call)(
        &e.session,
        "Overlay.highlightNode",
        json!({"backendNodeId": e.node, "highlightConfig": {"contentColor": c(0.18), "paddingColor": c(0.18), "borderColor": c(0.9)}}),
    )?;
    Ok(format!("{r} is outlined in the window"))
}

/// Drop files or text on an element, as if they came from another program.
pub fn drop_on(
    p: Page,
    r: &str,
    files: &[String],
    text: Option<&str>,
    own: &std::path::Path,
) -> Result<String, String> {
    if files.is_empty() && text.is_none() || files.len() > 20 {
        return Err("pass 1-20 files, or text".into());
    }
    for f in files {
        sendable(f, own)?;
    }
    let (_, (x, y)) = ready(p, r, &locate::HOVER, false, WAIT)?;
    let items: Vec<Value> = text
        .map(|t| json!({"mimeType": "text/plain", "data": t}))
        .into_iter()
        .collect();
    let mut data = json!({"items": items, "dragOperationsMask": 1});
    if !files.is_empty() {
        data["files"] = json!(files);
    }
    for kind in ["dragEnter", "dragOver", "drop"] {
        (p.call)(
            "",
            "Input.dispatchDragEvent",
            json!({"type": kind, "x": x, "y": y, "data": data}),
        )?;
    }
    Ok(match files.len() {
        0 => format!("text dropped on {r}"),
        n => format!("{n} file(s) dropped on {r}"),
    })
}

/// Base64 PDF of the page.
pub fn pdf(p: Page, landscape: bool) -> Result<String, String> {
    (p.call)(
        "",
        "Page.printToPDF",
        json!({"landscape": landscape, "printBackground": true}),
    )?["data"]
        .as_str()
        .filter(|d| !d.is_empty())
        .map(String::from)
        .ok_or_else(|| "no PDF data".into())
}

/// Matches of `needle` in the page's visible text (case-insensitive) with a little context.
pub fn find_text(p: Page, needle: &str) -> Result<String, String> {
    if needle.is_empty() || needle.len() > 500 {
        return Err("text must be 1-500 characters".into());
    }
    let js = format!(
        "(()=>{{const t=document.body?document.body.innerText:'',l=t.toLowerCase(),n={}.toLowerCase();let c=0,i=0;const s=[];while((i=l.indexOf(n,i))>=0){{c++;if(s.length<10)s.push(t.slice(Math.max(0,i-40),i+n.length+40).replace(/\\s+/g,' '));i+=n.length}}return JSON.stringify({{count:c,snippets:s}})}})()",
        json!(needle)
    );
    eval_value(p, &js)?
        .as_str()
        .map(String::from)
        .ok_or_else(|| "search failed".into())
}

/// Run a script with `el` = the element (`el.value`, or a function `el => ...`).
pub fn eval_on(p: Page, r: &str, script: &str, args: Option<&Value>) -> Result<Value, String> {
    let (e, _) = ready(p, r, &locate::ATTACHED, false, WAIT)?;
    let f = format!(
        "async function(args){{const el=this;const f=({script});return typeof f==='function'?await f(el,args):f}}"
    );
    locate::run(p, &e, &f, args.unwrap_or(&Value::Null))
}

/// Pretend to be another place, time zone, language or colour scheme. `reset` undoes all of it.
#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Emulate {
    pub color_scheme: Option<String>,
    pub reduced_motion: Option<bool>,
    /// more, less or no-preference.
    pub contrast: Option<String>,
    pub forced_colors: Option<bool>,
    /// screen or print.
    pub media: Option<String>,
    pub timezone: Option<String>,
    pub locale: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    #[serde(default)]
    pub reset: bool,
}

/// The calls that undo everything `emulate` can change.
pub fn emulate_reset() -> [(&'static str, Value); 4] {
    [
        (
            "Emulation.setEmulatedMedia",
            json!({"media": "", "features": []}),
        ),
        ("Emulation.setTimezoneOverride", json!({"timezoneId": ""})),
        ("Emulation.setLocaleOverride", json!({})),
        ("Emulation.clearGeolocationOverride", json!({})),
    ]
}

pub fn emulate(p: Page, o: &Emulate) -> Result<String, String> {
    let set = |m: &str, v: Value| (p.call)("", m, v).map(|_| ());
    if o.reset {
        for (m, v) in emulate_reset() {
            set(m, v)?;
        }
        return Ok("emulation reset".into());
    }
    let mut features = vec![];
    if let Some(c) = &o.color_scheme {
        if !["light", "dark"].contains(&c.as_str()) {
            return Err("color_scheme must be light or dark".into());
        }
        features.push(json!({"name": "prefers-color-scheme", "value": c}));
    }
    if let Some(r) = o.reduced_motion {
        let v = if r { "reduce" } else { "no-preference" };
        features.push(json!({"name": "prefers-reduced-motion", "value": v}));
    }
    if let Some(c) = &o.contrast {
        if !["more", "less", "no-preference"].contains(&c.as_str()) {
            return Err("contrast must be more, less or no-preference".into());
        }
        features.push(json!({"name": "prefers-contrast", "value": c}));
    }
    if let Some(f) = o.forced_colors {
        let v = if f { "active" } else { "none" };
        features.push(json!({"name": "forced-colors", "value": v}));
    }
    if !features.is_empty() || o.media.is_some() {
        let media = o.media.as_deref().unwrap_or("");
        if !["", "screen", "print"].contains(&media) {
            return Err("media must be screen or print".into());
        }
        set(
            "Emulation.setEmulatedMedia",
            json!({"media": media, "features": features}),
        )?;
    }
    if let Some(t) = &o.timezone {
        set("Emulation.setTimezoneOverride", json!({"timezoneId": t}))?;
    }
    if let Some(l) = &o.locale {
        set("Emulation.setLocaleOverride", json!({"locale": l}))?;
    }
    match (o.latitude, o.longitude) {
        (Some(lat), Some(lon)) => set(
            "Emulation.setGeolocationOverride",
            json!({"latitude": lat, "longitude": lon, "accuracy": 10}),
        )?,
        (None, None) => {}
        _ => return Err("pass latitude and longitude together".into()),
    }
    Ok("emulation updated (reload pages that already read the old values)".into())
}

// ---------- waiting ----------

/// Poll `check` until it answers Ok(None) = done; Some(why) is reported on a timeout. The first tries follow each other
/// quickly, as most waits are short.
fn poll(wait: Duration, check: impl Fn() -> Result<Option<String>, String>) -> Result<(), String> {
    let end = Instant::now() + wait;
    // About a tenth of the time so far: a look costs less than 1 ms, waiting too long costs every step of a test.
    let from = Instant::now();
    let pause = || (from.elapsed().as_millis() as u64 / 10).clamp(4, 150);
    loop {
        let why = match check() {
            Ok(None) => return Ok(()),
            Ok(Some(w)) => w,
            Err(e) if locate::fatal(&e) => return Err(e),
            Err(e) => e, // the page is changing
        };
        if Instant::now() >= end {
            return Err(format!(
                "timed out after {:.1} s: {why}",
                wait.as_secs_f64()
            ));
        }
        std::thread::sleep(Duration::from_millis(pause()));
    }
}

/// Wait until the page has loaded; says where it ended up. `quick` = maybe nothing navigates.
pub fn wait_load(p: Page, timeout_ms: Option<u64>, quick: bool) -> Result<String, String> {
    let wait = Duration::from_millis(timeout_ms.unwrap_or(30_000).clamp(100, 60_000));
    // A navigation that was just asked for may not have begun: "not loading" counts once loading was seen, or
    // when it has held for a moment.
    let began = std::cell::Cell::new(p.began);
    let calm = Duration::from_millis(if quick { 60 } else { 150 });
    let since = Instant::now();
    let done = poll(wait, || {
        let i = (p.info)()?;
        // The page stands still until it is answered.
        if let Some(d) = i["dialog"].as_str() {
            return Err(d.into());
        }
        if i["began"] == true {
            began.set(true);
        }
        if i["loading"] == true || i["booting"] == true {
            began.set(true);
            return Ok(Some("still loading".into()));
        }
        Ok((!began.get() && since.elapsed() < calm).then(|| "not started".into()))
    });
    let mut i = (p.info)()?;
    // The engine's error page is there a moment before the browser says what went wrong. Not after a load that was seen
    // to end: its error is sent together with that end. Asking a page that has just come can take 100 ms.
    if done.is_ok()
        && !began.get()
        && i["error"].is_null()
        && eval_value(p, "location.protocol")? == "chrome-error:"
    {
        let _ = poll(Duration::from_secs(1), || {
            Ok((p.info)()?["error"].is_null().then(String::new))
        });
        i = (p.info)()?;
        if i["error"].is_null() {
            i["error"] = json!("failed");
        }
    }
    let mut at = format!(
        "{} <{}>",
        i["title"].as_str().unwrap_or(""),
        i["url"].as_str().unwrap_or("")
    );
    if let Some(host) = i["kept"].as_str() {
        at +=
            &format!("\nFlux did not let the tab go on to {host}: not a site agents may use here");
    }
    match (done, i["error"].as_str()) {
        (Err(e), _) if locate::fatal(&e) => Err(e),
        (Err(_), _) => Ok(format!("still loading: {at}")),
        (_, Some(e)) => Err(format!("the page did not load ({e}): {at}")),
        _ => Ok(format!("loaded: {at}")),
    }
}

pub fn wait_for(
    p: Page,
    text: Option<&str>,
    selector: Option<&str>,
    gone: bool,
    timeout_ms: Option<u64>,
) -> Result<String, String> {
    let (expr, what) = match (text, selector) {
        (Some(t), _) => (
            format!(
                "!!document.body&&document.body.innerText.includes({})",
                json!(t)
            ),
            format!("text \"{t}\""),
        ),
        (None, Some(s)) => (
            format!("!!document.querySelector({})", json!(s)),
            format!("selector {s}"),
        ),
        _ => return Err("pass text or selector".into()),
    };
    let wait = Duration::from_millis(timeout_ms.unwrap_or(10_000).clamp(100, 60_000));
    let word = if gone { "is still there" } else { "not found" };
    poll(wait, || {
        Ok((eval_value(p, &expr)? != !gone).then(|| format!("{what} {word}")))
    })?;
    Ok(if gone {
        format!("{what} is gone")
    } else {
        format!("found {what}")
    })
}

/// What `expect` can check. The first group needs an element, the last one looks at the page.
pub const STATES: [&str; 15] = [
    "visible",
    "hidden",
    "enabled",
    "disabled",
    "editable",
    "checked",
    "unchecked",
    "focused",
    "text",
    "exact_text",
    "value",
    "attribute",
    "count",
    "url",
    "title",
];

/// `*` matches anything; without one, any part of the string.
fn like(have: &str, want: &str) -> bool {
    if want.contains('*') {
        crate::net::glob_match(want, have)
    } else {
        have.contains(want)
    }
}

/// Playwright's web-first assertion: retry until true or the time is up.
pub fn expect(
    p: Page,
    target: Option<&str>,
    state: &str,
    value: Option<&str>,
    timeout_ms: Option<u64>,
) -> Result<String, String> {
    if !STATES.contains(&state) {
        return Err(format!(
            "unknown state '{state}' (use {})",
            STATES.join(", ")
        ));
    }
    let page_state = matches!(state, "url" | "title");
    if !page_state && target.is_none() {
        return Err(format!("'{state}' needs a ref or locator"));
    }
    let needs_value = matches!(
        state,
        "text" | "exact_text" | "value" | "attribute" | "count" | "url" | "title"
    );
    let want = match value {
        Some(v) => v,
        None if needs_value => return Err(format!("'{state}' needs a value")),
        None => "",
    };
    let t = target.unwrap_or("");
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    poll(wait_of(timeout_ms), || {
        if page_state {
            let have = (p.info)()?[state].as_str().unwrap_or("").to_string();
            return Ok((!like(&have, want)).then(|| format!("{state} is \"{have}\"")));
        }
        if state == "count" {
            let n = locate::matches(p, t)?.len().to_string();
            return Ok((n != want.trim()).then(|| format!("{t} matches {n} elements")));
        }
        let all = locate::find_all(p, t, state == "visible")?;
        let e = match all.as_slice() {
            [] if state == "hidden" => return Ok(None),
            [] => return Ok(Some(format!("{t} matches no element"))),
            [e] => e,
            [e, ..] if matches!(state, "visible" | "hidden") => e,
            _ => {
                return Ok(Some(format!(
                    "{t} matches {} elements; add ' >> nth=N'",
                    all.len()
                )))
            }
        };
        let is = |need: &str| locate::state(p, e, &[need]).map(|s| s.is_empty());
        let get = |f: &str| locate::js(p, e, f, &[]);
        let ok = match state {
            "visible" => is("visible")?,
            "hidden" => !is("visible")?,
            "enabled" => is("enabled")?,
            "disabled" => !is("enabled")?,
            "editable" => is("enabled")? && is("editable")?,
            "checked" | "unchecked" => {
                let v = get(CHECKED_JS)?;
                if let Some(x) = v["error"].as_str() {
                    return Ok(Some(format!("{t} {x}")));
                }
                (v["on"] == true) == (state == "checked")
            }
            "focused" => get("function(){return this.getRootNode().activeElement===this}")? == true,
            "attribute" => {
                let (k, v) = want.split_once('=').unwrap_or((want, ""));
                let have = locate::js(
                    p,
                    e,
                    "function(n){return this.getAttribute(n)}",
                    &[json!(k)],
                )?;
                match have.as_str() {
                    None => return Ok(Some(format!("{t} has no attribute {k}"))),
                    Some(h) if want.contains('=') && !like(h, v) => {
                        return Ok(Some(format!("{k} is \"{h}\"")))
                    }
                    _ => true,
                }
            }
            _ => {
                let f = if state == "value" {
                    "function(){const e=this.control||this;return e.tagName==='SELECT'?[...e.selectedOptions].map(o=>o.value).join(','):e.value??''}"
                } else {
                    "function(){return this.innerText??this.textContent??''}"
                };
                let have = norm(get(f)?.as_str().unwrap_or(""));
                let same = match state {
                    "text" => like(&have, &norm(want)),
                    _ => have == norm(want),
                };
                if !same {
                    let short: String = have.chars().take(200).collect();
                    return Ok(Some(format!("{t} has \"{short}\"")));
                }
                true
            }
        };
        Ok((!ok).then(|| format!("{t} is not {state}")))
    })?;
    Ok(match (page_state, value) {
        (true, _) => format!("ok: {state} matches \"{want}\""),
        (false, Some(v)) => format!("ok: {t} {state} \"{v}\""),
        _ => format!("ok: {t} is {state}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn no_info() -> Result<Value, String> {
        Ok(json!({"title":"t","url":"u"}))
    }
    fn page(call: Call) -> Page {
        Page {
            call,
            info: &no_info,
            began: false,
        }
    }
    /// Answers for one ordinary element at (10,20)-(30,40); `on` handles callFunctionOn by function text.
    fn plain(m: &str, p: &Value, on: &dyn Fn(&str) -> Value) -> Value {
        match m {
            "DOM.resolveNode" => json!({"object":{"objectId":"o"}}),
            "DOM.getDocument" => json!({"root":{"backendNodeId":1}}),
            "DOM.getContentQuads" => json!({"quads":[[10,20,30,20,30,40,10,40]]}),
            "DOM.getNodeForLocation" => json!({"backendNodeId":12}),
            "Runtime.evaluate" => json!({"result":{"value":[800,600,0,0]}}),
            "Runtime.callFunctionOn" => {
                json!({"result":{"value": on(p["functionDeclaration"].as_str().unwrap())}})
            }
            _ => json!({}),
        }
    }

    fn ax() -> Vec<Value> {
        vec![
            json!({"nodeId":"1","role":{"value":"RootWebArea"},"name":{"value":"Fixture"},"childIds":["2","3","4","9"],"backendDOMNodeId":1}),
            json!({"nodeId":"2","parentId":"1","role":{"value":"heading"},"name":{"value":"Hello"},"childIds":["5"],"backendDOMNodeId":11}),
            json!({"nodeId":"5","parentId":"2","role":{"value":"StaticText"},"name":{"value":"Hello"},"childIds":[]}),
            json!({"nodeId":"3","parentId":"1","role":{"value":"button"},"name":{"value":"Go\n now"},"childIds":[],"backendDOMNodeId":12,
                   "properties":[{"name":"focused","value":{"value":true}},{"name":"disabled","value":{"value":false}}]}),
            json!({"nodeId":"4","parentId":"1","role":{"value":"generic"},"name":{"value":""},"childIds":["6","7","8"]}),
            json!({"nodeId":"6","parentId":"4","role":{"value":"textbox"},"name":{"value":"Email"},"value":{"value":"a@b.c"},"childIds":[],"backendDOMNodeId":13}),
            json!({"nodeId":"7","parentId":"4","role":{"value":"checkbox"},"name":{"value":"Agree"},"childIds":[],"backendDOMNodeId":14,
                   "properties":[{"name":"checked","value":{"value":"mixed"}}]}),
            json!({"nodeId":"8","parentId":"4","role":{"value":"Iframe"},"name":{"value":"pay"},"childIds":[],"backendDOMNodeId":15}),
            json!({"nodeId":"9","parentId":"1","ignored":true,"role":{"value":"none"},"childIds":[]}),
        ]
    }

    #[test]
    fn snapshot_goes_into_frames() {
        let info = || {
            Ok(
                json!({"title":"T","url":"https://a/","frames":[{"n":2,"id":"F","session":"S","parent":""}]}),
            )
        };
        let call = |s: &str, m: &str, _: Value| -> Result<Value, String> {
            Ok(match m {
                "Accessibility.getFullAXTree" if s == "S" => {
                    json!({"nodes":[{"nodeId":"1","role":{"value":"button"},"name":{"value":"Pay"},"backendDOMNodeId":7}]})
                }
                "Accessibility.getFullAXTree" => json!({"nodes": ax()}),
                "DOM.describeNode" => json!({"node":{"frameId":"F"}}),
                "DOM.getBoxModel" => json!({"model":{"content":[0,0,9,0,9,9,0,9]}}),
                "Runtime.evaluate" => json!({"result":{"value":[800,600]}}),
                _ => json!({}),
            })
        };
        let p = Page {
            call: &call,
            info: &info,
            began: false,
        };
        assert_eq!(snapshot(p, None, false, None).unwrap(), "page: T <https://a/>\n- RootWebArea \"Fixture\" [ref=e1]\n  - heading \"Hello\" [ref=e11]\n  - button \"Go now\" [ref=e12] focused\n  - textbox \"Email\" [ref=e13] value=\"a@b.c\"\n  - checkbox \"Agree\" [ref=e14] checked=mixed\n  - Iframe \"pay\" [ref=e15]\n    - button \"Pay\" [ref=f2e7]\n");
    }

    #[test]
    fn snapshot_search_keeps_what_is_around_a_hit() {
        let t = "- main\n  - list\n    - link \"One\"\n    - link \"Two\"\n  - button \"one\"\n- footer\n";
        let (s, n) = only(t, "ONE");
        assert_eq!(
            (s.as_str(), n),
            (
                "- main\n  - list\n    - link \"One\"\n  - button \"one\"\n",
                2
            )
        );
        assert_eq!(only(t, "three"), (String::new(), 0));
    }

    #[test]
    fn long_snapshots_are_cut() {
        let many: Vec<Value> = std::iter::once(json!({"nodeId":"r","role":{"value":"list"},"childIds":(0..2000).map(|i| format!("c{i}")).collect::<Vec<_>>()}))
            .chain((0..2000).map(|i| json!({"nodeId":format!("c{i}"),"parentId":"r","role":{"value":"link"},"name":{"value":"some link text"},"childIds":[],"backendDOMNodeId":i+1})))
            .collect();
        let call = |_: &str, _: &str, _: Value| Ok(json!({"nodes": many}));
        let s = snapshot(page(&call), None, false, None).unwrap();
        assert!(s.len() < SNAPSHOT_MAX + 200 && s.contains("[snapshot truncated"));
    }

    #[test]
    fn click_waits_until_usable_then_uses_the_real_mouse() {
        let log = RefCell::new(vec![]);
        let tries = RefCell::new(0);
        let call = |_: &str, m: &str, p: Value| -> Result<Value, String> {
            log.borrow_mut().push((m.to_string(), p.clone()));
            Ok(plain(m, &p, &|f| {
                if f.contains("still moving") {
                    *tries.borrow_mut() += 1;
                    return json!(if *tries.borrow() < 3 { "disabled" } else { "" });
                }
                json!("<button>")
            }))
        };
        let o = ClickOpts {
            double: true,
            modifiers: vec!["Shift".into()],
            ..Default::default()
        };
        assert_eq!(
            click(page(&call), "e12", &o).unwrap(),
            "clicked <button> [ref=e12]"
        );
        assert_eq!(*tries.borrow(), 3);
        let log = log.borrow();
        let m: Vec<_> = log
            .iter()
            .filter(|(m, _)| m == "Input.dispatchMouseEvent")
            .map(|x| &x.1)
            .collect();
        assert_eq!(m.len(), 5);
        assert_eq!(
            (m[1]["x"].as_f64(), m[1]["y"].as_f64()),
            (Some(20.0), Some(30.0))
        );
        assert_eq!(
            (&m[4]["clickCount"], &m[4]["modifiers"]),
            (&json!(2), &json!(8))
        );
    }

    #[test]
    fn covered_disabled_and_missing_elements_are_not_clicked() {
        let clicked = RefCell::new(false);
        for (state, hit, want) in [("", 99, "covered by <div>"), ("disabled", 12, "disabled")] {
            let call = |_: &str, m: &str, p: Value| -> Result<Value, String> {
                if m.starts_with("Input.") {
                    *clicked.borrow_mut() = true;
                }
                if m == "DOM.getNodeForLocation" {
                    return Ok(json!({"backendNodeId": hit}));
                }
                Ok(plain(m, &p, &|f| {
                    json!(if f.contains("still moving") {
                        state
                    } else {
                        "covered by <div>"
                    })
                }))
            };
            let o = ClickOpts {
                timeout_ms: Some(50),
                ..Default::default()
            };
            let e = click(page(&call), "e12", &o).unwrap_err();
            assert!(e.contains(want), "{e}");
        }
        assert!(!*clicked.borrow());
        let gone = |_: &str, _: &str, _: Value| -> Result<Value, String> {
            Err("No node with given id found".into())
        };
        let e = click(page(&gone), "e12", &ClickOpts::default()).unwrap_err();
        assert!(e.starts_with("ref e12 is stale"), "{e}");
        assert!(click(page(&gone), "bogus", &ClickOpts::default())
            .unwrap_err()
            .contains("not a ref"));
        let closed =
            |_: &str, _: &str, _: Value| -> Result<Value, String> { Err("unknown tab".into()) };
        assert_eq!(hover(page(&closed), "e12").unwrap_err(), "unknown tab");
    }

    #[test]
    fn locators_must_mean_one_element() {
        let call = |_: &str, m: &str, p: Value| -> Result<Value, String> {
            if m == "Accessibility.queryAXTree" {
                assert_eq!(p["role"], "button");
                return Ok(json!({"nodes":[
                    {"name":{"value":"Save"},"backendDOMNodeId":12},
                    {"name":{"value":"Save as"},"backendDOMNodeId":13}]}));
            }
            Ok(plain(m, &p, &|f| {
                json!(if f.contains("still moving") {
                    ""
                } else {
                    "<button>"
                })
            }))
        };
        let p = page(&call);
        let one = |t: &str| click(p, t, &ClickOpts::default());
        assert!(one("button \"Save\"").unwrap().contains("[ref=e12]"));
        let e = one("role=button[name=save]").unwrap_err();
        assert!(
            e.contains("matches 2 elements") && e.contains("nth=1"),
            "{e}"
        );
        assert!(expect(p, Some("role=button"), "count", Some("2"), Some(0)).is_ok());
        assert!(expect(p, Some("role=button"), "count", Some("3"), Some(0))
            .unwrap_err()
            .contains("matches 2"));
    }

    #[test]
    fn bad_arguments_fail_before_anything_is_sent() {
        let none = |_: &str, m: &str, _: Value| -> Result<Value, String> { panic!("sent {m}") };
        let p = page(&none);
        let f = |v: Value| serde_json::from_value::<Field>(v);
        assert!(f(json!({"ref":"e1","bogus":1})).is_err());
        let both = [f(json!({"ref":"e1","text":"a","checked":true})).unwrap()];
        assert!(fill_form(p, &both, false)
            .unwrap_err()
            .contains("exactly one"));
        assert!(fill_form(p, &[], false).is_err());
        assert!(scroll(p, None, 0.0, 0.0).is_err());
        assert!(find_text(p, "").is_err());
        assert!(press_key(p, "Nope", None).is_err());
        let own = std::env::temp_dir().join(format!("flux-up-{}", std::process::id()));
        std::fs::create_dir_all(&own).unwrap();
        let secret = own.join("cookies.db");
        std::fs::write(&secret, "x").unwrap();
        assert!(upload(p, None, &[], &own).is_err());
        for (f, why) in [
            ("relative.txt".to_string(), "absolute path"),
            (r"\\192.0.2.1\share\a.txt".into(), "drive of this computer"),
            (r"\\?\C:\a.txt".into(), "drive of this computer"),
            ("//192.0.2.1/share/a.txt".into(), "drive of this computer"),
            (secret.display().to_string(), "Flux itself"),
        ] {
            let e = upload(p, None, &[f], &own).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        std::fs::remove_dir_all(&own).unwrap();
        let e = type_text(p, Some("e1"), &"x".repeat(SLOW_MAX + 1), true, false).unwrap_err();
        assert!(e.contains("nothing was typed"), "{e}");
        assert!(wait_for(p, None, None, false, Some(100)).is_err());
        assert!(expect(p, None, "visible", None, None).is_err());
        assert!(expect(p, Some("e1"), "text", None, None).is_err());
        assert!(expect(p, Some("e1"), "shiny", None, None).is_err());
        assert!(emulate(
            p,
            &Emulate {
                latitude: Some(1.0),
                ..Default::default()
            }
        )
        .is_err());
        assert!(expect(p, None, "url", Some("*u*"), Some(0)).is_ok());
    }

    /// An element in another site's frame. Returns what was pressed there.
    fn frame_keys(answer: &str) -> (Result<String, String>, Vec<String>) {
        let log = RefCell::new(vec![]);
        let info = || Ok(json!({"frames":[{"n":2,"id":"F","session":"S","parent":""}]}));
        let call = |_: &str, m: &str, p: Value| -> Result<Value, String> {
            if m.starts_with("Input.") {
                log.borrow_mut()
                    .push(p["type"].as_str().unwrap_or("").to_string());
            }
            if m == "DOM.getBoxModel" {
                return Ok(json!({"model":{"content":[0,0,300,0,300,200,0,200]}}));
            }
            Ok(plain(m, &p, &|f| {
                json!(if f.contains("hasFocus") { answer } else { "" })
            }))
        };
        let p = Page {
            call: &call,
            info: &info,
            began: false,
        };
        let r = press_key(p, "Enter", Some("f2e12"));
        (r, log.into_inner())
    }

    #[test]
    fn keys_do_not_click_buttons_in_frames() {
        let (r, sent) = frame_keys("other");
        assert!(r.unwrap_err().contains("use click"));
        assert!(sent.is_empty(), "{sent:?}");
        let (r, sent) = frame_keys("here");
        assert!(
            r.is_ok() && !sent.iter().any(|t| t.starts_with("mouse")),
            "{sent:?}"
        );
        let (r, sent) = frame_keys("text");
        assert!(
            r.is_ok() && sent.iter().any(|t| t == "mousePressed"),
            "{sent:?}"
        );
    }

    #[test]
    fn a_dialog_ends_the_wait_for_a_page() {
        let none = |_: &str, m: &str, _: Value| -> Result<Value, String> { panic!("sent {m}") };
        let why = "the page opened a confirm dialog: \"Leave?\". Answer it with handle_dialog, then go on";
        let info = || Ok(json!({"loading": true, "dialog": why}));
        let p = Page {
            call: &none,
            info: &info,
            began: false,
        };
        let from = Instant::now();
        assert_eq!(wait_load(p, None, false).unwrap_err(), why);
        assert!(from.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn refs_end_with_their_document() {
        let info = || Ok(json!({"doc": 3, "refs": 2}));
        let call = |_: &str, m: &str, p: Value| Ok(plain(m, &p, &|_| json!("")));
        let p = Page {
            call: &call,
            info: &info,
            began: false,
        };
        let e = click(p, "e12", &ClickOpts::default()).unwrap_err();
        assert!(e.starts_with("ref e12 is stale"), "{e}");
        // Removed from the page, but still known to the engine.
        let gone = |_: &str, m: &str, p: Value| {
            Ok(plain(m, &p, &|f| {
                json!(if f.contains("still moving") {
                    "gone"
                } else {
                    ""
                })
            }))
        };
        let from = Instant::now();
        let e = click(page(&gone), "e12", &ClickOpts::default()).unwrap_err();
        assert!(
            e.starts_with("ref e12 is stale") && from.elapsed() < WAIT,
            "{e}"
        );
    }

    #[test]
    fn waiting() {
        let say = |v: bool| move |_: &str, _: &str, _: Value| Ok(json!({"result":{"value":v}}));
        let (yes, no) = (say(true), say(false));
        assert!(wait_for(page(&yes), Some("x"), None, false, Some(100)).is_ok());
        assert!(wait_for(page(&no), Some("x"), None, true, Some(100)).is_ok());
        assert!(wait_for(page(&no), None, Some("#a"), false, Some(100))
            .unwrap_err()
            .contains("timed out"));
    }
}
