[CmdletBinding()]
param(
    [string]$Version = $(if ($env:LH_VERSION) { $env:LH_VERSION } else { "latest" }),
    [string]$InstallDir = $(if ($env:LH_INSTALL_DIR) { $env:LH_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "lh\bin" }),
    [switch]$ModifyPath,
    [string]$ReleaseApiUrl = $(if ($env:LH_RELEASE_API_URL) { $env:LH_RELEASE_API_URL } else { "https://api.github.com/repos/Junxiao-Liao/lh/releases" }),
    [string]$ReleaseDownloadUrl = $(if ($env:LH_RELEASE_DOWNLOAD_URL) { $env:LH_RELEASE_DOWNLOAD_URL } else { "https://github.com/Junxiao-Liao/lh/releases/download" })
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

function Resolve-ReleaseTag {
    param([string]$Requested)
    if ([string]::IsNullOrWhiteSpace($Requested) -or $Requested -eq "latest") {
        $headers = @{
            "Accept"     = "application/vnd.github+json"
            "User-Agent" = "lh-installer"
        }
        $meta = Invoke-RestMethod -Uri "$ReleaseApiUrl/latest" -Headers $headers
        if ([string]::IsNullOrWhiteSpace($meta.tag_name)) {
            throw "Could not determine latest release tag from $ReleaseApiUrl/latest"
        }
        return [string]$meta.tag_name
    }
    if ($Requested.StartsWith("v")) {
        return $Requested
    }
    return "v$Requested"
}

function Assert-Checksum {
    param(
        [string]$SumsPath,
        [string]$AssetName,
        [string]$ArchivePath
    )
    $expected = $null
    foreach ($line in Get-Content -LiteralPath $SumsPath) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?\.?/?(.+?)\s*$') {
            if ($Matches[2] -eq $AssetName) {
                $expected = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }
    if ([string]::IsNullOrWhiteSpace($expected)) {
        throw "Checksum entry for $AssetName not found in SHA256SUMS.txt"
    }
    $actual = (Get-FileHash -LiteralPath $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "Checksum mismatch for $AssetName (expected $expected, got $actual)"
    }
}

$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
if ($arch -ne [System.Runtime.InteropServices.Architecture]::X64) {
    throw "Unsupported Windows architecture $arch (supported: x86_64)"
}

$variant = "slim"
$target = "x86_64-pc-windows-msvc"
$tag = Resolve-ReleaseTag -Requested $Version
$asset = "lh-$variant-$target.zip"

$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("lh-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null

try {
    $sumsPath = Join-Path $tempDir "SHA256SUMS.txt"
    $archivePath = Join-Path $tempDir $asset
    $extractDir = Join-Path $tempDir "extract"
    New-Item -ItemType Directory -Force -Path $extractDir | Out-Null

    Write-Host "Downloading lh $tag ($variant, $target)..."
    $headers = @{ "User-Agent" = "lh-installer" }
    Invoke-WebRequest -Uri "$ReleaseDownloadUrl/$tag/SHA256SUMS.txt" -Headers $headers -OutFile $sumsPath
    Invoke-WebRequest -Uri "$ReleaseDownloadUrl/$tag/$asset" -Headers $headers -OutFile $archivePath

    Assert-Checksum -SumsPath $sumsPath -AssetName $asset -ArchivePath $archivePath
    Expand-Archive -LiteralPath $archivePath -DestinationPath $extractDir -Force

    $extractedExe = Join-Path $extractDir "lh.exe"
    if (-not (Test-Path -LiteralPath $extractedExe -PathType Leaf)) {
        throw "Archive $asset did not contain lh.exe"
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $dest = Join-Path $InstallDir "lh.exe"
    $staged = Join-Path $InstallDir ("lh.exe.new." + $PID)
    $backup = Join-Path $InstallDir ("lh.exe.old." + $PID)

    Copy-Item -LiteralPath $extractedExe -Destination $staged -Force
    try {
        if (Test-Path -LiteralPath $dest) {
            Move-Item -LiteralPath $dest -Destination $backup -Force
        }
        Move-Item -LiteralPath $staged -Destination $dest -Force
        if (Test-Path -LiteralPath $backup) {
            Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue
        }
    } catch {
        if ((Test-Path -LiteralPath $backup) -and (-not (Test-Path -LiteralPath $dest))) {
            Move-Item -LiteralPath $backup -Destination $dest -Force -ErrorAction SilentlyContinue
        }
        if (Test-Path -LiteralPath $staged) {
            Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
        }
        throw
    }

    Write-Host "Installed binary: $dest"
    Write-Host "Release: $tag ($variant)"
    Write-Host "Preserved user state: $(Join-Path $env:USERPROFILE '.local\share\lh')"
    try { & $dest install official *> $null } catch { }

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $entries = if ($userPath) { $userPath -split ';' | Where-Object { $_ -ne '' } } else { @() }
    $onPath = $entries | Where-Object { $_.TrimEnd('\') -ieq $InstallDir.TrimEnd('\') }
    if (-not $onPath) {
        if ($ModifyPath) {
            $newPath = if ([string]::IsNullOrWhiteSpace($userPath)) { $InstallDir } else { "$userPath;$InstallDir" }
            [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
            Write-Host "Updated user PATH with $InstallDir (restart your terminal to use it)."
        } else {
            Write-Host "Add $InstallDir to PATH to run lh directly (or re-run with -ModifyPath)."
        }
    }

    Write-Host "Update later with 'lh update'; remove binary with 'lh uninstall'."
} finally {
    if (Test-Path -LiteralPath $tempDir) {
        Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
