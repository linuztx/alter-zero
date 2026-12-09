# Per-user Windows installer for Alter Zero (docs/distribution/release.md).
# Run in the current PowerShell session so its PATH updates immediately:
# irm 'https://raw.githubusercontent.com/linuztx/alter-zero/main/install.ps1' -UseBasicParsing -TimeoutSec 30 -ErrorAction Stop | iex

# Invoke-Expression runs in its caller; keep installer state in a child scope.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    function Add-InstallPath([string]$PathValue, [string]$Directory, [bool]$Expandable) {
        foreach ($entry in ($PathValue -split ';')) {
            if ($Expandable) { $entry = [Environment]::ExpandEnvironmentVariables($entry) }
            $normalized = $entry.Replace('/', '\').TrimEnd('\')
            if ([string]::Equals($normalized, $Directory, [StringComparison]::OrdinalIgnoreCase)) {
                return $PathValue
            }
        }
        if ($PathValue) { return "$PathValue;$Directory" }
        return $Directory
    }

    function Send-EnvironmentChange {
        # Preserve REG_EXPAND_SZ ourselves instead of using SetEnvironmentVariable
        # on the user Path. Send the same notification for newly launched shells.
        $result = [UIntPtr]::Zero
        # HWND_BROADCAST, WM_SETTINGCHANGE, SMTO_ABORTIFHUNG.
        $sent = [AlterZeroInstaller.NativeMethods]::SendMessageTimeout(
            [IntPtr]0xffff, 0x001a, [UIntPtr]::Zero, 'Environment', 2, 100, [ref]$result)
        if ($sent -eq [IntPtr]::Zero) { throw 'Windows did not acknowledge the environment change' }
    }

    function Set-UserInstallPath([string]$Directory) {
        $registryPath = 'HKCU:\Environment'
        if (-not (Test-Path -LiteralPath $registryPath)) { New-Item -Path $registryPath | Out-Null }
        $key = Get-Item -LiteralPath $registryPath
        try {
            $previous = $key.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            $kind = if ($null -eq $previous) { 'String' } else { $key.GetValueKind('Path').ToString() }
            if ($kind -notin 'String', 'ExpandString') { throw 'The existing User Path is not a string' }
            $next = Add-InstallPath $previous $Directory ($kind -eq 'ExpandString')
            if ($next -ceq $previous) { return }
            Set-ItemProperty -LiteralPath $registryPath -Name Path -Value $next -Type $kind
        } finally {
            $key.Dispose()
        }
        try { Send-EnvironmentChange } catch {
            Write-Warning 'User Path was saved. If new terminals do not pick it up, sign out and back in.'
        }
    }

    $unsupported = 'This installer requires native Windows x64 or ARM64. In WSL, use install.sh instead.'
    if ($env:OS -ne 'Windows_NT') { throw $unsupported }

    # The shell can be emulated; ask Windows for the native machine, not the process architecture.
    if (-not ('AlterZeroInstaller.NativeMethods' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

namespace AlterZeroInstaller {
    public static class NativeMethods {
        [DllImport("kernel32.dll")]
        private static extern IntPtr GetCurrentProcess();

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool IsWow64Process2(IntPtr process, out ushort processMachine, out ushort nativeMachine);

        public static ushort GetNativeMachine() {
            ushort processMachine, nativeMachine;
            if (!IsWow64Process2(GetCurrentProcess(), out processMachine, out nativeMachine)) {
                throw new InvalidOperationException("Could not determine the native Windows architecture (Win32 error "
                    + Marshal.GetLastWin32Error() + ").");
            }
            return nativeMachine;
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern IntPtr SendMessageTimeout(IntPtr window, uint message,
            UIntPtr wParam, string lParam, uint flags, uint timeout, out UIntPtr result);
    }
}
'@
    }
    switch ([AlterZeroInstaller.NativeMethods]::GetNativeMachine()) {
        0x8664 { $arch = 'x64'; $target = 'x86_64-pc-windows-msvc' }
        0xaa64 { $arch = 'ARM64'; $target = 'aarch64-pc-windows-msvc' }
        default { throw $unsupported }
    }
    if (-not $env:LOCALAPPDATA -or $env:LOCALAPPDATA.Contains(';')) {
        throw 'LOCALAPPDATA must name a Windows directory that can be added to PATH.'
    }
    $dir = Join-Path $env:LOCALAPPDATA 'AlterZero\bin'
    $exe = Join-Path $dir 'alter-zero.exe'

    $base = 'https://github.com/linuztx/alter-zero'
    if ($env:ALTER_ZERO_INSTALL_BASE_URL) { $base = $env:ALTER_ZERO_INSTALL_BASE_URL.TrimEnd('/') }
    $tag = $env:ALTER_ZERO_VERSION
    if ($tag) {
        if ($tag -cnotlike 'v*') { $tag = "v$tag" }
    } else {
        $latest = Invoke-WebRequest -UseBasicParsing -TimeoutSec 30 -Method Head -Uri "$base/releases/latest"
        $uri = if ($PSVersionTable.PSVersion.Major -eq 5) { $latest.BaseResponse.ResponseUri } else {
            $latest.BaseResponse.RequestMessage.RequestUri
        }
        if ($uri.AbsolutePath -cnotmatch '/releases/tag/([^/]+)\z') {
            throw "Could not work out the latest release at $base. Pin one with ALTER_ZERO_VERSION=vX.Y.Z."
        }
        $tag = [uri]::UnescapeDataString($Matches[1])
    }
    if ($tag -cnotmatch '\Av(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?\z') {
        throw "Invalid release tag '$tag'. Expected vX.Y.Z."
    }
    $version = $tag.Substring(1)
    $stem = "alter-zero-$tag-$target"
    $zipName = "$stem.zip"
    $download = "$base/releases/download/$tag"
    $id = [Guid]::NewGuid().ToString('N')
    $scratch = Join-Path ([IO.Path]::GetTempPath()) "alter-zero-install-$id"
    $staged = Join-Path $dir ".alter-zero-$id.tmp"

    Write-Host "Installing Alter Zero $tag for Windows $arch..."
    [IO.Directory]::CreateDirectory($scratch) | Out-Null
    try {
        $archive = Join-Path $scratch $zipName
        $sums = Join-Path $scratch 'SHA256SUMS'
        try {
            Invoke-WebRequest -UseBasicParsing -TimeoutSec 120 -Uri "$download/$zipName" -OutFile $archive
        } catch {
            throw "Could not download $zipName. Check your connection and that the release includes a Windows $arch ZIP ($download/$zipName). $($_.Exception.Message)"
        }
        try {
            Invoke-WebRequest -UseBasicParsing -TimeoutSec 30 -Uri "$download/SHA256SUMS" -OutFile $sums
        } catch {
            throw "Could not download SHA256SUMS for $tag. Refusing to install an unverified ZIP. $($_.Exception.Message)"
        }
        $pattern = '\A[0-9a-fA-F]{64}  ' + [regex]::Escape($zipName) + '\z'
        $lines = @(Get-Content -LiteralPath $sums | Where-Object { $_ -cmatch $pattern })
        if ($lines.Count -ne 1) { throw "SHA256SUMS must list exactly one checksum for $zipName." }
        $actual = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash
        if ($actual -ne $lines[0].Substring(0, 64)) { throw "SHA-256 checksum mismatch for $zipName." }

        # Extract only the expected entry, to a path we choose, before installing it.
        Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
        $candidate = Join-Path $scratch 'alter-zero.exe'
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            $entry = $zip.GetEntry("$stem/alter-zero.exe")
            if (-not $entry) { throw "The ZIP does not contain $stem/alter-zero.exe." }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $candidate)
        } finally {
            $zip.Dispose()
        }
        $reported = & $candidate --version
        if ($LASTEXITCODE -ne 0 -or ($reported -join "`n") -cne "alter-zero $version") {
            throw "The downloaded binary did not report 'alter-zero $version'."
        }

        [IO.Directory]::CreateDirectory($dir) | Out-Null
        [IO.File]::Copy($candidate, $staged)
        if ([IO.File]::Exists($exe)) {
            # ReplaceFile can fail after moving the old executable. Keep a backup
            # in that case rather than deleting the only remaining copy.
            $backup = "$staged.bak"
            try { [IO.File]::Replace($staged, $exe, $backup) } catch {
                $recovery = if ([IO.File]::Exists($backup)) { " Previous executable saved at $backup." }
                throw "Could not replace $exe. Close Alter Zero if it is running, then retry.$recovery $($_.Exception.Message)"
            }
            Remove-Item -LiteralPath $backup -Force
        } else {
            [IO.File]::Move($staged, $exe)
        }
    } finally {
        Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
    }

    $env:Path = Add-InstallPath $env:Path $dir $false
    try { Set-UserInstallPath $dir } catch {
        throw "Installed $exe, but could not save the user Path. Add '$dir' to your user Path manually. $($_.Exception.Message)"
    }
    Write-Host "Installed $reported to $exe"
    $command = Get-Command alter-zero -ErrorAction SilentlyContinue
    $run = "& '" + $exe.Replace("'", "''") + "'"
    if (-not $command) {
        Write-Warning "PowerShell could not resolve 'alter-zero'. To run this install: $run"
    } elseif ($command.CommandType -ne 'Application' -or -not [string]::Equals(
        $command.Source.Replace('/', '\'), $exe, [StringComparison]::OrdinalIgnoreCase)) {
        Write-Warning "'alter-zero' resolves to '$($command.Definition)' first. To run this install: $run"
    } else {
        Write-Host 'Run alter-zero --version to verify, or alter-zero to start.'
    }
}
