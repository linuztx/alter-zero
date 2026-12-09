# Build and verify the native Windows release ZIP (docs/distribution/release.md).
[CmdletBinding()]
param([string]$Dist, [string]$Target)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
if (-not $Dist) { $Dist = Join-Path $root 'dist' }
$distDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Dist)

Push-Location -LiteralPath $root
try {
    if (-not $Target) {
        $Target = rustc --print host-tuple
        if ($LASTEXITCODE -ne 0) { throw 'Could not determine the Rust host target' }
    }
    if ($Target -cnotin 'x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc') {
        throw "Unsupported Windows release target '$Target'. Use x86_64-pc-windows-msvc or aarch64-pc-windows-msvc."
    }
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    $manifest = $metadata.packages | Where-Object { $_.manifest_path -eq (Join-Path $root 'Cargo.toml') }
    if (-not $manifest) { throw 'Cargo did not report the release package' }
    $name = $manifest.name
    $version = $manifest.version

    # A downloaded executable must not need the Visual C++ Redistributable.
    # Keep the static CRT flag local to this build and to this target.
    $flagsVar = 'CARGO_TARGET_' + $Target.ToUpperInvariant().Replace('-', '_') + '_RUSTFLAGS'
    $priorFlags = [Environment]::GetEnvironmentVariable($flagsVar)
    try {
        [Environment]::SetEnvironmentVariable($flagsVar, "$priorFlags -Ctarget-feature=+crt-static".Trim())
        cargo build --profile dist --locked --target $Target
        if ($LASTEXITCODE -ne 0) { throw "Windows release build failed for $Target" }
    } finally {
        if ($null -eq $priorFlags) {
            Remove-Item -LiteralPath "Env:$flagsVar"
        } else {
            [Environment]::SetEnvironmentVariable($flagsVar, $priorFlags)
        }
    }
} finally {
    Pop-Location
}

Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$stem = "$name-v$version-$Target"
$exe = "$name.exe"
$program = Join-Path $metadata.target_directory "$Target/dist/$exe"
$scratch = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    $archive = Join-Path $scratch "$stem.zip"
    $zip = [IO.Compression.ZipFile]::Open($archive, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in @($exe, 'LICENSE', 'README.md', 'CHANGELOG.md')) {
            $source = if ($file -eq $exe) { $program } else { Join-Path $root $file }
            # ZIP paths use '/', even under Windows PowerShell 5.1.
            $entry = $zip.CreateEntry("$stem/$file")
            $entry.LastWriteTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
            $inputFile = [IO.File]::OpenRead($source)
            try {
                $outputFile = $entry.Open()
                try { $inputFile.CopyTo($outputFile) } finally { $outputFile.Dispose() }
            } finally {
                $inputFile.Dispose()
            }
        }
    } finally {
        $zip.Dispose()
    }

    $unpacked = Join-Path $scratch 'unpacked'
    [IO.Compression.ZipFile]::ExtractToDirectory($archive, $unpacked)
    $actual = & (Join-Path $unpacked "$stem/$exe") --version
    if ($LASTEXITCODE -ne 0 -or ($actual -join "`n") -cne "$name $version") {
        throw "Packaged $exe --version printed '$actual'; expected '$name $version'"
    }
    Write-Host "Packaged $exe --version: $actual"

    $zipName = "$stem.zip"
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$archive.sha256", "$hash  $zipName`n")
    New-Item -ItemType Directory -Path $distDir -Force | Out-Null
    Move-Item -LiteralPath $archive, "$archive.sha256" -Destination $distDir -Force
    Write-Host "Built $(Join-Path $distDir $zipName) and its SHA-256 checksum"
} finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
