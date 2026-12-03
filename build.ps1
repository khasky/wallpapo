$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo build --release --locked --bins --examples
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    $loader = Get-ChildItem target/release/build -Recurse -Filter WebView2Loader.dll |
        Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1
    if (-not $loader) { throw 'WebView2Loader.dll not found in the build output' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $output = Join-Path $PSScriptRoot 'target/Wallpapo-Windows-x64.zip'
    $temporary = "$output.$([guid]::NewGuid()).tmp"
    $archive = [IO.Compression.ZipFile]::Open($temporary, 'Create')
    function Add-Entry($path, $name) {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $path, $name) | Out-Null
    }
    try {
        Add-Entry (Join-Path $PSScriptRoot 'target/release/Wallpapo.exe') 'Wallpapo.exe'
        Add-Entry $loader.FullName 'WebView2Loader.dll'
        $themes = Join-Path $PSScriptRoot 'web'
        foreach ($file in Get-ChildItem $themes -File -Recurse) {
            if ($file.Name -eq 'serve.mjs') { continue }
            $relative = $file.FullName.Substring($themes.Length + 1).Replace('\','/')
            Add-Entry $file.FullName "themes/$relative"
        }
        foreach ($name in 'LICENSE','NOTICE','THIRD_PARTY_NOTICES.md') { Add-Entry "$PSScriptRoot/$name" $name }
    } finally { $archive.Dispose() }
    if ([IO.File]::Exists($output)) { [IO.File]::Replace($temporary, $output, [System.Management.Automation.Language.NullString]::Value) }
    else { [IO.File]::Move($temporary, $output) }
    Write-Host $output
} finally { Pop-Location }
