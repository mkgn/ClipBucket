<#
.SYNOPSIS
    Builds, signs (with a reusable local self-signed certificate), and sideloads ClipBucket MSIX for local testing.
.DESCRIPTION
    Leaves `target\msix\ClipBucket_x64.msix` completely unsigned and clean for Microsoft Partner Center upload.
    Signs a separate copy (`target\msix\ClipBucket_x64_localtest.msix`) using a persistent self-signed
    certificate ("ClipBucket Local Test") matching AppxManifest.xml Publisher CN.
.PARAMETER SkipBuild
    Skip rebuilding/repacking ClipBucket_x64.msix if it already exists.
.PARAMETER Clean
    Uninstall any previously installed NerveandNode.ClipBucket package before installing.
.PARAMETER Uninstall
    Remove the installed NerveandNode.ClipBucket package and verify its virtualized data folder is gone.
    Keeps the reusable self-signed certificate intact for future tests.
#>
param(
    [switch]$SkipBuild,
    [switch]$Clean,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$repoRoot = (Resolve-Path "$PSScriptRoot\..\..").Path
$msixDir = "$repoRoot\target\msix"
$cleanMsix = "$msixDir\ClipBucket_x64.msix"
$testMsix = "$msixDir\ClipBucket_x64_localtest.msix"
$certFriendly = "ClipBucket Local Test"
$publisherCn = "CN=545753F0-1CCC-4D96-973A-E6A5E6D4FCA2"
$pkgName = "NerveandNode.ClipBucket"
$pfn = "NerveandNode.ClipBucket_dfrx1bd3akh0j"
$virtualDataDir = Join-Path $env:LOCALAPPDATA "Packages\$pfn"

if ($Uninstall) {
    Write-Host "Stopping any running clipbucket.exe..."
    Get-Process -Name clipbucket -ErrorAction SilentlyContinue | Stop-Process -Force
    $existing = Get-AppxPackage -Name $pkgName -ErrorAction SilentlyContinue
    if ($existing) {
        Write-Host "Uninstalling $pkgName..."
        $existing | Remove-AppxPackage
    } else {
        Write-Host "$pkgName is not currently installed."
    }
    Start-Sleep -Seconds 1
    $dataExists = Test-Path $virtualDataDir
    Write-Host "Virtualized package data removed: $(-not $dataExists) ($virtualDataDir)"
    return
}

if (-not $SkipBuild -or -not (Test-Path $cleanMsix)) {
    & "$PSScriptRoot\build-msix.ps1"
}

if (-not (Test-Path $cleanMsix)) {
    throw "Clean MSIX not found at $cleanMsix"
}

# Reuse existing persistent self-signed cert if valid, else create once.
$cert = Get-ChildItem "Cert:\CurrentUser\My" |
    Where-Object { $_.FriendlyName -eq $certFriendly -and $_.Subject -eq $publisherCn -and $_.NotAfter -gt (Get-Date).AddDays(7) } |
    Sort-Object NotAfter -Descending |
    Select-Object -First 1

if (-not $cert) {
    Write-Host "Creating reusable self-signed certificate ($publisherCn)..."
    $cert = New-SelfSignedCertificate `
        -Type Custom `
        -Subject $publisherCn `
        -KeyUsage DigitalSignature `
        -FriendlyName $certFriendly `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -NotAfter (Get-Date).AddYears(3) `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
} else {
    Write-Host "Reusing existing certificate: $($cert.Thumbprint) (expires $($cert.NotAfter.ToShortDateString()))"
}

# Ensure certificate is trusted in LocalMachine\TrustedPeople (required once for sideloading).
$trusted = Get-ChildItem "Cert:\LocalMachine\TrustedPeople" -ErrorAction SilentlyContinue |
    Where-Object { $_.Thumbprint -eq $cert.Thumbprint }

if (-not $trusted) {
    $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
        [Security.Principal.WindowsBuiltInRole]::Administrator
    )
    if (-not $isAdmin) {
        throw "Certificate is not yet trusted in LocalMachine\TrustedPeople. Re-run this script in PowerShell as Administrator (needed only once)."
    }
    New-Item -ItemType Directory -Path $msixDir -Force | Out-Null
    $cerPath = "$msixDir\ClipBucketLocalTest.cer"
    Export-Certificate -Cert $cert -FilePath $cerPath | Out-Null
    Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\LocalMachine\TrustedPeople" | Out-Null
    Write-Host "Trusted certificate imported into LocalMachine\TrustedPeople."
}

# Copy clean MSIX and sign the local-test copy only.
Copy-Item $cleanMsix $testMsix -Force
$signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $signtool) {
    $signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $signtool) {
    throw "signtool.exe not found. Install the Windows 10/11 SDK."
}

Write-Host "Signing $testMsix..."
& $signtool sign /fd SHA256 /sha1 $cert.Thumbprint $testMsix
if ($LASTEXITCODE -ne 0) { throw "signtool.exe failed" }

if ($Clean) {
    Get-Process -Name clipbucket -ErrorAction SilentlyContinue | Stop-Process -Force
    $existing = Get-AppxPackage -Name $pkgName -ErrorAction SilentlyContinue
    if ($existing) {
        Write-Host "Removing previous $pkgName installation..."
        $existing | Remove-AppxPackage
    }
}

Write-Host "Installing $testMsix..."
Add-AppxPackage -Path $testMsix -ForceApplicationShutdown

Write-Host "`nInstalled! Launch 'ClipBucket' from the Start Menu to test."
Write-Host "Virtualized data dir: $virtualDataDir\LocalCache\Local\ClipBucket"
Write-Host "Clean Store upload package (untouched): $cleanMsix"
Write-Host "To uninstall cleanly later: .\packaging\msix\test-sideload.ps1 -Uninstall"
