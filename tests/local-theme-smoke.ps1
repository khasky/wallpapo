$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$work = (New-Item -ItemType Directory (Join-Path $root ("target/smoke-" + [guid]::NewGuid().ToString('N')))).FullName
Expand-Archive (Join-Path $root 'target/Wallpapo-Windows-x64.zip') $work
Copy-Item (Join-Path $root 'target/release/examples/local_theme_smoke.exe') $work
& "$work/local_theme_smoke.exe" "$work/themes" $work
if ($LASTEXITCODE) { throw "Local theme smoke failed in $work" }
