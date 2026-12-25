# PostToolUse (Edit|Write): record the changed file and remind which checks it needs. No builds here.
$ErrorActionPreference = 'Stop'
try {
    $in = [Console]::In.ReadToEnd() | ConvertFrom-Json
} catch { exit 0 }

$path = [string]$in.tool_input.file_path
if (-not $path) { exit 0 }
$p = $path.Replace('\', '/').ToLowerInvariant()

# Append to the per-session change log (gitignored via *.log).
$log = Join-Path $PSScriptRoot '..\session-changes.log'
try {
    $who = if ($in.agent_type) { [string]$in.agent_type } else { 'main' }
    Add-Content -LiteralPath $log -Value ("{0}`t{1}`t{2}" -f (Get-Date -Format 's'), $who, $path) -Encoding UTF8
} catch { }

$tip = $null
if ($p -match '\.rs$')                         { $tip = 'Rust changed: run cargo test -p flux --bins and cargo clippy -p flux -- -D warnings before reporting.' }
elseif ($p -match '/ui/src/' -or $p -match '/ui/index\.html$') { $tip = 'UI changed: run cd ui && npm run check && npm run build; verify in the running app.' }
elseif ($p -match '/docs/ipc\.md$')            { $tip = 'IPC doc changed: confirm ipc.rs and ui/src/lib/types.ts match.' }

if ($tip) {
    @{ hookSpecificOutput = @{ hookEventName = 'PostToolUse'; additionalContext = $tip } } | ConvertTo-Json -Compress -Depth 4
}
exit 0
