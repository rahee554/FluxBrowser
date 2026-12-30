<script lang="ts">
  import { onMount } from "svelte";
  import type { AgentInfo } from "./types";
  import { app, hostOf, openSettings } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";

  // Who works in Flux besides the user, with their tabs, and what they did.
  const ask = () => send({ cmd: "agents_list" });
  onMount(() => { ask(); const t = setInterval(() => { if (!document.hidden) ask(); }, 1500); return () => clearInterval(t); });
  const list = $derived(tools.agents?.items ?? []), log = $derived(tools.agents?.log ?? []), rules = $derived(app.s.settings.agent_rules);
  // The names of commands as people say them.
  const SAY: Record<string, string> = { new_tab: "Opened a tab", navigate: "Went to a page", click: "Clicked", type: "Typed", press_key: "Pressed a key", snapshot: "Read the page", eval: "Ran a script", eval_on: "Ran a script", cdp: "Used the page directly", capture: "Took a picture", screenshot: "Took a picture", fill_form: "Filled in a form",
    close_tabs: "Closed tabs", get_state: "Looked at the tabs", page_info: "Looked at the page", wait_load: "Waited for the page", wait_for: "Waited", expect: "Checked something", compare: "Compared the page", speed: "Measured the speed", save_point: "Used a save point", moment: "Read what happened", moment_record: "Recorded the tab", user_requests: "Looked for your requests",
    net_list: "Listed requests", net_get: "Read a request", net_capture: "Recorded requests", console_logs: "Read the console", cookies_list: "Read cookies", cookie_set: "Changed a cookie", script_host: "Ran a script of its own", hover: "Pointed at something", scroll: "Scrolled", activate_tab: "Showed a tab", reload: "Loaded again", back: "Went back", forward: "Went forward", select_option: "Chose from a list", create_session: "Made a session", delete_session: "Deleted a session" };
  const say = (c: string) => SAY[c] ?? c.replaceAll("_", " ").replace(/^./, (x) => x.toUpperCase());
  const time = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const state = (a: AgentInfo) => (a.paused ? "Paused" : a.active ? say(a.doing) : `Quiet since ${time(a.last)}`);
</script>

<div class="bar"><span class="rules"><Icon name="shield" size={14} />{rules?.only ? `Only ${rules.sites.length} ${rules.sites.length === 1 ? "site" : "sites"}` : "Every site"} · {rules?.signed_in === false ? "not signed in as you" : "may use your sign-ins"} · {rules?.ask ? "asks before risky steps" : "does not ask"}</span>
  <button class="btn" onclick={() => openSettings("Developer#Agent rules")}>Change rules</button></div>
<div class="wrap"><div class="cols">
  <div class="list" aria-label="Agents">
    {#each list as a (a.id)}
      <div class="agent" class:paused={a.paused}>
        <header><i class="live" class:on={a.active && !a.paused}></i><b class="truncate">{a.name}</b><span class="note truncate">{state(a)}</span>
          <button class="btn" onclick={() => send({ cmd: "agent_stop", agent: a.id, paused: !a.paused })}><Icon name={a.paused ? "play" : "pause"} size={13} />{a.paused ? "Let it go on" : "Pause"}</button></header>
        {#each a.tabs as t (t.id)}<div class="tab"><span class="truncate" title={t.url}>{t.title || hostOf(t.url) || "New tab"}</span><span class="note truncate">{hostOf(t.url)}</span>
          <button class="btn quiet" onclick={() => send(t.hidden ? { cmd: "agent_show", id: t.id } : { cmd: "activate_tab", id: t.id })}>{t.hidden ? "Bring into view" : "Show"}</button></div>{/each}
      </div>
    {:else}<div class="empty"><Icon name="agent" size={22} /><p>No agent is connected.</p><p class="note">Settings &gt; Developer shows how to connect one.</p></div>{/each}
  </div>
  {#if log.length}<div class="log" role="log" aria-label="What agents did">
    {#each log as d}<div class="d" class:bad={d.error}><time>{time(d.at)}</time><span class="who truncate">{d.agent}</span><span class="tx"><span class="truncate">{say(d.cmd)}{#if d.title}<span class="note">{" · "}{d.title}</span>{/if}</span>{#if d.error}<span class="er">{d.error}</span>{/if}</span></div>{/each}
  </div>{/if}
</div></div>

<style>
  .bar { display: flex; align-items: center; gap: 10px; padding: 6px 10px; border-bottom: 1px solid var(--border); flex: none; } .rules { flex: 1; min-width: 0; display: flex; align-items: center; gap: 7px; font-size: 12px; color: var(--text-muted); }
  .wrap { flex: 1; min-height: 0; display: flex; container-type: inline-size; } .cols { flex: 1; min-width: 0; min-height: 0; display: flex; } .list { flex: 1; min-width: 0; overflow: auto; padding: 10px; display: flex; flex-direction: column; gap: 8px; } .log { flex: 1; min-width: 0; overflow: auto; padding: 6px 10px; border-left: 1px solid var(--border); }
  @container (max-width: 640px) { .cols { flex-direction: column; } .cols .list { flex: 0 1 auto; max-height: 60%; } .cols .log { border-left: 0; border-top: 1px solid var(--border); } }
  .agent { padding: 8px 10px; border-radius: var(--radius); background: var(--surface-2); display: grid; gap: 4px; } .agent header { display: flex; align-items: center; gap: 8px; min-width: 0; } .agent header .note { flex: 1; min-width: 0; } .paused b { color: var(--text-muted); }
  .live { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--dot-neutral); } .live.on { background: var(--ok); }
  .agent { flex: none; min-width: 0; } .tab { display: flex; min-width: 0; align-items: center; gap: 10px; min-height: 28px; padding-left: 16px; font-size: 12.5px; } .tab > .note { flex: 1; min-width: 40px; } b { font-weight: 600; } .note { font-size: 12px; color: var(--text-muted); }
  .btn { display: flex; align-items: center; gap: 5px; flex: none; } .d { display: flex; gap: 10px; padding: 4px 2px; border-bottom: 1px solid var(--border); font-size: 12.5px; } .tx { flex: 1; min-width: 0; display: grid; } time { color: var(--text-muted); font-variant-numeric: tabular-nums; } .who { flex: 0 1 90px; color: var(--text-muted); }
  .er { color: var(--danger); font-size: 12px; overflow-wrap: anywhere; } .empty { margin: auto; text-align: center; color: var(--text-muted); } .empty p { margin: 4px 0 0; }
</style>
