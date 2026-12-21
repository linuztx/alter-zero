# Offline selftest against a built Windows ZIP (docs/distribution/release.md).
param([Parameter(Mandatory)][string]$Archive)

$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '../..'
$archiveFile = Get-Item -LiteralPath $Archive
if ($archiveFile.Name -cnotmatch '\Aalter-zero-(v.+)-(x86_64|aarch64)-pc-windows-msvc\.zip\z') {
    throw 'Pass a built Windows x64 or ARM64 release ZIP as -Archive'
}
$tag = $Matches[1]
$archiveArch = $Matches[2]
$installerUrl = 'https://raw.githubusercontent.com/linuztx/alter-zero/main/install.ps1'
$guide = Get-Content -LiteralPath (Join-Path $root 'docs/guides/installation.md')
$line = @($guide | Where-Object { $_.StartsWith('irm ') -and $_.Contains("'$installerUrl'") -and $_.EndsWith(' | iex') })
if ($line.Count -ne 1) { throw 'Expected an irm ... | iex installer command in the installation guide' }
$readme = Get-Content -LiteralPath (Join-Path $root 'README.md')
if ($readme -cnotcontains $line[0]) { throw 'The README and installation guide must use the same Windows command' }
$python = (Get-Command python.exe -CommandType Application | Select-Object -First 1).Source

function Assert-Equal($expected, $actual, $what) {
    if ($expected -cne $actual) { throw "$($what): expected [$expected], got [$actual]" }
}

function Expect-InstallFailure([string]$message) {
    try { & $install } catch {
        if (-not $_.Exception.Message.Contains($message)) { throw }
        return
    }
    throw "The installer did not fail with '$message'"
}

function Start-ReleaseServer([string]$tag) {
    $portFile = Join-Path $scratch "port-$tag"
    $serverErrors = Join-Path $scratch "server-$tag.err"
    $serverScript = Join-Path $PSScriptRoot 'release_server.py'
    $installer = Join-Path $root 'install.ps1'
    $script:server = Start-Process -FilePath $python -ArgumentList "`"$serverScript`" `"$scratch`" $tag `"$installer`"" `
        -NoNewWindow -PassThru -RedirectStandardOutput $portFile -RedirectStandardError $serverErrors
    $port = 0
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        if ($server.HasExited) { throw "Release server stopped: $(Get-Content -LiteralPath $serverErrors -Raw)" }
        if ([int]::TryParse((Get-Content -LiteralPath $portFile -TotalCount 1), [ref]$port)) { break }
        Start-Sleep -Milliseconds 50
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($port -eq 0) { throw 'Release server did not announce its port' }
    return "http://127.0.0.1:$port"
}

function Stop-ReleaseServer {
    if ($server) {
        if (-not $server.HasExited) { $server.Kill() }
        $server.WaitForExit()
        $server.Dispose()
        $script:server = $null
    }
}

$id = [Guid]::NewGuid().ToString('N')
$scratch = Join-Path ([IO.Path]::GetTempPath()) "alter-zero-install-test-$id"
$registry = "Software\AlterZeroInstallerTest-$id"
$oldPath = $env:Path
$oldAppData = $env:LOCALAPPDATA
$oldTemp = $env:TEMP
$oldTmp = $env:TMP
$oldVersion = $env:ALTER_ZERO_VERSION
$oldBase = $env:ALTER_ZERO_INSTALL_BASE_URL
$oldShort = $env:ALTER_ZERO_INSTALL_AZ
$oldUpdate = $env:ALTER_ZERO_UPDATE_URL
$oldCheck = $env:ALTER_ZERO_UPDATE_CHECK
$oldProcessArch = $env:PROCESSOR_ARCHITECTURE
$oldWow64Arch = $env:PROCESSOR_ARCHITEW6432
$server = $null
$key = $null
$testKey = $null
Push-Location
try {
    New-Item -ItemType Directory -Path $scratch | Out-Null
    $zip = Join-Path $scratch $archiveFile.Name
    Copy-Item -LiteralPath $archiveFile.FullName -Destination $zip
    $hash = (Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant()
    $sums = Join-Path $scratch 'SHA256SUMS'
    $sumLine = "$hash  $($archiveFile.Name)`n"
    [IO.File]::WriteAllText($sums, $sumLine)

    $base = Start-ReleaseServer $tag

    $testKey = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($registry)
    $key = $testKey.CreateSubKey('Environment')
    $userPath = '%USERPROFILE%\Other tools;C:\Existing'
    $key.SetValue('Path', $userPath, [Microsoft.Win32.RegistryValueKind]::ExpandString)
    $raw = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
    $env:LOCALAPPDATA = Join-Path $scratch 'Local App Data'
    $dir = Join-Path $env:LOCALAPPDATA 'AlterZero\bin'
    $exe = Join-Path $dir 'alter-zero.exe'
    $short = Join-Path $dir 'az.exe'
    $processPath = "$env:SystemRoot\System32;$PSHOME"
    $env:Path = $processPath
    $env:ALTER_ZERO_VERSION = $null
    $env:ALTER_ZERO_INSTALL_AZ = $null
    $env:ALTER_ZERO_INSTALL_BASE_URL = $base
    $bootstrap = [scriptblock]::Create($line[0].Replace($installerUrl, "$env:ALTER_ZERO_INSTALL_BASE_URL/install.ps1"))
    $install = {
        # Keep the real HKCU:\Environment untouched, including on test failure.
        New-PSDrive -Name HKCU -PSProvider Registry -Root "HKEY_CURRENT_USER\$registry" -Scope Local | Out-Null
        $ErrorActionPreference = 'Continue'
        $ProgressPreference = 'Continue'
        $tag = 'caller tag'
        function Add-InstallPath { 'caller helper' }
        # Dot-source the command to match pasting it into this shell.
        . $bootstrap
        Assert-Equal 'Continue' $ErrorActionPreference 'Caller error preference'
        Assert-Equal 'Continue' $ProgressPreference 'Caller progress preference'
        Assert-Equal 'caller tag' $tag 'Caller variable'
        Assert-Equal 'caller helper' (Add-InstallPath) 'Caller function'
    }
    Set-Location -LiteralPath $scratch

    # Lie about the shell's architecture: only the native machine's ZIP is served.
    $env:PROCESSOR_ARCHITECTURE = if ($archiveArch -eq 'aarch64') { 'AMD64' } else { 'ARM64' }
    $env:PROCESSOR_ARCHITEW6432 = $env:PROCESSOR_ARCHITECTURE
    Move-Item -LiteralPath $zip -Destination "$zip.hidden"
    Expect-InstallFailure "Could not download $($archiveFile.Name)."
    Assert-Equal $false (Test-Path -LiteralPath $dir) 'Missing matching ZIP leaves no install directory'
    Assert-Equal $userPath ($key.GetValue('Path', $null, $raw)) 'Missing matching ZIP leaves the user Path alone'
    Move-Item -LiteralPath "$zip.hidden" -Destination $zip

    & $install
    Assert-Equal $exe (Get-Command alter-zero).Source 'Lookup from an unrelated directory'
    Assert-Equal "alter-zero $($tag.Substring(1))" (& alter-zero --version) 'Installed binary version'
    # The short command (docs/distribution/command-name.md): a hard link to the same file.
    Assert-Equal $short (Get-Command az).Source 'The short name resolves to this install'
    Assert-Equal "alter-zero $($tag.Substring(1))" (& az --version) 'The short name runs the installed binary'
    Assert-Equal "$userPath;$dir" ($key.GetValue('Path', $null, $raw)) 'Persistent user Path preserves existing entries'
    Assert-Equal 'ExpandString' ($key.GetValueKind('Path').ToString()) 'User Path registry type'
    Assert-Equal "$processPath;$dir" $env:Path 'Current shell Path'
    $installedHash = (Get-FileHash -LiteralPath $exe).Hash

    $lock = [IO.File]::Open($exe, 'Open', 'Read', 'Read')
    try { Expect-InstallFailure 'Close Alter Zero' } finally { $lock.Dispose() }
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $exe).Hash 'Failed replacement preserved existing binary'

    [IO.File]::WriteAllText($sums, "$('0' * 64)  $($archiveFile.Name)`n")
    Expect-InstallFailure 'checksum mismatch'
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $exe).Hash 'Bad checksum preserved existing binary'
    Remove-Item -LiteralPath $sums
    Expect-InstallFailure 'SHA256SUMS'
    Assert-Equal "$userPath;$dir" ($key.GetValue('Path', $null, $raw)) 'Failed installs left the user Path alone'

    [IO.File]::WriteAllText($sums, $sumLine)
    [IO.File]::WriteAllText($exe, 'Stale binary to be replaced')
    $existing = "$userPath;%LOCALAPPDATA%\ALTERZERO\bin\"
    $key.SetValue('Path', $existing, [Microsoft.Win32.RegistryValueKind]::ExpandString)
    $env:ALTER_ZERO_VERSION = $tag.Substring(1)
    $otherDir = Join-Path $scratch 'Another install'
    [IO.Directory]::CreateDirectory($otherDir) | Out-Null
    $otherExe = Join-Path $otherDir 'alter-zero.exe'
    [IO.File]::WriteAllText($otherExe, 'Earlier on PATH')
    $env:Path = "$otherDir;$processPath;$dir"
    $warnings = (& $install 3>&1) -join "`n"
    if (-not $warnings.Contains($otherExe) -or -not $warnings.Contains($exe)) {
        throw 'Expected a warning identifying the earlier command and how to run the new one'
    }
    Assert-Equal $otherExe (Get-Command alter-zero).Source 'Reinstall preserved command precedence'
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $exe).Hash 'Reinstall replaced the stale binary'
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $short).Hash 'Reinstall remade the short name'
    Assert-Equal $existing ($key.GetValue('Path', $null, $raw)) 'No duplicate user Path entry on reinstall'
    Assert-Equal "$otherDir;$processPath;$dir" $env:Path 'No duplicate process Path entry on reinstall'
    Assert-Equal 2 @(Get-ChildItem -LiteralPath $dir -Force).Count 'Only the executable and its short name remain in the install directory'

    # Another az on PATH (the Azure CLI's, say) keeps the name.
    Remove-Item -LiteralPath $short
    $otherAz = Join-Path $otherDir 'az.exe'
    [IO.File]::WriteAllText($otherAz, 'Another az')
    $said = (& $install 6>&1 3>&1) -join "`n"
    if (-not $said.Contains($otherAz)) { throw 'Expected the installer to name the az it left alone' }
    if ([IO.File]::Exists($short)) { throw 'The installer linked az.exe beside another az' }
    Assert-Equal $otherAz (Get-Command az).Source 'Another az keeps its name'
    Remove-Item -LiteralPath $otherAz

    # The name free again, the next install links it.
    & $install
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $short).Hash 'The short name is linked once the name is free'

    # Switched off, in any spelling of off, the installer takes back the
    # az.exe it made: left behind, the hard link would keep running the
    # binary this install replaced.
    $env:ALTER_ZERO_INSTALL_AZ = ' Off '
    & $install
    if ([IO.File]::Exists($short)) { throw 'ALTER_ZERO_INSTALL_AZ=Off left az.exe behind' }
    Assert-Equal 1 @(Get-ChildItem -LiteralPath $dir -Force).Count 'Without the short name only the executable is installed'

    # The real CLI must check even when automatic checks are off. Keep its
    # repository independent of the one-liner's pin and download location.
    $env:ALTER_ZERO_UPDATE_CHECK = '0'
    $env:ALTER_ZERO_UPDATE_URL = $base
    $env:ALTER_ZERO_INSTALL_BASE_URL = 'http://127.0.0.1:1'
    $message = (& $exe update) -join ' '
    Assert-Equal 0 $LASTEXITCODE 'Already current'
    if (-not $message.Contains('is the newest release')) { throw $message }
    Stop-ReleaseServer

    # A tiny native program stands in for the next release. The test must
    # observe both names change version while one of them is running.
    $next = 'v999.0.0'
    $stem = "alter-zero-$next-$archiveArch-pc-windows-msvc"
    $source = Join-Path $scratch 'next.rs'
    $candidate = Join-Path $scratch 'next.exe'
    [IO.File]::WriteAllText($source, 'fn main() { println!("alter-zero 999.0.0"); }')
    $env:Path = $oldPath
    rustc $source -o $candidate
    if ($LASTEXITCODE -ne 0) { throw 'Could not build the update fixture' }
    $env:Path = "$processPath;$dir"
    $archive = Join-Path $scratch "$stem.zip"
    $release = [IO.Compression.ZipFile]::Open($archive, 'Create')
    try {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($release, $candidate, "$stem/alter-zero.exe") | Out-Null
    } finally { $release.Dispose() }
    $env:ALTER_ZERO_UPDATE_URL = Start-ReleaseServer $next
    $env:ALTER_ZERO_INSTALL_AZ = $null
    New-Item -ItemType HardLink -Path $short -Value $exe | Out-Null
    [IO.File]::WriteAllText($sums, "$('0' * 64)  $stem.zip")
    & $short update
    Assert-Equal 1 $LASTEXITCODE 'Checksum mismatch fails the command'
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $exe).Hash 'Bad update preserved the binary'
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $short).Hash 'Bad update preserved the link'

    [IO.File]::WriteAllText($sums, "$((Get-FileHash -LiteralPath $archive).Hash)  $stem.zip")
    $lock = [IO.File]::Open($exe, 'Open', 'Read', 'Read')
    try {
        & $exe update
        Assert-Equal 1 $LASTEXITCODE 'Locked file fails the update'
    } finally { $lock.Dispose() }
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $exe).Hash 'Locked update preserved the binary'
    Assert-Equal $installedHash (Get-FileHash -LiteralPath $short).Hash 'Locked update preserved the link'

    Copy-Item -LiteralPath $exe -Destination $otherExe -Force
    # The shell may exit immediately after the command, taking any cleanup
    # helper with it. Leave only the two commands in the install directory.
    $env:TEMP = $scratch
    $env:TMP = $scratch
    & $short update
    Assert-Equal 0 $LASTEXITCODE 'az update'
    Assert-Equal 2 @(Get-ChildItem -LiteralPath $dir -Force).Count 'Update left only the two commands'
    Assert-Equal 'alter-zero 999.0.0' (& $exe --version) 'Updated long name'
    Assert-Equal 'alter-zero 999.0.0' (& $short --version) 'Updated short name'

    Assert-Equal 'HardLink' (Get-Item -LiteralPath $short).LinkType 'Updated short name remains a hard link'
    # The old image stays mapped until the command exits. Only its
    # removal can finish after the shell sees the new version.
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    while (@(Get-ChildItem -LiteralPath $scratch -Filter '.alter-zero-*.bak' -Force).Count -gt 0 -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 100
    }
    Assert-Equal 0 @(Get-ChildItem -LiteralPath $scratch -Filter '.alter-zero-*.bak' -Force).Count 'Update removed the old executable'

    $env:TEMP = $oldTemp
    $env:TMP = $oldTmp
    [IO.File]::WriteAllText($otherAz, 'Unrelated program')
    & $otherExe update
    Assert-Equal 0 $LASTEXITCODE 'Manual ZIP update'
    Assert-Equal 'alter-zero 999.0.0' (& $otherExe --version) 'Updated manual copy in place'
    Assert-Equal 'Unrelated program' ([IO.File]::ReadAllText($otherAz)) 'Unrelated az.exe preserved'
    Write-Host "Windows installer selftest passed for $archiveArch on PowerShell $($PSVersionTable.PSVersion)"
} finally {
    Pop-Location
    $env:Path = $oldPath
    $env:LOCALAPPDATA = $oldAppData
    $env:TEMP = $oldTemp
    $env:TMP = $oldTmp
    $env:ALTER_ZERO_VERSION = $oldVersion
    $env:ALTER_ZERO_INSTALL_BASE_URL = $oldBase
    $env:ALTER_ZERO_INSTALL_AZ = $oldShort
    $env:ALTER_ZERO_UPDATE_URL = $oldUpdate
    $env:ALTER_ZERO_UPDATE_CHECK = $oldCheck
    $env:PROCESSOR_ARCHITECTURE = $oldProcessArch
    $env:PROCESSOR_ARCHITEW6432 = $oldWow64Arch
    if ($key) { $key.Dispose() }
    if ($testKey) {
        $testKey.Dispose()
        [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($registry)
    }
    Stop-ReleaseServer
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
