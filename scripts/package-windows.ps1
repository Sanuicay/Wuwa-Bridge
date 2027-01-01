param(
    [string]$Profile = "release",
    [string]$Out = "dist"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$TargetDir = Join-Path $RepoRoot "target\$Profile"
$OutDir = Join-Path $RepoRoot $Out
$StageDir = Join-Path $OutDir "staging-windows-x86_64"
$ZipPath = Join-Path $OutDir "wuwa-bridge-windows-x86_64.zip"

$Files = @(
    @{ Src = (Join-Path $TargetDir "wuwa-bridge.exe"); Dest = "wuwa-bridge.exe" },
    @{ Src = (Join-Path $TargetDir "wuwa-probe.exe");  Dest = "wuwa-probe.exe" },
    @{ Src = (Join-Path $TargetDir "SDL3.dll");        Dest = "SDL3.dll" },
    @{ Src = (Join-Path $RepoRoot "LICENSE");          Dest = "LICENSE" },
    @{ Src = (Join-Path $RepoRoot "docs\WINDOWS_SETUP.md"); Dest = "WINDOWS_SETUP.md" }
)

foreach ($item in $Files) {
    if (-not (Test-Path $item.Src)) {
        throw "Missing required file for Windows package: $($item.Src)"
    }
}

if (Test-Path $StageDir) {
    Remove-Item -Recurse -Force $StageDir
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

foreach ($item in $Files) {
    Copy-Item -Path $item.Src -Destination (Join-Path $StageDir $item.Dest) -Force
}

if (Test-Path $ZipPath) {
    Remove-Item -Force $ZipPath
}
Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $ZipPath -Force
Remove-Item -Recurse -Force $StageDir

Write-Host "Packaged $ZipPath"
