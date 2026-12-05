param(
    [Parameter(Mandatory)][string]$TargetDir,
    [string]$EvidencePath
)

$ErrorActionPreference = 'Stop'
$pin = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'windows-toolchain-pin.json') -Raw | ConvertFrom-Json
$cli = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../node_modules/@tauri-apps/cli/package.json') -Raw | ConvertFrom-Json
if ($cli.version -cne $pin.tauri_cli) { throw "Unexpected Tauri CLI version $($cli.version)" }
$tools = (Resolve-Path -LiteralPath (Join-Path $TargetDir '.tauri/NSIS')).Path
$files = [ordered]@{}
foreach ($file in $pin.files.PSObject.Properties) {
    $sha = (Get-FileHash -LiteralPath (Join-Path $tools $file.Name)).Hash.ToLowerInvariant()
    if ($sha -cne $file.Value) { throw "Unexpected SHA-256 for NSIS input $($file.Name)" }
    $files[$file.Name] = $sha
}

$compiler = Join-Path $tools 'makensis.exe'
$version = (& $compiler /VERSION | Out-String).Trim()
if ($LASTEXITCODE -or $version -cne "v$($pin.nsis_version)") {
    throw "Unexpected MakeNSIS version $version"
}

if ($EvidencePath) {
    [ordered]@{
        tauri_cli = $cli.version
        nsis_version = $version.Substring(1)
        files = $files
    } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $EvidencePath -Encoding utf8
}

$compiler
