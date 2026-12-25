//! Tools for the browser itself (bookmarks, history, downloads, tabs, settings, extensions, window) and
//! the extra page controls. Everything goes through `Api`, so argument handling is testable without a browser.
use crate::{opt_s, s, untrusted};
use serde_json::{json, Value};

/// One automation request -> reply (`ok` already checked).
pub type Api<'a> = &'a dyn Fn(Value) -> Result<Value, String>;
type Text = Result<String, String>;

const LIST_MAX: u64 = 200;
/// Settings that redirect traffic or weaken protection: `confirm:true` needed.
const SENSITIVE: [&str; 5] = ["proxy", "shields", "privacy", "https_upgrade", "search_url"];
/// Never changed over automation (Flux refuses them too).
const LOCKED: [&str; 2] = ["developer_mode", "developer"];

fn confirm(a: &Value, what: &str) -> Result<(), String> {
    if a["confirm"] == true {
        Ok(())
    } else {
        Err(format!("{what}; pass confirm:true to proceed"))
    }
}

fn state(api: Api) -> Result<Value, String> {
    Ok(api(json!({"cmd":"get_state"}))?["state"].clone())
}

/// Send an IPC command; answer with `ok`.
fn run(api: Api, req: Value, ok: &str) -> Text {
    api(req).map(|_| ok.to_string())
}

/// A page-control flow; its reply carries the text.
fn flow(api: Api, req: Value) -> Text {
    Ok(api(req)?["text"].as_str().unwrap_or("").to_string())
}

fn action<'a>(a: &'a Value, allowed: &[&str]) -> Result<&'a str, String> {
    let v = s(a, "action")?;
    if allowed.contains(&v) {
        Ok(v)
    } else {
        Err(format!(
            "unknown action '{v}' (use {})",
            allowed.join(" | ")
        ))
    }
}

/// `tab_ids`, or `[tab_id]`.
fn ids(a: &Value) -> Result<Value, String> {
    match a["tab_ids"].as_array() {
        Some(v) if !v.is_empty() && v.iter().all(Value::is_string) => Ok(a["tab_ids"].clone()),
        _ => Ok(json!([s(a, "tab_id")?])),
    }
}

/// Copy of the listed keys that are present.
fn pick(into: &mut Value, a: &Value, keys: &[&str]) {
    for k in keys {
        if !a[*k].is_null() {
            into[*k] = a[*k].clone();
        }
    }
}

/// Entries whose title or url contain `query`, without icons, newest first.
fn search(list: &Value, a: &Value) -> Text {
    let q = opt_s(a, "query")?.unwrap_or("").to_lowercase();
    let limit = a["limit"].as_u64().unwrap_or(50).clamp(1, LIST_MAX) as usize;
    let mut hits: Vec<Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| {
            ["title", "url"]
                .iter()
                .any(|k| e[*k].as_str().unwrap_or("").to_lowercase().contains(&q))
        })
        .cloned()
        .collect();
    let at = |e: &Value| e["at"].as_i64().or(e["created_at"].as_i64()).unwrap_or(0);
    hits.sort_by_key(|e| std::cmp::Reverse(at(e)));
    let total = hits.len();
    hits.truncate(limit);
    for h in &mut hits {
        if let Some(o) = h.as_object_mut() {
            o.remove("favicon");
        }
    }
    Ok(format!(
        "{total} match(es), showing {}\n{}",
        hits.len(),
        untrusted(serde_json::to_string_pretty(&hits).unwrap())
    ))
}

fn bookmarks(a: &Value, api: Api) -> Text {
    match action(a, &["list", "add", "toggle", "remove"])? {
        "list" => search(&state(api)?["bookmarks"], a),
        "toggle" => run(
            api,
            json!({"cmd":"toggle_bookmark","id":s(a,"tab_id")?}),
            "bookmark toggled",
        ),
        "add" => {
            let tab = s(a, "tab_id")?;
            let st = state(api)?;
            let url = st["tabs"]
                .as_array()
                .and_then(|t| t.iter().find(|t| t["id"] == tab))
                .ok_or("unknown tab")?["url"]
                .clone();
            let list = st["bookmarks"].as_array().cloned().unwrap_or_default();
            if list.iter().any(|b| b["url"] == url) {
                return Ok("already bookmarked".into());
            }
            let toggle = json!({"cmd":"toggle_bookmark","id":tab});
            api(toggle.clone())?;
            // The stored URL can differ from the tab's (credentials stripped): undo a removal.
            let now = state(api)?["bookmarks"].as_array().map_or(0, Vec::len);
            if now < list.len() {
                api(toggle)?;
                return Ok("already bookmarked".into());
            }
            Ok("bookmarked".into())
        }
        _ => run(
            api,
            json!({"cmd":"remove_bookmark","id":s(a,"bookmark_id")?}),
            "bookmark removed",
        ),
    }
}

fn history(a: &Value, api: Api) -> Text {
    match action(a, &["search", "clear"])? {
        "search" => search(&state(api)?["history"], a),
        _ => {
            let range = s(a, "range")?;
            if !["last_hour", "last_day", "all"].contains(&range) {
                return Err("range must be last_hour | last_day | all".into());
            }
            confirm(a, "clearing history cannot be undone")?;
            run(
                api,
                json!({"cmd":"clear_browsing_data","range":range,"history":true,"downloads":false,"cookies":false,"cache":false}),
                "history cleared",
            )
        }
    }
}

fn downloads(a: &Value, api: Api) -> Text {
    let act = action(
        a,
        &[
            "list", "open", "show", "pause", "resume", "cancel", "remove", "clear",
        ],
    )?;
    match act {
        "list" => {
            let v = api(json!({"cmd":"downloads_list"})).map_err(|e| {
                if e.contains("unknown variant") {
                    "this Flux build cannot list downloads over automation yet".into()
                } else {
                    e
                }
            })?;
            Ok(untrusted(
                serde_json::to_string_pretty(&v["items"]).unwrap(),
            ))
        }
        "clear" => run(
            api,
            json!({"cmd":"downloads_clear"}),
            "download list cleared",
        ),
        _ => {
            let id = a["id"].as_u64().ok_or("missing integer argument 'id'")?;
            if act == "open" {
                confirm(
                    a,
                    "opening a downloaded file can run a program from the web",
                )?;
            }
            if act == "cancel" {
                confirm(a, "cancelling discards the partial download")?;
            }
            run(
                api,
                json!({"cmd":"download_action","id":id,"action":act}),
                "done",
            )
        }
    }
}

fn tab_action(a: &Value, api: Api) -> Text {
    let act = action(
        a,
        &[
            "mute",
            "unmute",
            "pin",
            "unpin",
            "duplicate",
            "move",
            "rename",
            "reopen_closed",
            "hard_reload",
            "zoom_in",
            "zoom_out",
            "zoom_reset",
        ],
    )?;
    let new_tab = |req: Value| -> Text {
        let v = api(req)?;
        Ok(format!(
            "tab_id: {}",
            v["active_tab_id"].as_str().unwrap_or("")
        ))
    };
    match act {
        "mute" | "unmute" => run(
            api,
            json!({"cmd":"mute_tabs","ids":ids(a)?,"muted":act=="mute"}),
            "done",
        ),
        "pin" | "unpin" => run(
            api,
            json!({"cmd":"pin_tabs","ids":ids(a)?,"pinned":act=="pin"}),
            "done",
        ),
        // Duplicating does not activate the copy: find it by comparing tab lists.
        "duplicate" => {
            let ids = ids(a)?;
            let tab_ids = || -> Result<Vec<String>, String> {
                Ok(state(api)?["tabs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|t| t["id"].as_str().map(String::from))
                    .collect())
            };
            let before = tab_ids()?;
            api(json!({"cmd":"duplicate_tabs","ids":ids}))?;
            let new: Vec<String> = tab_ids()?
                .into_iter()
                .filter(|t| !before.contains(t))
                .collect();
            if new.is_empty() {
                return Err("no tab was duplicated (unknown tab id?)".into());
            }
            Ok(format!("tab_id: {}", new.join(", ")))
        }
        "reopen_closed" => new_tab(json!({"cmd":"reopen_closed"})),
        "move" => {
            let index = a["index"]
                .as_u64()
                .ok_or("missing integer argument 'index'")?;
            let mut r = json!({"cmd":"move_tab","id":s(a,"tab_id")?,"index":index});
            // Absent = keep the group; null or "" = ungroup.
            if a.get("group_id").is_some() {
                r["group_id"] = json!(opt_s(a, "group_id")?);
            }
            run(api, r, "moved")
        }
        "rename" => run(
            api,
            json!({"cmd":"rename_tab","id":s(a,"tab_id")?,"title":opt_s(a,"title")?}),
            "renamed",
        ),
        "hard_reload" => run(
            api,
            json!({"cmd":"reload","id":s(a,"tab_id")?,"hard":true}),
            "reloading without cache",
        ),
        _ => {
            let step = match act {
                "zoom_in" => 1,
                "zoom_out" => -1,
                _ => 0,
            };
            run(
                api,
                json!({"cmd":"page_zoom","id":s(a,"tab_id")?,"step":step}),
                "zoom updated",
            )
        }
    }
}

fn groups(a: &Value, api: Api) -> Text {
    let act = action(a, &["update", "delete"])?;
    let id = s(a, "group_id")?;
    if act == "update" {
        let mut r = json!({"cmd":"update_group","id":id});
        pick(&mut r, a, &["name", "color", "collapsed", "index"]);
        return run(api, r, "group updated");
    }
    let close = a["close_tabs"].as_bool().unwrap_or(false);
    if close {
        confirm(a, "this closes every tab of the group")?;
    }
    run(
        api,
        json!({"cmd":"delete_group","id":id,"close_tabs":close}),
        "group deleted",
    )
}

fn workspaces(a: &Value, api: Api) -> Text {
    let act = action(a, &["rename", "delete"])?;
    let id = s(a, "workspace_id")?;
    if act == "rename" {
        return run(
            api,
            json!({"cmd":"update_workspace","id":id,"name":s(a,"name")?}),
            "workspace renamed",
        );
    }
    confirm(a, "deleting a workspace closes its tabs")?;
    run(
        api,
        json!({"cmd":"delete_workspace","id":id}),
        "workspace deleted",
    )
}

fn settings(a: &Value, api: Api) -> Text {
    if action(a, &["get", "set"])? == "get" {
        return Ok(serde_json::to_string_pretty(&state(api)?["settings"]).unwrap());
    }
    let patch = a["settings"]
        .as_object()
        .filter(|p| !p.is_empty())
        .ok_or("pass 'settings' as a non-empty object with only the keys to change")?;
    if let Some(k) = LOCKED.iter().find(|k| patch.contains_key(**k)) {
        return Err(format!("setting '{k}' cannot be changed over automation"));
    }
    if let Some(k) = SENSITIVE.iter().find(|k| patch.contains_key(**k)) {
        confirm(a, &format!("changing '{k}' affects privacy or traffic"))?;
    }
    run(
        api,
        json!({"cmd":"set_settings","settings":patch}),
        "settings updated",
    )
}

fn extensions(a: &Value, api: Api) -> Text {
    let act = action(a, &["list", "enable", "disable", "pin", "unpin", "install"])?;
    match act {
        "list" => {
            let st = state(api)?;
            let list: Vec<Value> = st["extensions"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| json!({"id":e["id"],"name":e["name"],"version":e["version"],"enabled":e["enabled"],"pinned":e["pinned"],"compat":e["compat"]}))
                .collect();
            Ok(untrusted(serde_json::to_string_pretty(&list).unwrap()))
        }
        "install" => {
            let input = s(a, "input")?;
            confirm(a, "installing an extension gives it access to web pages")?;
            run(
                api,
                json!({"cmd":"ext_install_store","input":input}),
                "download started; the user must approve the permission review in Flux before it is installed",
            )
        }
        "enable" | "disable" => run(
            api,
            json!({"cmd":"ext_set_enabled","id":s(a,"extension_id")?,"enabled":act=="enable"}),
            "done",
        ),
        _ => run(
            api,
            json!({"cmd":"ext_pin","id":s(a,"extension_id")?,"pinned":act=="pin"}),
            "done",
        ),
    }
}

fn window(a: &Value, api: Api) -> Text {
    let act = action(
        a,
        &[
            "minimize",
            "maximize",
            "restore",
            "fullscreen",
            "exit_fullscreen",
            "show",
            "hide",
            "resize",
        ],
    )?;
    if act == "resize" {
        let n = |k: &str| {
            a[k].as_u64()
                .ok_or(format!("missing integer argument '{k}'"))
        };
        let (w, h) = (n("width")?, n("height")?);
        return run(
            api,
            json!({"cmd":"window_size","width":w,"height":h}),
            "window resized; for exact page sizes and phones use set_emulation",
        );
    }
    if act == "show" || act == "hide" {
        return run(api, json!({"cmd":"window","action":act}), "done");
    }
    if act == "minimize" {
        return run(
            api,
            json!({"cmd":"window","action":"minimize"}),
            "minimized",
        );
    }
    let w = state(api)?["window"].clone();
    let (key, want, req) = match act {
        "maximize" | "restore" => (
            "maximized",
            act == "maximize",
            json!({"cmd":"window","action":"toggle_maximize"}),
        ),
        _ => (
            "fullscreen",
            act == "fullscreen",
            json!({"cmd":"toggle_fullscreen"}),
        ),
    };
    if w[key].as_bool() == Some(want) {
        return Ok("already so".into());
    }
    run(api, req, "done")
}

fn find_in_page(a: &Value, api: Api) -> Text {
    let (tab, text) = (s(a, "tab_id")?, s(a, "text")?);
    let found = flow(api, json!({"cmd":"find_text","id":tab,"text":text}))?;
    if a["highlight"] == true {
        api(json!({"cmd":"find","id":tab,"text":text,"forward":true}))?;
    }
    Ok(untrusted(found))
}

fn page(name: &str, a: &Value, api: Api) -> Text {
    let tab = s(a, "tab_id")?;
    let req = match name {
        "hover" => json!({"cmd":"hover","id":tab,"ref":s(a,"ref")?}),
        "scroll" => {
            let mut r = json!({"cmd":"scroll","id":tab});
            pick(&mut r, a, &["ref", "dx", "dy"]);
            r
        }
        "drag" => json!({"cmd":"drag","id":tab,"from":s(a,"from_ref")?,"to":s(a,"to_ref")?}),
        "select_option" => {
            let values = match &a["value"] {
                Value::Array(v) if !v.is_empty() && v.iter().all(Value::is_string) => {
                    a["value"].clone()
                }
                _ => json!([s(a, "value")?]),
            };
            json!({"cmd":"select_option","id":tab,"ref":s(a,"ref")?,"values":values})
        }
        _ => {
            if !a["fields"].as_array().is_some_and(|f| !f.is_empty()) {
                return Err("'fields' must be a non-empty array".into());
            }
            json!({"cmd":"fill_form","id":tab,"fields":a["fields"],"submit":a["submit"].as_bool().unwrap_or(false)})
        }
    };
    flow(api, req)
}

/// `None` = not one of these tools.
pub fn call(name: &str, a: &Value, api: Api) -> Option<Text> {
    Some(match name {
        "hover" | "scroll" | "drag" | "select_option" | "fill_form" => page(name, a, api),
        "find_in_page" => find_in_page(a, api),
        "bookmarks" => bookmarks(a, api),
        "history" => history(a, api),
        "downloads" => downloads(a, api),
        "tab_action" => tab_action(a, api),
        "groups" => groups(a, api),
        "workspaces" => workspaces(a, api),
        "settings" => settings(a, api),
        "extensions" => extensions(a, api),
        "window" => window(a, api),
        _ => return None,
    })
}

pub fn tools() -> Vec<Value> {
    use crate::tool;
    let st = || json!({"type":"string"});
    let int = || json!({"type":"integer"});
    let num = || json!({"type":"number"});
    let flag = || json!({"type":"boolean"});
    let tab = || json!({"type":"string","description":"Tab id from open_tab/list_tabs"});
    let tabs = || json!({"type":"array","items":{"type":"string"},"description":"Tab ids"});
    let r = || json!({"type":"string","description":crate::REF});
    let snap =
        || json!({"type":"boolean","description":"Also return a snapshot of the page afterwards"});
    let acts = |v: &[&str]| json!({"type":"string","enum":v});
    vec![
        tool("hover", "Move the real mouse over an element (opens hover menus and tooltips).", json!({"tab_id":tab(),"ref":r(),"snapshot":snap()}), &["tab_id","ref"]),
        tool("scroll", "Scroll: ref alone brings the element into view; dx/dy (CSS px, positive = right/down) turn the mouse wheel over ref, or over the middle of the page.", json!({"tab_id":tab(),"ref":r(),"dx":num(),"dy":num(),"snapshot":snap()}), &["tab_id"]),
        tool("select_option", "Choose in a <select> by value or visible text; an array for a multiple choice one.", json!({"tab_id":tab(),"ref":r(),"value":{"type":["string","array"],"items":{"type":"string"}},"snapshot":snap()}), &["tab_id","ref","value"]),
        tool("drag", "Drag one element onto another (sliders, sortable lists, HTML5 drag and drop).", json!({"tab_id":tab(),"from_ref":r(),"to_ref":r(),"snapshot":snap()}), &["tab_id","from_ref","to_ref"]),
        tool("fill_form", "Fill one or more fields. Each field: {ref (or locator, such as label=Email), one of text (replaces the content; dates as 2026-12-31) | option (<select>) | checked (checkbox, radio, switch)}. submit:true presses Enter on the last field. At most 30 fields.", json!({"tab_id":tab(),"fields":{"type":"array","items":{"type":"object","properties":{"ref":r(),"text":st(),"option":st(),"checked":flag()},"required":["ref"]}},"submit":flag(),"snapshot":snap()}), &["tab_id","fields"]),
        tool("find_in_page", "Count matches of a text in the page's visible text (case-insensitive) with snippets. highlight:true also highlights them in the window.", json!({"tab_id":tab(),"text":st(),"highlight":flag()}), &["tab_id","text"]),
        tool("bookmarks", "list (query?, limit?), add / toggle the tab's page (tab_id), remove (bookmark_id).", json!({"action":acts(&["list","add","toggle","remove"]),"tab_id":tab(),"bookmark_id":st(),"query":st(),"limit":int()}), &["action"]),
        tool("history", "search (query?, limit?), or clear (range, confirm:true). Temporary-session visits are never recorded.", json!({"action":acts(&["search","clear"]),"query":st(),"limit":int(),"range":acts(&["last_hour","last_day","all"]),"confirm":flag()}), &["action"]),
        tool("downloads", "list, open (confirm:true), show in folder, pause, resume, cancel (confirm:true), remove from list, clear the list. id = download id.", json!({"action":acts(&["list","open","show","pause","resume","cancel","remove","clear"]),"id":int(),"confirm":flag()}), &["action"]),
        tool("tab_action", "mute/unmute, pin/unpin, duplicate (tab_id or tab_ids); move (tab_id, index in the whole tab order, group_id? - empty = ungroup); rename (tab_id, title - empty = page title); reopen_closed; hard_reload, zoom_in, zoom_out, zoom_reset (tab_id).", json!({"action":acts(&["mute","unmute","pin","unpin","duplicate","move","rename","reopen_closed","hard_reload","zoom_in","zoom_out","zoom_reset"]),"tab_id":tab(),"tab_ids":tabs(),"index":int(),"group_id":st(),"title":st()}), &["action"]),
        tool("groups", "update (name?, color?, collapsed?, index?) or delete a tab group (close_tabs:true also needs confirm:true). Create with create_group.", json!({"action":acts(&["update","delete"]),"group_id":st(),"name":st(),"color":st(),"collapsed":flag(),"index":int(),"close_tabs":flag(),"confirm":flag()}), &["action","group_id"]),
        tool("workspaces", "rename (name) or delete (confirm:true; closes its tabs) a workspace.", json!({"action":acts(&["rename","delete"]),"workspace_id":st(),"name":st(),"confirm":flag()}), &["action","workspace_id"]),
        tool("settings", "get all settings, or set a partial object. proxy, shields, privacy, https_upgrade and search_url need confirm:true. the developer switches cannot be changed.", json!({"action":acts(&["get","set"]),"settings":{"type":"object"},"confirm":flag()}), &["action"]),
        tool("extensions", "list, enable, disable, pin, unpin (extension_id), or install from the Chrome Web Store (input = link or id, confirm:true; the user still approves the permission review in Flux).", json!({"action":acts(&["list","enable","disable","pin","unpin","install"]),"extension_id":st(),"input":st(),"confirm":flag()}), &["action"]),
        tool("window", "Minimize, maximize, restore, enter or leave full screen, or resize the browser window (resize needs width and height). show and hide: a browser started with headless:true goes on screen or away again.", json!({"action":acts(&["minimize","maximize","restore","fullscreen","exit_fullscreen","resize","show","hide"]),"width":int(),"height":int()}), &["action"]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn go(name: &str, a: Value) -> (Text, Vec<Value>) {
        let sent = RefCell::new(vec![]);
        let api = |req: Value| -> Result<Value, String> {
            sent.borrow_mut().push(req.clone());
            Ok(if req["cmd"] == "get_state" {
                json!({"state":{
                    "tabs":[{"id":"t","url":"https://a.example/"}],
                    "bookmarks":[{"id":"b","url":"https://a.example/","title":"Alpha","favicon":"data:x","created_at":1}],
                    "history":[{"id":"1","url":"https://a.example/","title":"Alpha","at":1},{"id":"2","url":"https://b.example/","title":"Beta","at":2}],
                    "settings":{"theme":"system"},
                    "window":{"maximized":true,"fullscreen":false}}})
            } else {
                json!({"ok":true,"text":"t","active_tab_id":"n"})
            })
        };
        let r = call(name, &a, &api).unwrap();
        (r, sent.into_inner())
    }

    #[test]
    fn destructive_needs_confirm_and_sends_nothing() {
        for (n, a) in [
            ("history", json!({"action":"clear","range":"all"})),
            ("downloads", json!({"action":"open","id":1})),
            ("downloads", json!({"action":"cancel","id":1})),
            (
                "groups",
                json!({"action":"delete","group_id":"g","close_tabs":true}),
            ),
            ("workspaces", json!({"action":"delete","workspace_id":"w"})),
            ("extensions", json!({"action":"install","input":"abc"})),
            (
                "settings",
                json!({"action":"set","settings":{"proxy":"http://h:1"}}),
            ),
        ] {
            let (r, sent) = go(n, a.clone());
            assert!(r.unwrap_err().contains("confirm:true"), "{n} {a}");
            assert!(sent.is_empty(), "{n} {a}");
        }
        let (r, sent) = go(
            "history",
            json!({"action":"clear","range":"all","confirm":true}),
        );
        assert!(r.is_ok());
        assert_eq!(
            (sent[0]["history"] == true, sent[0]["cookies"] == false),
            (true, true)
        );
    }

    #[test]
    fn locked_settings_and_bad_arguments() {
        for k in LOCKED {
            let (r, sent) = go(
                "settings",
                json!({"action":"set","settings":{k:true},"confirm":true}),
            );
            assert!(r.unwrap_err().contains(k) && sent.is_empty());
        }
        for (n, a) in [
            ("tab_action", json!({"action":"explode"})),
            ("tab_action", json!({"action":"move","tab_id":"t"})),
            ("tab_action", json!({"action":"pin"})),
            ("bookmarks", json!({})),
            ("downloads", json!({"action":"pause","id":"1"})),
            ("settings", json!({"action":"set","settings":{}})),
            ("window", json!({"action":"close"})),
            ("hover", json!({"tab_id":"t"})),
            ("drag", json!({"tab_id":"t","from_ref":"e1"})),
            ("fill_form", json!({"tab_id":"t","fields":[]})),
        ] {
            let (r, sent) = go(n, a.clone());
            assert!(r.is_err() && sent.is_empty(), "{n} {a}");
        }
        assert!(call("nope", &json!({}), &|_| Ok(json!({}))).is_none());
    }

    #[test]
    fn requests_and_lists() {
        let (_, s1) = go(
            "tab_action",
            json!({"action":"move","tab_id":"t","index":2,"group_id":""}),
        );
        assert_eq!(
            s1[0],
            json!({"cmd":"move_tab","id":"t","index":2,"group_id":null})
        );
        let (_, s2) = go("tab_action", json!({"action":"zoom_reset","tab_id":"t"}));
        assert_eq!(s2[0]["step"], 0);
        let (r, s3) = go("bookmarks", json!({"action":"add","tab_id":"t"}));
        assert_eq!((r.unwrap().as_str(), s3.len()), ("already bookmarked", 1));
        let (r, _) = go("history", json!({"action":"search","query":"bet"}));
        let r = r.unwrap();
        assert!(
            r.starts_with("1 match") && r.contains("Beta") && r.contains("untrusted page content")
        );
        let (r, _) = go("bookmarks", json!({"action":"list"}));
        assert!(!r.unwrap().contains("data:x"));
        // maximize is idempotent: already maximized sends nothing but the state read
        let (_, s4) = go("window", json!({"action":"maximize"}));
        assert_eq!(s4.len(), 1);
        let (_, s5) = go("window", json!({"action":"fullscreen"}));
        assert_eq!(s5[1], json!({"cmd":"toggle_fullscreen"}));
    }
}
