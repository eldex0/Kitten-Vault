# Tests a validation-only installation and never opens a personal vault.
param(
    [string]$Setup = '',
    [string]$TestRoot = '',
    [switch]$AllUsers,
    [ValidatePattern('^[a-z]{2}$')][string]$Language = '',
    [switch]$ExerciseUpdateWait
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if ($AllUsers) {
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Pour tester /ALLUSERS, lancez ce script depuis PowerShell en administrateur.'
    }
}
if (-not $Setup) {
    $Setup = Get-ChildItem -LiteralPath (Join-Path $repo 'release') -Filter 'KittenVault-*-setup-x64.exe' |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $Setup -or -not (Test-Path -LiteralPath $Setup -PathType Leaf)) { throw 'Installeur introuvable' }
$Setup = (Resolve-Path -LiteralPath $Setup).Path
if (-not $TestRoot) { $TestRoot = Join-Path $env:TEMP ('kv-installer-test-' + [guid]::NewGuid().ToString('N')) }
if (Test-Path -LiteralPath $TestRoot) { throw 'Le dossier de test doit etre nouveau.' }

$hive = if ($AllUsers) { 'HKLM:' } else { 'HKCU:' }
$mode = if ($AllUsers) { '/ALLUSERS' } else { '/CURRENTUSER' }
$modeArgument = if ($AllUsers) { '/ALLUSERS ' } else { '' }
$extKey = "$hive\Software\Classes\.pmvault-kitten-validation"
$progId = 'KittenVault.Validation.Vault'
$classKey = "$hive\Software\Classes\$progId"
$uninstallKey = "$hive\Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenKitten.KittenVault.Validation_is1"
$testKeys = @($extKey, $classKey, $uninstallKey)
foreach ($key in $testKeys) {
    if (Test-Path -LiteralPath $key) { throw "Une autre installation de validation utilise $key." }
}

$TestRoot = (New-Item -ItemType Directory -Path $TestRoot).FullName
$app = Join-Path $TestRoot 'app'
$localData = Join-Path $TestRoot 'LocalAppData'
$dataRoot = Join-Path $localData 'Open Kitten\Kitten Vault\data'
$vault = Join-Path $dataRoot 'kitten.pmvault'
New-Item -ItemType Directory -Force -Path $dataRoot | Out-Null
[IO.File]::WriteAllBytes($vault, [Text.Encoding]::UTF8.GetBytes('coffre-fictif-installateur'))
$expectedData = (Get-FileHash -LiteralPath $vault).Hash
$exe = Join-Path $app 'kitten-vault.exe'
$icon = Join-Path $app 'kitten-vault.ico'
$uninstaller = Join-Path $app 'unins000.exe'
$expectedCommand = '"{0}" "%1"' -f $exe
$setupSignature = Get-AuthenticodeSignature -LiteralPath $Setup

function Invoke-Installer([string]$File, [string]$Arguments, [string]$LogName) {
    $log = Join-Path $TestRoot $LogName
    $info = [Diagnostics.ProcessStartInfo]::new($File, "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$log`" $Arguments")
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.EnvironmentVariables['LOCALAPPDATA'] = $localData
    if ($ExerciseUpdateWait -and $LogName -eq 'reinstall.log') {
        $readLock = [IO.File]::Open($File, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
        try {
            # The Rust updater verifies and retains a read-only handle through launch.
            [IO.File]::SetAttributes($File, [IO.FileAttributes]::Normal)
            $process = [Diagnostics.Process]::Start($info)
        } finally {
            $readLock.Dispose()
        }
    } else {
        $process = [Diagnostics.Process]::Start($info)
    }
    try {
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw "Echec ($($process.ExitCode)). Journal : $log" }
        if ($Language -and $LogName -ne 'uninstall.log' -and
            -not (Select-String -LiteralPath $log -SimpleMatch "Kitten Vault setup language: $Language" -Quiet)) {
            throw "La langue $Language est absente ou inactive. Journal : $log"
        }
    } finally {
        $process.Dispose()
    }
}

function Assert-DataUnchanged {
    if (-not (Test-Path -LiteralPath $vault -PathType Leaf) -or (Get-FileHash -LiteralPath $vault).Hash -ne $expectedData) {
        throw 'Le coffre fictif a ete modifie ou supprime.'
    }
}

function Assert-Installation {
    $scopeMarker = Join-Path $app 'installed.scope'
    foreach ($file in $exe, $icon, (Join-Path $app 'installed.mode'), $scopeMarker, $uninstaller) {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Fichier absent : $file" }
    }
    $expectedScope = if ($AllUsers) { 'machine' } else { 'user' }
    if ((Get-Content -LiteralPath $scopeMarker -Raw).Trim() -cne $expectedScope) {
        throw 'Mode incorrect dans installed.scope.'
    }
    $sourceIcon = Join-Path $PSScriptRoot 'branding\kitten-vault.ico'
    if ((Get-FileHash -LiteralPath $icon).Hash -ne (Get-FileHash -LiteralPath $sourceIcon).Hash) {
        throw 'Icone installee differente de la ressource du projet.'
    }
    if ($setupSignature.Status -eq 'NotSigned') {
        $source = Join-Path $repo 'target\release\kitten-vault.exe'
        if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
            throw 'Executable installe different de la compilation.'
        }
    } else {
        $signature = Get-AuthenticodeSignature -LiteralPath $exe
        if ($setupSignature.Status -ne 'Valid' -or $signature.Status -ne 'Valid' -or
            $setupSignature.SignerCertificate.Thumbprint -ne $signature.SignerCertificate.Thumbprint) {
            throw 'Signature Authenticode invalide sur un des executables.'
        }
    }
    $registered = (Get-Item -LiteralPath "$classKey\shell\open\command").GetValue('')
    $registeredIcon = (Get-Item -LiteralPath "$classKey\DefaultIcon").GetValue('')
    if ($registered -cne $expectedCommand -or $registeredIcon -cne "$icon,0" -or
        (Get-Item -LiteralPath $extKey).GetValue('') -cne $progId -or
        $progId -cnotin (Get-Item -LiteralPath "$extKey\OpenWithProgids").GetValueNames()) {
        throw "Association de validation incorrecte dans $hive."
    }
    if (-not (Test-Path -LiteralPath $uninstallKey)) { throw "Entree de desinstallation absente de $hive." }
    Assert-DataUnchanged
}

$languageArgument = if ($Language) { "/LANG=$Language " } else { '' }
$installArgs = "${modeArgument}${languageArgument}/VALIDATION=1 /DIR=`"$app`""
$oldProcess = $null
try {
    Invoke-Installer $Setup $installArgs 'install.log'
    Assert-Installation
    $updateArgs = $installArgs
    if ($ExerciseUpdateWait) {
        $marker = Join-Path $TestRoot 'update-wait.lock'
        $escapedMarker = $marker.Replace("'", "''")
        $holder = @'
$ErrorActionPreference = 'Stop'
$mutex = [Threading.Mutex]::new($false, 'OpenKitten.KittenVault')
try {
    [IO.File]::WriteAllText('__MARKER__', 'ready')
    Start-Sleep -Seconds 8
} finally {
    $mutex.Dispose()
}
'@
        $holder = $holder.Replace('__MARKER__', $escapedMarker)
        $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($holder))
        $shell = (Get-Process -Id $PID).Path
        $oldProcess = Start-Process -FilePath $shell -ArgumentList '-NoProfile','-EncodedCommand',$encoded -WindowStyle Hidden -PassThru
        $deadline = (Get-Date).AddSeconds(5)
        while (-not (Test-Path -LiteralPath $marker) -and -not $oldProcess.HasExited -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 100
        }
        if (-not (Test-Path -LiteralPath $marker) -or $oldProcess.HasExited) { throw 'Le processus temoin ne tient pas le verrou.' }
        $updateArgs += " /UPDATEWAITPID=$($oldProcess.Id)"
    }
    Invoke-Installer $Setup $updateArgs 'reinstall.log'
    if ($ExerciseUpdateWait -and -not (Select-String -LiteralPath (Join-Path $TestRoot 'reinstall.log') -SimpleMatch 'Automatic update: previous process exited.' -Quiet)) {
        throw 'L attente de la fermeture du processus temoin n a pas ete verifiee.'
    }
    Assert-Installation
    Invoke-Installer $uninstaller '' 'uninstall.log'
    Assert-DataUnchanged
    if ((Test-Path -LiteralPath $exe) -or (Test-Path -LiteralPath $icon)) {
        throw 'Fichiers applicatifs encore presents apres desinstallation.'
    }
    foreach ($key in $testKeys) {
        if (Test-Path -LiteralPath $key) { throw "Cle de validation encore presente : $key" }
    }
    Write-Host "VERIFICATION REUSSIE ($mode) : installation, association, mise a jour, desinstallation et conservation du coffre."
} finally {
    if ($oldProcess) { $oldProcess.Dispose() }
    Write-Host "Dossier de test et journaux : $TestRoot"
}

