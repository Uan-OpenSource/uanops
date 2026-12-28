# Puts demo projects back as they were at the start and installs their packages. Started by setup.cmd.
Set-Location $PSScriptRoot
$env:COREPACK_ENABLE_DOWNLOAD_PROMPT = '0'
$all = Get-ChildItem remotes -Directory | ForEach-Object { $_.Name -replace '\.git$', '' }
$todo = if ($args.Count) { $args } else { $all }
$missing = 'node', 'npm', 'git' | Where-Object { -not (Get-Command $_ -ErrorAction SilentlyContinue) }
if ($missing) { Write-Host "Install first: $($missing -join ', '). Then open a new terminal and run this again."; exit 1 }
$bad = 0
foreach ($p in $todo) {
    # Only the projects made for this: they have a remote here and a tag `start`.
    if ($all -notcontains $p) { Write-Host "$p is not a demo project"; $bad++; continue }
    Write-Host "== $p"
    git -C $p rev-parse -q --verify refs/tags/start | Out-Null
    if ($LASTEXITCODE) { Write-Host "   Git does not open it. Is the folder your own? See README.md."; $bad++; continue }
    git -C $p checkout -q -f main
    git -C $p reset -q --hard start
    git -C $p clean -q -fdx
    if ($LASTEXITCODE) { Write-Host "   Some files are in use. Stop the project in UanOps first."; $bad++; continue }
    # Most were pushed completely at the start. One has a commit that was not.
    git -C $p rev-parse -q --verify refs/tags/pushed | Out-Null
    $at = if ($LASTEXITCODE) { 'main' } else { 'refs/tags/pushed' }
    git -C $p push -q --force origin "${at}:refs/heads/main"
    $with = if (Test-Path "$p\pnpm-lock.yaml") { 'pnpm' } elseif (Test-Path "$p\yarn.lock") { 'yarn' } elseif (Test-Path "$p\bun.lock") { 'bun' } else { 'npm' }
    if (-not (Get-Command $with -ErrorAction SilentlyContinue)) { Write-Host "   $with is not installed, so its packages are not either. That is a good test for UanOps."; continue }
    $log = Join-Path $env:TEMP "demo-$p.log"
    Push-Location $p
    # Through cmd, because PowerShell takes warnings of these programs for errors.
    $what = @{ pnpm = 'pnpm install --frozen-lockfile'; yarn = 'yarn install'; bun = 'bun install --frozen-lockfile'; npm = 'npm ci --no-audit --no-fund' }[$with]
    cmd /d /c "$what > `"$log`" 2>&1"
    $failed = $LASTEXITCODE
    Pop-Location
    if ($failed) { Write-Host "   the install failed. The end of $log says:"; Get-Content $log -Tail 6 | ForEach-Object { "   $_" }; $bad++ } else { Write-Host '   ready' }
}
exit [int]($bad -gt 0)
