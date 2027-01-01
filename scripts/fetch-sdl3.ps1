param(
    [string]$Version = "3.4.20"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$TargetDir = Join-Path $RepoRoot "vendor\SDL3"
$Marker = Join-Path $TargetDir "lib\x64\SDL3.lib"

if (Test-Path $Marker) {
    Write-Host "SDL3 already present at $TargetDir"
    exit 0
}

$Url = "https://github.com/libsdl-org/SDL/releases/download/release-$Version/SDL3-devel-$Version-VC.zip"
$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) "wuwa-sdl3-$Version"
$ZipPath = Join-Path $TmpDir "SDL3-devel-$Version-VC.zip"
$ExtractDir = Join-Path $TmpDir "extract"

New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null
try {
    Write-Host "Downloading SDL3 $Version from $Url ..."
    Invoke-WebRequest -Uri $Url -OutFile $ZipPath -UseBasicParsing

    if (Test-Path $ExtractDir) {
        Remove-Item -Recurse -Force $ExtractDir
    }
    Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force

    $Inner = Join-Path $ExtractDir "SDL3-$Version"
    if (-not (Test-Path $Inner)) {
        throw "Unexpected SDL3 archive layout: missing $Inner"
    }

    if (Test-Path $TargetDir) {
        Remove-Item -Recurse -Force $TargetDir
    }
    New-Item -ItemType Directory -Force -Path (Split-Path $TargetDir -Parent) | Out-Null
    Move-Item -Path $Inner -Destination $TargetDir
    Write-Host "SDL3 $Version installed to $TargetDir"
} finally {
    if (Test-Path $TmpDir) {
        Remove-Item -Recurse -Force $TmpDir
    }
}
