<#
.SYNOPSIS
    Stages and packages ClipBucket into an x64 MSIX bundle for Microsoft Store or local sideloading.
.DESCRIPTION
    1. Builds `clipbucket.exe` in release mode.
    2. Generates all required Microsoft Store PNG icon assets from `clipbucket-logo.png` (or `clipbucket.png`).
    3. Stages `clipbucket.exe`, `AppxManifest.xml`, and `Assets\` into `target\msix\staging\`.
    4. Runs `makeappx.exe pack` to produce `target\msix\ClipBucket_x64.msix`.
#>
param(
    [string]$SourceIcon = "",
    [string]$OutFile = ""
)

$ErrorActionPreference = "Stop"
$repoRoot = (Resolve-Path "$PSScriptRoot\..\..").Path

if (-not $SourceIcon) {
    if (Test-Path "$repoRoot\clipbucket.png") {
        $SourceIcon = "$repoRoot\clipbucket.png"
    } elseif (Test-Path "$repoRoot\clipbucket-logo.png") {
        $SourceIcon = "$repoRoot\clipbucket-logo.png"
    } else {
        throw "Source icon not found. Pass -SourceIcon <path-to-png>."
    }
}

if (-not $OutFile) {
    $OutFile = "$repoRoot\target\msix\ClipBucket_x64.msix"
}

Write-Host "1/4 Building release binary..."
Push-Location $repoRoot
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
} finally {
    Pop-Location
}

$staging = "$repoRoot\target\msix\staging"
$assetsDir = "$staging\Assets"
if (Test-Path $staging) { Remove-Item -Recurse -Force $staging }
New-Item -ItemType Directory -Path $assetsDir -Force | Out-Null

Write-Host "2/4 Generating MSIX icon assets from $SourceIcon..."
Add-Type -AssemblyName System.Drawing
$src = [System.Drawing.Bitmap]::FromFile($SourceIcon)

function Save-ResizedPng([string]$dest, [int]$w, [int]$h) {
    $bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $side = [Math]::Min($w, $h)
    $ox = [int](($w - $side) / 2)
    $oy = [int](($h - $side) / 2)
    $g.DrawImage($src, $ox, $oy, $side, $side)
    $g.Dispose()
    $bmp.Save($dest, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

Save-ResizedPng "$assetsDir\StoreLogo.png" 50 50
Save-ResizedPng "$assetsDir\Square44x44Logo.png" 44 44
Save-ResizedPng "$assetsDir\Square150x150Logo.png" 150 150
Save-ResizedPng "$assetsDir\Wide310x150Logo.png" 310 150
foreach ($sz in @(16, 24, 32, 48, 256)) {
    Save-ResizedPng "$assetsDir\Square44x44Logo.targetsize-$sz.png" $sz $sz
    Save-ResizedPng "$assetsDir\Square44x44Logo.targetsize-${sz}_altform-unplated.png" $sz $sz
}
$src.Dispose()

Write-Host "3/4 Staging binary and AppxManifest.xml..."
Copy-Item "$repoRoot\target\release\clipbucket.exe" "$staging\clipbucket.exe"
Copy-Item "$PSScriptRoot\AppxManifest.xml" "$staging\AppxManifest.xml"

Write-Host "4/4 Running makeappx.exe..."
$makeappx = Get-Command makeappx.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $makeappx) {
    $makeappx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $makeappx) {
    throw "makeappx.exe not found. Install the Windows 10/11 SDK to pack the MSIX."
}

New-Item -ItemType Directory -Path (Split-Path $OutFile -Parent) -Force | Out-Null
& $makeappx pack /d $staging /p $OutFile /o
if ($LASTEXITCODE -ne 0) { throw "makeappx.exe failed" }

Write-Host "MSIX created: $OutFile"
