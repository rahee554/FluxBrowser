//! Real-machine benchmarks (docs/PERFORMANCE.md). Needs a desktop session + WebView2. Always use release:
//!   cargo test --release -p flux --test bench -- --ignored --nocapture
//! Env: BENCH_ITERS (default 3), BENCH_TAG (file suffix). Writes benchmarks/results/<date>[-tag].md. Drives the app through the
//! automation API with a temp FLUX_DATA_DIR and fixture-server; process-tree numbers come from
//! scripts/proc-tree.ps1 (independent of the app's own browser_mem_mb, which is reported alongside).
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const FIX: &str = "http://127.0.0.1:8789";
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct Api {
    r: BufReader<TcpStream>,
    w: TcpStream,
    token: String,
}

impl Api {
    fn try_connect(dir: &Path) -> Option<Api> {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("automation.json")).ok()?)
                .ok()?;
        let s = TcpStream::connect(format!("127.0.0.1:{}", v["port"])).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(45))).ok()?;
        Some(Api {
            r: BufReader::new(s.try_clone().ok()?),
            w: s,
            token: v["token"].as_str()?.into(),
        })
    }
    /// Raw round trip: returns the reply whether ok or not.
    fn raw(&mut self, mut req: Value) -> Value {
        req["token"] = json!(self.token);
        writeln!(self.w, "{req}").unwrap();
        let mut l = String::new();
        self.r.read_line(&mut l).unwrap();
        serde_json::from_str(&l).unwrap()
    }
    fn call(&mut self, req: Value) -> Value {
        let v = self.raw(req.clone());
        assert_eq!(v["ok"], true, "{req} failed: {v}");
        v
    }
    fn open(&mut self, url: &str, mode: &str) -> String {
        self.call(json!({"cmd":"new_tab","url":url,"mode":mode}))["active_tab_id"]
            .as_str()
            .unwrap()
            .into()
    }
    /// Block until document.readyState is complete in the tab; returns elapsed since `since`.
    fn wait_loaded(&mut self, id: &str, since: Instant) -> Duration {
        loop {
            let v = self.raw(json!({"cmd":"eval","id":id,"script":"document.readyState"}));
            if v["ok"] == true && v["result"] == "complete" {
                return since.elapsed();
            }
            assert!(
                since.elapsed() < Duration::from_secs(30),
                "tab {id} never loaded"
            );
            sleep(Duration::from_millis(5));
        }
    }
    fn state(&mut self) -> Value {
        self.call(json!({"cmd":"get_state"}))["state"].clone()
    }
}

struct App {
    child: Child,
    dir: PathBuf,
}
impl App {
    fn spawn(dir: &Path) -> (App, Instant) {
        let _ = std::fs::remove_file(dir.join("automation.json"));
        let t = Instant::now();
        let child = Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DATA_DIR", dir)
            .spawn()
            .expect("spawn flux");
        (
            App {
                child,
                dir: dir.into(),
            },
            t,
        )
    }
    /// Spawn -> automation.json readable and the socket answers get_state.
    fn ready(&mut self, t: Instant) -> (Api, Duration) {
        loop {
            if let Some(mut api) = Api::try_connect(&self.dir) {
                api.state();
                return (api, t.elapsed());
            }
            assert!(
                t.elapsed() < Duration::from_secs(60),
                "automation never came up"
            );
            sleep(Duration::from_millis(5));
        }
    }
    fn pid(&self) -> u32 {
        self.child.id()
    }
    /// WM_CLOSE so the app takes its shutdown path; kill if ignored.
    fn quit(&mut self) {
        let _ = Command::new("taskkill")
            .args(["/PID", &self.pid().to_string()])
            .output();
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if self.child.try_wait().unwrap().is_some() {
                sleep(Duration::from_millis(1500)); // let msedgewebview2 children exit
                return;
            }
            sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Tree {
    n: u64,
    ws_mb: f64,
    cpu_s: f64,
}
fn tree(pid: u32) -> Tree {
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-File",
            &format!("{ROOT}/scripts/proc-tree.ps1"),
            "-RootPid",
            &pid.to_string(),
        ])
        .output()
        .expect("powershell");
    let v: Value = serde_json::from_slice(&out.stdout).expect("proc-tree json");
    Tree {
        n: v["n"].as_u64().unwrap(),
        ws_mb: v["ws_mb"].as_f64().unwrap(),
        cpu_s: v["cpu_s"].as_f64().unwrap(),
    }
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 1e5).round() / 100.0
}
fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[s.len() / 2]
}
fn range(v: &[f64]) -> String {
    let (lo, hi) = v
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), &x| (l.min(x), h.max(x)));
    format!("{lo:.1}-{hi:.1}")
}

fn tab_ids(api: &mut Api) -> Vec<String> {
    api.state()["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().into())
        .collect()
}

/// Fresh app with exactly `n` fixture tabs loaded, performance preset (no auto-suspend).
fn with_tabs(dir: &Path, n: usize, mode: &str) -> (App, Api, Vec<String>) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let (mut app, t) = App::spawn(dir);
    let (mut api, _) = app.ready(t);
    api.call(json!({"cmd":"set_settings","settings":{"perf_mode":"performance"}}));
    let mut ids = vec![];
    for i in 0..n {
        let m = if i == 0 { "isolated" } else { mode };
        let id = api.open(&format!("{FIX}/storage.html?n={i}"), m);
        api.wait_loaded(&id, Instant::now());
        ids.push(id);
    }
    // Drop the startup tab(s) so the count is exact.
    let extra: Vec<String> = tab_ids(&mut api)
        .into_iter()
        .filter(|t| !ids.contains(t))
        .collect();
    if !extra.is_empty() {
        api.call(json!({"cmd":"close_tabs","ids":extra}));
    }
    let ids = tab_ids(&mut api);
    sleep(Duration::from_secs(4)); // settle: renderer/GPU spin-up
    (app, api, ids)
}

/// (process-tree working set MB, app_mem_mb, browser_mem_mb, process count)
fn mem(app: &App, api: &mut Api) -> (f64, f64, f64, u64) {
    let tr = tree(app.pid());
    let st = api.state();
    let m = &st["metrics"];
    (
        tr.ws_mb,
        m["app_mem_mb"].as_f64().unwrap_or(f64::NAN),
        m["browser_mem_mb"].as_f64().unwrap_or(f64::NAN),
        tr.n,
    )
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --release --ignored"]
fn benchmarks() {
    // `cargo test --workspace -- --ignored` runs this in debug where timings are meaningless: skip, don't fail.
    if cfg!(debug_assertions) {
        eprintln!("skipped: benchmarks need --release");
        return;
    }
    let iters: usize = std::env::var("BENCH_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    let base = std::env::temp_dir().join(format!("flux-bench-{}", std::process::id()));
    struct Kill(Child);
    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
        }
    }
    let _k = Kill(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg("8789")
            .spawn()
            .expect("fixture-server"),
    );
    while TcpStream::connect("127.0.0.1:8789").is_err() {
        sleep(Duration::from_millis(50));
    }

    let (mut cold_ready, mut cold_tab, mut warm_ready, mut warm_tab) =
        (vec![], vec![], vec![], vec![]);
    let (mut m1, mut m10s, mut m10i) = (vec![], vec![], vec![]);
    let (mut m1_app, mut m1_br, mut m10s_br, mut m10i_br) = (vec![], vec![], vec![], vec![]);
    let (mut procs1, mut procs10s, mut procs10i) = (vec![], vec![], vec![]);
    let (mut sw, mut cpu, mut susp, mut wake) = (vec![], vec![], vec![], vec![]);

    for it in 0..iters {
        eprintln!("== iteration {}/{iters}", it + 1);
        // Cold start: empty data dir (WebView2 profile created from nothing).
        let dir = base.join("cold");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut app, t) = App::spawn(&dir);
        let (mut api, ready) = app.ready(t);
        let id = api.open(&format!("{FIX}/index.html"), "isolated");
        api.wait_loaded(&id, Instant::now());
        cold_ready.push(ms(ready));
        cold_tab.push(ms(t.elapsed()));
        sleep(Duration::from_secs(2));
        app.quit();
        // Warm start: same data dir, second launch.
        let (mut app, t) = App::spawn(&dir);
        let (mut api, ready) = app.ready(t);
        let id = api.open(&format!("{FIX}/index.html"), "isolated");
        api.wait_loaded(&id, Instant::now());
        warm_ready.push(ms(ready));
        warm_tab.push(ms(t.elapsed()));
        app.quit();

        // Memory: 1 tab.
        let (mut app, mut api, ids) = with_tabs(&base.join("m1"), 1, "shared");
        assert_eq!(ids.len(), 1);
        let (ws, a, b, n) = mem(&app, &mut api);
        m1.push(ws);
        m1_app.push(a);
        m1_br.push(b);
        procs1.push(n as f64);
        app.quit();
        // 10 tabs, one shared session.
        let (mut app, mut api, ids) = with_tabs(&base.join("m10s"), 10, "shared");
        assert_eq!(ids.len(), 10);
        let (ws, _, b, n) = mem(&app, &mut api);
        m10s.push(ws);
        m10s_br.push(b);
        procs10s.push(n as f64);
        // Tab switch: activate_tab round trip, 100 switches over the 10 tabs.
        let mut lat = vec![];
        for i in 0..100 {
            let t = Instant::now();
            api.call(json!({"cmd":"activate_tab","id":ids[i % 10]}));
            lat.push(ms(t.elapsed()));
        }
        sw.push(median(&lat));
        // Idle CPU over 10 s (tree CPU seconds delta / wall).
        let (c0, w0) = (tree(app.pid()).cpu_s, Instant::now());
        sleep(Duration::from_secs(10));
        let (c1, w1) = (tree(app.pid()).cpu_s, w0.elapsed().as_secs_f64());
        cpu.push((c1 - c0) / w1 * 100.0);
        // Suspend round trip, then wake (activate suspended tab until its page is loaded).
        let victim = ids[3].clone();
        api.call(json!({"cmd":"activate_tab","id":ids[0]}));
        let t = Instant::now();
        api.call(json!({"cmd":"suspend_tabs","ids":[victim]}));
        susp.push(ms(t.elapsed()));
        sleep(Duration::from_millis(500));
        let t = Instant::now();
        api.call(json!({"cmd":"activate_tab","id":victim}));
        wake.push(ms(api.wait_loaded(&victim, t)));
        app.quit();
        // 10 tabs, 10 isolated sessions.
        let (mut app, mut api, ids) = with_tabs(&base.join("m10i"), 10, "isolated");
        assert_eq!(ids.len(), 10);
        let (ws, _, b, n) = mem(&app, &mut api);
        m10i.push(ws);
        m10i_br.push(b);
        procs10i.push(n as f64);
        app.quit();
    }
    let _ = std::fs::remove_dir_all(&base);

    let row = |name: &str, unit: &str, v: &[f64], note: &str| {
        format!(
            "| {name} | {:.1} {unit} | {} | {note} |\n",
            median(v),
            range(v)
        )
    };
    let mut t = String::from("| Metric | Median | Range | Notes |\n|---|---|---|---|\n");
    t += &row(
        "Cold start: spawn to automation API ready",
        "ms",
        &cold_ready,
        "empty data dir",
    );
    t += &row(
        "Cold start: spawn to first tab loaded",
        "ms",
        &cold_tab,
        "ready, then new_tab fixture index.html until readyState=complete",
    );
    t += &row(
        "Warm start: spawn to automation API ready",
        "ms",
        &warm_ready,
        "same data dir, 2nd launch",
    );
    t += &row("Warm start: spawn to first tab loaded", "ms", &warm_tab, "");
    t += &row(
        "Memory, 1 tab",
        "MB",
        &m1,
        "process-tree working set: flux + msedgewebview2 descendants",
    );
    t += &row("Memory, 10 tabs, 1 shared session", "MB", &m10s, "");
    t += &row("Memory, 10 tabs, 10 isolated sessions", "MB", &m10i, "");
    t += &row(
        "Process count, 1 tab",
        "procs",
        &procs1,
        "flux + descendants",
    );
    t += &row("Process count, 10 shared", "procs", &procs10s, "");
    t += &row("Process count, 10 isolated", "procs", &procs10i, "");
    t += &row(
        "App-reported app_mem_mb, 1 tab",
        "MB",
        &m1_app,
        "metrics.app_mem_mb (flux.exe only)",
    );
    t += &row(
        "App-reported browser_mem_mb, 1 tab",
        "MB",
        &m1_br,
        "metrics.browser_mem_mb (descendants only)",
    );
    t += &row("App-reported browser_mem_mb, 10 shared", "MB", &m10s_br, "");
    t += &row(
        "App-reported browser_mem_mb, 10 isolated",
        "MB",
        &m10i_br,
        "",
    );
    t += &row(
        "Tab switch (activate_tab round trip)",
        "ms",
        &sw,
        "per-iteration median of 100 switches over 10 live tabs",
    );
    t += &row(
        "Idle CPU, 10 tabs, 10 s",
        "% of one core",
        &cpu,
        "process-tree CPU time / wall",
    );
    t += &row(
        "Suspend wake (activate suspended tab to loaded)",
        "ms",
        &wake,
        "WebView re-created, local fixture page",
    );
    t += &row("suspend_tabs round trip", "ms", &susp, "");
    let info = Command::new("powershell")
        .args([
            "-NoProfile",
            "-File",
            &format!("{ROOT}/scripts/machine-info.ps1"),
        ])
        .output()
        .unwrap();
    let date = String::from_utf8(
        Command::new("powershell")
            .args(["-NoProfile", "-Command", "Get-Date -Format yyyy-MM-dd"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let date = date.trim();
    // BENCH_TAG=baseline -> <date>-baseline.md, so a run never overwrites another.
    let tag = std::env::var("BENCH_TAG").map_or(String::new(), |t| format!("-{t}"));
    let md = format!(
        "# Benchmark results {date}\n\nBuild: `cargo test --release` (profile.release: fat LTO, codegen-units=1). {iters} iterations, median and range.\nFixture: tests/fixtures/isolation/storage.html via fixture-server (local). Performance preset (no auto-suspend).\nHarness: apps/desktop/tests/bench.rs + scripts/proc-tree.ps1.\n\n## Machine\n\n{}\n## Results\n\n{t}\nMemory is the summed working set of flux.exe plus all descendants; shared pages are counted per process, so it over-reports versus private memory.\n",
        String::from_utf8_lossy(&info.stdout)
    );
    let out = Path::new(ROOT)
        .join("benchmarks/results")
        .join(format!("{date}{tag}.md"));
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(&out, &md).unwrap();
    println!("{md}");
}

/// Memory saver: 10 tabs, memory right after opening vs 2 minutes later, per mode.
/// BENCH_SAVER_SECS overrides the 120 s wait. Prints a markdown table (docs/PERFORMANCE.md).
#[test]
#[ignore = "needs a desktop session + WebView2; run with --release --ignored --nocapture"]
fn memory_saver() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: benchmarks need --release");
        return;
    }
    let secs: u64 = std::env::var("BENCH_SAVER_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    struct Kill(Child);
    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
        }
    }
    let _k = Kill(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg("8789")
            .spawn()
            .expect("fixture-server"),
    );
    while TcpStream::connect("127.0.0.1:8789").is_err() {
        sleep(Duration::from_millis(50));
    }
    let base = std::env::temp_dir().join(format!("flux-saver-{}", std::process::id()));
    println!("| Mode | Before (MB) | After {secs} s (MB) | Change | Tab states after |\n|---|---|---|---|---|");
    for mode in ["off", "balanced", "max"] {
        let (mut app, mut api, ids) = with_tabs(&base.join(mode), 10, "shared");
        assert_eq!(ids.len(), 10);
        api.call(json!({"cmd":"set_settings","settings":{"memory_saver":{"mode":mode}}}));
        let (before, ..) = mem(&app, &mut api);
        // The automation connection drops when idle: poll instead of one long sleep.
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            sleep(Duration::from_secs(10));
            api.state();
        }
        let (after, ..) = mem(&app, &mut api);
        let st = api.state();
        let mut states = std::collections::BTreeMap::new();
        for t in st["tabs"].as_array().unwrap() {
            *states
                .entry(t["state"].as_str().unwrap().to_string())
                .or_insert(0) += 1;
        }
        println!(
            "| {mode} | {before:.0} | {after:.0} | {:+.0} ({:+.0}%) | {states:?} |",
            after - before,
            (after - before) / before * 100.0
        );
        app.quit();
    }
    let _ = std::fs::remove_dir_all(&base);
}
