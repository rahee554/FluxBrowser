//! `run_script`: a whole test in one call (docs/decisions/OD-032, docs/MCP.md "Tests as scripts").
//! The script runs in a hidden helper of the browser that can reach nothing (run.js). This side asks it for its next
//! steps, does each as an ordinary agent command, and brings the answers back.
use crate::{api, cmd, summary, truncate, untrusted, MAX_PICTURES};
use serde_json::{json, Value};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const HELPER: &str = include_str!("run.js");
const LATE: &str = "the script took longer than its timeout_ms";
const MAX_SCRIPT: usize = 256 * 1024;
/// Steps of one script that may be under way at once: those that do something, and all together.
const MOST_AT_ONCE: usize = 16;
const MOST_WITH_WAITS: usize = 64;
/// How long a run that ends waits for a step that is still changing something.
const LAST_STEPS: Duration = Duration::from_secs(3);

/// Steps that only wait. They must not keep the step they wait for from starting.
fn waits(op: &str) -> bool {
    matches!(
        op,
        "sleep" | "wait_for" | "net_wait_for" | "expect" | "wait_load"
    )
}

/// What a script may do. Everything else is refused, also what a later Flux adds: settings, extensions, profiles,
/// passwords, exports and deleting stay single calls that the user can see.
const ALLOWED: [&str; 35] = [
    "new_tab",
    "navigate",
    "reload",
    "back",
    "forward",
    "close_tabs",
    "wait_load",
    "get_state",
    "click",
    "type",
    "press_key",
    "hover",
    "scroll",
    "drag",
    "select_option",
    "fill_form",
    "mouse",
    "wait_for",
    "net_wait_for",
    "expect",
    "eval",
    "eval_on",
    "snapshot",
    "capture",
    "console_logs",
    "net_capture",
    "net_list",
    "net_get",
    "handle_dialog",
    "emulate",
    "page_info",
    "find_text",
    "highlight",
    "locator",
    "sleep",
];

/// Run something in the helper. `until`: a loop without end is stopped then.
fn eval(host: &Value, script: String, until: Instant) -> Result<Value, String> {
    let ms = until
        .saturating_duration_since(Instant::now())
        .as_millis()
        .max(1) as u64;
    let mut v =
        api(json!({"cmd":"script_host","op":"eval","host":host,"script":script,"timeout_ms":ms}))
            .map_err(|e| match Instant::now() > until {
            true => LATE.into(),
            false => e,
        })?;
    Ok(v["result"].take())
}

/// One step. Pictures stay on this side; the script gets their number.
fn step(op: &str, args: &Value, pictures: &mpsc::Sender<Value>) -> Result<Value, String> {
    if !ALLOWED.contains(&op) {
        return Err(format!("a script cannot use '{op}'"));
    }
    if op == "sleep" {
        let ms = args["ms"].as_f64().unwrap_or(0.0).clamp(0.0, 60_000.0);
        std::thread::sleep(Duration::from_micros((ms * 1000.0) as u64));
        return Ok(Value::Null);
    }
    let mut args = args.clone();
    // undefined is not in JSON, but null is, and it means the same here.
    if let Some(o) = args.as_object_mut() {
        o.retain(|_, v| !v.is_null());
        o.remove("cmd");
        o.remove("include_secrets");
        if op == "capture" {
            o.insert("save".into(), json!(false));
        }
    }
    let isolated = args["mode"] == "isolated";
    let mut v = cmd(op, args)?;
    Ok(match op {
        "get_state" => summary(&v["state"])["tabs"].take(),
        "eval" | "eval_on" => v["result"].take(),
        "capture" => {
            let _ = pictures.send(v["data"].take());
            Value::Null
        }
        "net_wait_for" => v["entry"].take(),
        "new_tab" => {
            // Not a session that was there before, and not the user's first one made on the way.
            let made = if isolated {
                v["new_session"].take()
            } else {
                Value::Null
            };
            json!({"tab_id": v["tab_id"], "made": made})
        }
        _ if v["text"].is_string() => v["text"].take(),
        _ => {
            if let Some(o) = v.as_object_mut() {
                o.remove("ok");
            }
            v
        }
    })
}

/// Closes the helper however the run ends.
struct Helper(Value);
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = api(json!({"cmd":"script_host","op":"close","host":self.0}));
    }
}

/// The helper starts with an empty page. Its own has the title below.
fn helper() -> Result<Helper, String> {
    let h = Helper(api(json!({"cmd":"script_host","op":"open"}))?["host"].clone());
    let until = Instant::now() + Duration::from_secs(10);
    let mut wait = 2;
    while eval(&h.0, "document.title".into(), until)? != "flux-script" {
        if Instant::now() > until {
            return Err("the script helper did not start".into());
        }
        std::thread::sleep(Duration::from_millis(wait));
        wait = (wait * 2).min(50);
    }
    eval(&h.0, HELPER.into(), until)?;
    Ok(h)
}

/// What the run left behind.
#[derive(Default)]
struct Left {
    opened: Vec<String>,
    /// Sessions that were made for them.
    made: Vec<String>,
    /// Tab of the last step.
    last: Option<String>,
    count: usize,
}

impl Left {
    fn note(&mut self, (_, op, r): &Done) {
        if let (true, Ok(v)) = (op == "new_tab", r) {
            self.opened.extend(v["tab_id"].as_str().map(String::from));
            self.made.extend(v["made"].as_str().map(String::from));
        }
    }
}

/// Close what a run opened, and delete the sessions made for it, except one that something else uses by now.
fn tidy(tabs: &[String], made: &[String]) {
    // One by one: a tab the user took over is refused, and must not keep the others open.
    for t in tabs {
        let _ = cmd("close_tabs", json!({"ids": [t]}));
    }
    if made.is_empty() {
        return;
    }
    let Ok(st) = cmd("get_state", json!({})) else {
        return;
    };
    let used = |s: &str| {
        st["state"]["tabs"]
            .as_array()
            .is_none_or(|l| l.iter().any(|t| t["session_id"] == s))
    };
    for s in made.iter().filter(|s| !used(s)) {
        let _ = cmd("delete_session", json!({"id": s}));
    }
}

fn drive(
    a: &Value,
    script: &str,
    until: Instant,
    left: &mut Left,
    pictures: &mpsc::Sender<Value>,
) -> Result<Value, String> {
    let h = helper()?;
    let start = format!("__start({}, {}, {})", json!(script), a["args"], a["tab_id"]);
    eval(&h.0, start, until)?;
    let (tx, rx) = mpsc::channel::<Done>();
    let mut going = Going {
        rx,
        doing: 0,
        waits: 0,
    };
    let r = turns(&h, until, left, pictures, &tx, &mut going);
    // The last steps end before the answer goes out, and tabs they opened are known.
    let end = Instant::now() + LAST_STEPS;
    while going.doing > 0 {
        let Some(gone) = end
            .checked_duration_since(Instant::now())
            .and_then(|t| going.next(t))
        else {
            break;
        };
        left.note(&gone);
    }
    r
}

type Done = (u64, String, Result<Value, String>);

/// Steps under way.
struct Going {
    rx: mpsc::Receiver<Done>,
    doing: usize,
    waits: usize,
}

impl Going {
    fn next(&mut self, wait: Duration) -> Option<Done> {
        let d = self.rx.recv_timeout(wait).ok()?;
        *(if waits(&d.1) {
            &mut self.waits
        } else {
            &mut self.doing
        }) -= 1;
        Some(d)
    }
    fn room(&self, op: &str) -> bool {
        self.doing + self.waits < MOST_WITH_WAITS && (waits(op) || self.doing < MOST_AT_ONCE)
    }
}

fn turns(
    h: &Helper,
    until: Instant,
    left: &mut Left,
    pictures: &mpsc::Sender<Value>,
    tx: &mpsc::Sender<Done>,
    going: &mut Going,
) -> Result<Value, String> {
    let mut answers = vec![];
    let mut waiting: Vec<Value> = vec![];
    loop {
        if Instant::now() > until {
            return Err(LATE.into());
        }
        let busy = going.doing + going.waits;
        let turn = format!("__turn({}, {})", json!(answers), busy + waiting.len() > 0);
        answers.clear();
        let r = eval(&h.0, turn, until)?;
        let mut r: Value = serde_json::from_str(r.as_str().unwrap_or(""))
            .map_err(|_| "the script helper gave no answer")?;
        if r["end"].is_object() {
            return Ok(r);
        }
        if let Value::Array(ops) = r["ops"].take() {
            waiting.extend(ops);
        }
        while let Some(i) = waiting
            .iter()
            .position(|o| going.room(o["cmd"].as_str().unwrap_or("")))
        {
            let o = waiting.remove(i);
            let (id, op) = (
                o["id"].as_u64().unwrap_or(0),
                o["cmd"].as_str().unwrap_or("").to_string(),
            );
            if let Some(t) = o["args"]["id"].as_str() {
                left.last = Some(t.into());
            }
            left.count += 1;
            *(if waits(&op) {
                &mut going.waits
            } else {
                &mut going.doing
            }) += 1;
            let (tx, pictures) = (tx.clone(), pictures.clone());
            std::thread::spawn(move || {
                let r = step(&op, &o["args"], &pictures);
                // Nobody waits any more: the run is over, and so is a tab that opened only now.
                if let Err(mpsc::SendError((_, op, Ok(v)))) = tx.send((id, op, r)) {
                    if op != "new_tab" {
                        return; // what else a script gets back is a page's word
                    }
                    let of = |k: &str| {
                        v[k].as_str()
                            .map(String::from)
                            .into_iter()
                            .collect::<Vec<_>>()
                    };
                    tidy(&of("tab_id"), &of("made"));
                }
            });
        }
        if going.doing + going.waits == 0 {
            continue;
        }
        // Not for long: the script may start new steps by itself while these are under way.
        let mut wait = Duration::from_millis(50);
        while let Some(done) = going.next(wait) {
            wait = Duration::ZERO;
            left.note(&done);
            answers.push(match done.2 {
                Ok(v) => json!({"id": done.0, "value": v}),
                Err(e) => json!({"id": done.0, "error": e}),
            });
        }
    }
}

pub fn run(a: &Value) -> crate::Out {
    let script = crate::s(a, "script")?;
    if script.len() > MAX_SCRIPT {
        return Err("the script is longer than 256 KB".into());
    }
    let limit = a["timeout_ms"]
        .as_u64()
        .unwrap_or(60_000)
        .clamp(100, 300_000);
    let from = Instant::now();
    let mut left = Left::default();
    let (tx, pictures) = mpsc::channel();
    let r = drive(
        a,
        script,
        from + Duration::from_millis(limit),
        &mut left,
        &tx,
    );
    let ms = from.elapsed().as_millis() as u64;
    let mut out = match r {
        Ok(mut r) => {
            let mut o = r["end"].take();
            o["steps"] = r["steps"].take();
            o["logs"] = r["logs"].take();
            o
        }
        Err(e) => json!({"ok": false, "error": e}),
    };
    let long = out["result"].to_string();
    if long.len() > crate::TEXT_MAX {
        out["result"] = json!(truncate(long));
    }
    out["ms"] = json!(ms);
    out["commands"] = json!(left.count);
    let mut images: Vec<Value> = pictures.try_iter().collect();
    // One picture of the failure is worth more than the last of many.
    images.truncate(MAX_PICTURES - 1);
    let failed = out["ok"] != true;
    if failed {
        let tab = out["tab_id"]
            .as_str()
            .map(String::from)
            .or(left.last.clone());
        if let Some(t) = tab {
            out["tab_id"] = json!(t);
            let logs = cmd("console_logs", json!({"id": t, "level": "error"})).ok();
            if let Some(l) = logs
                .map(|v| v["logs"].clone())
                .filter(|l| l.as_array().is_some_and(|l| !l.is_empty()))
            {
                out["page_errors"] = l;
            }
            if let Ok(v) = cmd("snapshot", json!({"id": t})) {
                out["snapshot"] = json!(truncate(v["text"].as_str().unwrap_or("").into()));
            }
            if let Ok(mut v) = cmd("capture", json!({"id": t, "jpeg": 60, "save": false})) {
                images.push(v["data"].take());
            }
        }
    }
    if a["keep_tabs"] == true {
        out["opened"] = json!(left.opened);
    } else {
        tidy(&left.opened, &left.made);
    }
    if let Some(o) = out.as_object_mut() {
        o.retain(|k, v| k == "result" || !(v.is_null() || v.as_array().is_some_and(Vec::is_empty)));
    }
    // Longer than other answers: a failure has a whole snapshot in it.
    let mut all = crate::text(untrusted(
        serde_json::to_string_pretty(&out).unwrap_or_default(),
    ))?;
    all.extend(images.into_iter().map(|d| {
        let kind = if d.as_str().is_some_and(|d| d.starts_with("iVBOR")) {
            "image/png"
        } else {
            "image/jpeg"
        };
        json!({"type":"image","data":d,"mimeType":kind})
    }));
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_held_to_pages() {
        let (tx, _rx) = mpsc::channel();
        for no in [
            "set_settings",
            "clear_browsing_data",
            "session_export",
            "cookies_list",
            "ext_install_file",
            "logins_list",
            "delete_session",
            "cdp",
            "script_host",
            "tabs_to_main",
            "",
        ] {
            assert!(
                step(no, &json!({}), &tx)
                    .unwrap_err()
                    .contains("cannot use"),
                "{no}"
            );
        }
        assert_eq!(step("sleep", &json!({"ms": 1}), &tx), Ok(Value::Null));
        // Every step the helper knows is on the list.
        for part in HELPER.split("op(\"").skip(1) {
            let name = part.split('"').next().unwrap();
            assert!(ALLOWED.contains(&name), "{name}");
        }
    }

    #[test]
    fn an_empty_or_huge_script_is_refused() {
        assert!(run(&json!({})).is_err());
        assert!(run(&json!({"script": "x".repeat(MAX_SCRIPT + 1)})).is_err());
    }
}
