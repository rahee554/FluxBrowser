# PreToolUse (Edit|Write): block secrets, block subagent UI edits, warn on contract and security files.
# Input: hook JSON on stdin. Output: hook JSON on stdout. Must stay fast and side-effect free.
$ErrorActionPreference = 'Stop'
try {
    $in = [Console]::In.ReadToEnd() | ConvertFrom-Json
} catch { exit 0 }  # unreadable input: do not block

$path = [string]$in.tool_input.file_path
if (-not $path) { exit 0 }
$p = $path.Replace('\', '/').ToLowerInvariant()

function Out-Decision($decision, $reason) {
    @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = $decision; permissionDecisionReason = $reason } } |
        ConvertTo-Json -Compress -Depth 4
    exit 0
}
function Out-Context($text) {
    @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; additionalContext = $text } } | ConvertTo-Json -Compress -Depth 4
    exit 0
}

# 1. Secrets and signing material: never edited by an agent.
if ($p -match '/\.env($|\.)' -or $p -match '\.(pfx|p12|pem|key|snk|cer)$' -or $p -match '/(signing|certs?)/') {
    Out-Decision 'deny' "Flux rule: $path holds secrets or signing material. Agents never edit it (CLAUDE.md, Security rules)."
}

# 2. UI ownership: only the main Opus session edits ui/src and ui/index.html.
#    agent_type/agent_id are present when the call comes from a subagent (assumption; confirm end to end, gap G-6).
$isSubagent = [bool]($in.agent_type -or $in.agent_id)
if ($isSubagent -and ($p -match '/ui/src/' -or $p -match '/ui/index\.html$')) {
    Out-Decision 'deny' "Flux rule: UI files are owned by the main Opus session. Report the exact change instead of editing $path (CLAUDE.md, UI ownership)."
}

# 2b. Per-agent write scopes (prompt rules made enforceable). Read-only agents have no Edit/Write tools.
$agent = [string]$in.agent_type
$isTest = ($p -match '/tests?/' -or $p -match '/benches/')
switch ($agent) {
    'researcher'   { if ($p -notmatch '/docs/research/') { Out-Decision 'deny' "researcher writes only docs/research/ (agent definition)." } }
    'doc-engineer' { if ($p -notmatch '\.md$' -and $p -notmatch '/environment\.json$') { Out-Decision 'deny' "doc-engineer edits only markdown docs and environment.json." } }
    'test-runner'  { if ($p -match '/(apps|crates)/[^/]+/src/' -and -not $isTest) {
                        Out-Context 'test-runner: production source file. Only #[cfg(test)] modules may change here; never production code to make a test pass.' } }
    'quick-fix'    { if ($p -match '/\.claude/settings' -or $p -match '/apps/desktop/src/(ipc|webviews|automation|cookie)\.rs$' -or $p -match '/apps/desktop/src/ext/(crx|manifest)\.rs$') {
                        Out-Decision 'deny' "quick-fix may not touch IPC, session, automation, extension-verification or settings files." } }
}

# 3. Contract and security-sensitive files: allow, but remind.
$notes = @()
if ($p -match '/apps/desktop/src/ipc\.rs$' -or $p -match '/ui/src/lib/types\.ts$' -or $p -match '/docs/ipc\.md$') {
    $notes += 'IPC contract file: keep docs/IPC.md, apps/desktop/src/ipc.rs and ui/src/lib/types.ts in step; keep deny_unknown_fields.'
}
if ($p -match '/apps/desktop/src/(automation|webviews|platform|cookie|sessionio|ipc)\.rs$' -or $p -match '/apps/desktop/src/app/(sessionio|cdp)\.rs$' -or $p -match '/apps/desktop/src/ext/(crx|manifest|wv)\.rs$') {
    $notes += 'Security-sensitive module: needs a test and a security-reviewer pass; never give page WebViews IPC.'
}
if ($p -match '/installer/' -or $p -match '/scripts/build-release\.ps1$') {
    $notes += 'Installer/release file: never delete user data on upgrade; document the change in docs/RELEASE.md.'
}
if ($notes.Count -gt 0) { Out-Context ($notes -join ' ') }
exit 0
