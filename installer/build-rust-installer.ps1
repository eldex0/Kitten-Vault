# Builds the Rust edition and its Windows installer (Inno Setup 6 or 7).
# Per-user by default; /ALLUSERS gives an all-users install, /CURRENTUSER forces per-user.
# Usage:
#   powershell -ExecutionPolicy Bypass -File .\installer\build-rust-installer.ps1
#   powershell -ExecutionPolicy Bypass -File .\installer\build-rust-installer.ps1 -Compiler C:\path\to\ISCC.exe -SkipBuild
# Optional Authenticode signing (certificate thumbprint in the current user store):
#   -SignThumbprint <sha1> [-TimestampUrl http://timestamp.digicert.com]
#   or environment variable KITTEN_SIGN_CERT. Set KITTEN_SIGN_REQUIRED=1 to fail when the
#   certificate, signtool or signature is missing.
param(
    [string]$Version = '',
    [string]$Compiler = '',
    [string]$OutputDir = (Join-Path $PSScriptRoot '..\release'),
    [switch]$SkipBuild,
    [string]$SignThumbprint = '',
    [string]$TimestampUrl = 'http://timestamp.digicert.com'
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if (-not $SignThumbprint -and $env:KITTEN_SIGN_CERT) { $SignThumbprint = $env:KITTEN_SIGN_CERT }
$signRequired = $env:KITTEN_SIGN_REQUIRED -eq '1'
if ($signRequired -and -not $SignThumbprint) {
    throw 'Signature exigee mais aucun certificat configure (KITTEN_SIGN_CERT ou -SignThumbprint).'
}
if ($SignThumbprint) {
    if ($SignThumbprint -notmatch '^[0-9A-Fa-f]{40}$') { throw 'Empreinte Authenticode invalide.' }
    $cert = Get-Item -LiteralPath "Cert:\CurrentUser\My\$SignThumbprint" -ErrorAction SilentlyContinue
    $now = Get-Date
    if (-not $cert -or -not $cert.HasPrivateKey -or $cert.NotBefore -gt $now -or $cert.NotAfter -lt $now) {
        throw 'Certificat absent, hors validite ou sans cle privee dans CurrentUser\My.'
    }
}
if (-not $Version) {
    $cargoToml = Get-Content (Join-Path $repo 'Cargo.toml') -Raw
    $Version = ([regex]'version\s*=\s*"([^"]+)"').Match($cargoToml).Groups[1].Value
}
if (-not $Version) { throw 'Version introuvable dans Cargo.toml' }
if ($Version -notmatch '^\d+\.\d+\.\d+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?$') {
    throw 'Version invalide'
}
$numeric = ($Version -split '-')[0]
if (-not $Compiler) {
    $candidates = @(
        (Join-Path $repo 'build\inno\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe'),
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe"
    )
    $Compiler = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $Compiler) { throw 'Installez Inno Setup 6 ou 7, ou precisez -Compiler.' }
if (-not $SkipBuild) {
    Push-Location $repo
    try {
        & cargo build --locked --release
        if ($LASTEXITCODE -ne 0) { throw 'Compilation Rust echouee' }
    } finally {
        Pop-Location
    }
}
$package = Join-Path $repo 'target\release'
if (-not (Test-Path -LiteralPath (Join-Path $package 'kitten-vault.exe'))) { throw 'Package incomplet : kitten-vault.exe absent' }

function Find-SignTool {
    $candidates = @()
    if ($env:KITTEN_SIGNTOOL) { $candidates += $env:KITTEN_SIGNTOOL }
    $pathCommand = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($pathCommand) { $candidates += $pathCommand.Source }
    foreach ($root in @("${env:ProgramFiles(x86)}\Windows Kits\10\bin", "${env:ProgramFiles}\Windows Kits\10\bin")) {
        if (Test-Path -LiteralPath $root) {
            $candidates += Get-ChildItem -LiteralPath $root -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
                Where-Object { $_.FullName -match '\\x64\\' } |
                Sort-Object FullName -Descending |
                Select-Object -ExpandProperty FullName
        }
    }
    return $candidates | Select-Object -First 1
}

function Sign-InstallerFile([string]$File) {
    if (-not $SignThumbprint) {
        Write-Host "Signature Authenticode ignoree (aucun certificat configure) : $File"
        return
    }
    & $signtool sign /sha1 $SignThumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 $File
    if ($LASTEXITCODE -ne 0) { throw "Signature Authenticode echouee : $File" }
    & $signtool verify /pa /v $File
    if ($LASTEXITCODE -ne 0) { throw "Verification de signature echouee : $File" }
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $SignThumbprint) {
        throw "Signature Authenticode ou certificat inattendu : $File"
    }
    Write-Host "Signe : $File"
}

if ($SignThumbprint) {
    $signtool = Find-SignTool
    if (-not $signtool) { throw 'signtool.exe introuvable (Windows SDK).' }
}
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
$OutputDir = (Resolve-Path -LiteralPath $OutputDir).Path
$staging = (New-Item -ItemType Directory -Path (Join-Path $OutputDir ('.build-' + [guid]::NewGuid().ToString('N')))).FullName
$binary = Join-Path $staging 'kitten-vault.exe'
$name = "KittenVault-$Version-setup-x64.exe"
$candidate = Join-Path $staging $name
$setup = Join-Path $OutputDir $name
try {
    Copy-Item -LiteralPath (Join-Path $package 'kitten-vault.exe') -Destination $binary
    Sign-InstallerFile $binary
    & $Compiler "/DAppVersion=$numeric" "/DAppLabel=$Version" "/DPackageDir=$staging" "/DOutputPath=$staging" (Join-Path $PSScriptRoot 'KittenVaultRust.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Compilation installeur echouee' }
    if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) { throw "Installeur absent : $candidate" }
    Sign-InstallerFile $candidate
    if ([IO.File]::Exists($setup)) {
        [IO.File]::Replace($candidate, $setup, [NullString]::Value)
    } else {
        [IO.File]::Move($candidate, $setup)
    }
} finally {
    foreach ($file in $binary, $candidate) {
        if (Test-Path -LiteralPath $file -PathType Leaf) { Remove-Item -LiteralPath $file -Force }
    }
    if (-not (Get-ChildItem -LiteralPath $staging -Force)) { [IO.Directory]::Delete($staging) }
}
Write-Host "Installeur cree : $setup"
