[CmdletBinding()]
param(
    [string]$Version = $(if ($env:LH_VERSION) { $env:LH_VERSION } else { "latest" }),
    [string]$InstallDir = $(if ($env:LH_INSTALL_DIR) { $env:LH_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "lh\bin" }),
    [switch]$ModifyPath,
    [switch]$NoModifyPath,
    [switch]$NonInteractive,
    [switch]$Yes,
    [string]$ReleaseApiUrl = $(if ($env:LH_RELEASE_API_URL) { $env:LH_RELEASE_API_URL } else { "https://api.github.com/repos/Junxiao-Liao/lh/releases" }),
    [string]$ReleaseDownloadUrl = $(if ($env:LH_RELEASE_DOWNLOAD_URL) { $env:LH_RELEASE_DOWNLOAD_URL } else { "https://github.com/Junxiao-Liao/lh/releases/download" })
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
Add-Type -AssemblyName System.Net.Http

if ($ModifyPath -and $NoModifyPath) {
    throw "Cannot specify both -ModifyPath and -NoModifyPath."
}

$isNonInteractive = $NonInteractive.IsPresent -or $Yes.IsPresent -or ($env:LH_NON_INTERACTIVE -eq "1")

function Assert-ValidTag {
    param([string]$TagValue)
    if ([string]::IsNullOrWhiteSpace($TagValue) -or ($TagValue -notmatch '^[0-9A-Za-z][0-9A-Za-z._-]*$') -or $TagValue.Contains('..')) {
        throw "Invalid release tag: '$TagValue'"
    }
}

function Assert-AllowedUrl {
    param([string]$Url)
    $uri = $null
    if (-not [System.Uri]::TryCreate($Url, [System.UriKind]::Absolute, [ref]$uri)) {
        throw "Invalid URL: '$Url'"
    }
    if ($uri.Scheme -eq "https") {
        return
    }
    if ($uri.Scheme -eq "http" -and ($uri.Host -eq "127.0.0.1" -or $uri.Host -eq "localhost" -or $uri.Host -eq "::1" -or $uri.Host -eq "[::1]")) {
        return
    }
    throw "Refusing insecure URL '$Url' (HTTPS is required)"
}

function Format-ByteSize {
    param([long]$Bytes)
    if ($Bytes -ge 1048576) {
        return ("{0:F1} MB" -f ($Bytes / 1048576))
    }
    if ($Bytes -ge 1024) {
        return ("{0:F0} KB" -f ($Bytes / 1024))
    }
    return "$Bytes B"
}

function Format-Rate {
    param([double]$BytesPerSec)
    if ($BytesPerSec -ge 1073741824) {
        return ("{0:F1} GB/s" -f ($BytesPerSec / 1073741824))
    }
    if ($BytesPerSec -ge 1048576) {
        return ("{0:F1} MB/s" -f ($BytesPerSec / 1048576))
    }
    if ($BytesPerSec -ge 1024) {
        return ("{0:F1} KB/s" -f ($BytesPerSec / 1024))
    }
    return ("{0:F0} B/s" -f [Math]::Max(0, $BytesPerSec))
}

function Get-SafeConsoleWidth {
    try {
        $width = [Console]::WindowWidth
        if ($width -gt 0) {
            return $width
        }
    } catch {
    }
    return 80
}

function Write-StageLine {
    param(
        [int]$Step,
        [int]$Total,
        [string]$Label
    )
    [Console]::Error.WriteLine("[$Step/$Total] $Label")
}

function Resolve-ReleaseTag {
    param([string]$Requested)
    if ([string]::IsNullOrWhiteSpace($Requested) -or $Requested -eq "latest") {
        $latestUrl = "$ReleaseApiUrl/latest"
        Assert-AllowedUrl -Url $latestUrl
        $headers = @{
            "Accept"     = "application/vnd.github+json"
            "User-Agent" = "lh-installer"
        }
        $meta = Invoke-RestMethod -Uri $latestUrl -Headers $headers
        if ([string]::IsNullOrWhiteSpace($meta.tag_name)) {
            throw "Could not determine latest release tag from $latestUrl"
        }
        $resolved = [string]$meta.tag_name
        Assert-ValidTag -TagValue $resolved
        return $resolved
    }
    $trimmed = $Requested.Trim()
    Assert-ValidTag -TagValue $trimmed
    return $trimmed
}

function Download-ArchiveWithProgress {
    param(
        [string]$Url,
        [string]$OutFile,
        [string]$Tag,
        [string]$Variant,
        [bool]$ShowProgress
    )
    Assert-AllowedUrl -Url $Url
    $client = New-Object System.Net.Http.HttpClient
    $client.DefaultRequestHeaders.UserAgent.ParseAdd("lh-installer")
    $response = $null
    $responseStream = $null
    $fileStream = $null
    $wroteLiveLine = $false
    $lastLineLen = 0
    try {
        $response = $client.GetAsync($Url, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
        $null = $response.EnsureSuccessStatusCode()
        Assert-AllowedUrl -Url $response.RequestMessage.RequestUri.AbsoluteUri

        $contentLength = $response.Content.Headers.ContentLength
        if ($null -ne $contentLength -and $contentLength -gt 0) {
            $sizeText = Format-ByteSize -Bytes ([long]$contentLength)
            Write-StageLine -Step 2 -Total 4 -Label "Downloading lh $Tag ($Variant, $sizeText)..."
        } else {
            Write-StageLine -Step 2 -Total 4 -Label "Downloading lh $Tag ($Variant)..."
        }

        $responseStream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
        $fileStream = [System.IO.File]::Open($OutFile, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
        $buffer = New-Object byte[] 65536
        [long]$totalRead = 0
        $totalBytes = if ($null -ne $contentLength -and $contentLength -gt 0) { [long]$contentLength } else { 0 }
        $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
        [long]$lastDrawMs = -50

        while (($read = $responseStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
            $fileStream.Write($buffer, 0, $read)
            $totalRead += $read
            if ($ShowProgress) {
                $elapsedMs = $stopwatch.ElapsedMilliseconds
                $finished = ($totalBytes -gt 0) -and ($totalRead -ge $totalBytes)
                if ($finished -or (($elapsedMs - $lastDrawMs) -ge 50)) {
                    $lastDrawMs = $elapsedMs
                    $elapsedSecs = $stopwatch.Elapsed.TotalSeconds
                    $rateText = if ($elapsedSecs -ge 0.05 -and $totalRead -gt 0) {
                        "  (" + (Format-Rate -BytesPerSec ($totalRead / $elapsedSecs)) + ")"
                    } else {
                        ""
                    }
                    $maxCols = [Math]::Max(1, (Get-SafeConsoleWidth) - 1)
                    if ($totalBytes -gt 0) {
                        $pct = [int][Math]::Min(100, [Math]::Floor(($totalRead * 100) / $totalBytes))
                        $dlText = Format-ByteSize -Bytes $totalRead
                        $totText = Format-ByteSize -Bytes $totalBytes
                        $suffix = (" {0,3}%  {1} / {2}{3}" -f $pct, $dlText, $totText, $rateText)
                        $barWidth = [Math]::Min(20, $maxCols - (2 + 2 + $suffix.Length))
                        if ($barWidth -ge 6) {
                            $filled = [int][Math]::Min($barWidth, [Math]::Floor(($pct * $barWidth) / 100))
                            $bar = ("#" * $filled) + ("-" * ($barWidth - $filled))
                            $line = "  [$bar]$suffix"
                        } else {
                            $compact = "  $pct%  $dlText / $totText"
                            if ($compact.Length -gt $maxCols) {
                                $line = $compact.Substring(0, $maxCols)
                            } else {
                                $line = $compact
                            }
                        }
                    } else {
                        $dlText = Format-ByteSize -Bytes $totalRead
                        $elapsedText = "{0:F1}s" -f $elapsedSecs
                        $rawLine = "  $dlText$rateText  $elapsedText"
                        if ($rawLine.Length -gt $maxCols) {
                            $line = $rawLine.Substring(0, $maxCols)
                        } else {
                            $line = $rawLine
                        }
                    }
                    $padLen = [Math]::Max(0, [Math]::Min($lastLineLen, $maxCols) - $line.Length)
                    $padded = $line + (" " * $padLen)
                    $lastLineLen = $line.Length
                    [Console]::Error.Write("`r" + $padded)
                    $wroteLiveLine = $true
                }
            }
        }
    } finally {
        if ($wroteLiveLine) {
            [Console]::Error.WriteLine()
        }
        if ($null -ne $fileStream) { $fileStream.Dispose() }
        if ($null -ne $responseStream) { $responseStream.Dispose() }
        if ($null -ne $response) { $response.Dispose() }
        $client.Dispose()
    }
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

function Broadcast-EnvironmentChange {
    try {
        if (-not ("LhNativeMethods" -as [type])) {
            Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class LhNativeMethods {
    [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Auto)]
    public static extern IntPtr SendMessageTimeout(
        IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam,
        uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
}
"@
        }
        $result = [UIntPtr]::Zero
        $null = [LhNativeMethods]::SendMessageTimeout([IntPtr]0xffff, 0x001A, [UIntPtr]::Zero, "Environment", 2, 5000, [ref]$result)
    } catch {
    }
}

function Update-UserPathRegistry {
    param([string]$TargetDir)
    $envKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
    if ($null -eq $envKey) {
        throw "Could not open HKCU:\Environment registry key."
    }
    try {
        $rawUserPath = [string]$envKey.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $valueNames = $envKey.GetValueNames()
        $valueKind = if ($valueNames -contains "Path") {
            $envKey.GetValueKind("Path")
        } else {
            [Microsoft.Win32.RegistryValueKind]::ExpandString
        }
        $trimmed = $rawUserPath.TrimEnd(';')
        $newPath = if ([string]::IsNullOrWhiteSpace($trimmed)) { $TargetDir } else { "$trimmed;$TargetDir" }
        $envKey.SetValue("Path", $newPath, $valueKind)
        Broadcast-EnvironmentChange
    } finally {
        $envKey.Dispose()
    }
}

function Test-DirInUserPath {
    param([string]$TargetDir)
    $envKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $false)
    if ($null -eq $envKey) {
        return $false
    }
    try {
        $rawUserPath = [string]$envKey.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $entries = if ($rawUserPath) { $rawUserPath -split ';' | Where-Object { $_ -ne '' } } else { @() }
        $expandedTarget = [Environment]::ExpandEnvironmentVariables($TargetDir).TrimEnd('\')
        $match = $entries | Where-Object {
            [Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') -ieq $expandedTarget
        }
        return ($null -ne $match -and @($match).Count -gt 0)
    } finally {
        $envKey.Dispose()
    }
}

$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
if ($arch -ne [System.Runtime.InteropServices.Architecture]::X64) {
    throw "Unsupported Windows architecture $arch (supported: x86_64)"
}

$variant = "slim"
$target = "x86_64-pc-windows-msvc"

Write-StageLine -Step 1 -Total 4 -Label "Resolving release version..."
$tag = Resolve-ReleaseTag -Requested $Version
$asset = "lh-$variant-$target.zip"

$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("lh-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null

try {
    $sumsPath = Join-Path $tempDir "SHA256SUMS.txt"
    $archivePath = Join-Path $tempDir $asset
    $extractDir = Join-Path $tempDir "extract"
    New-Item -ItemType Directory -Force -Path $extractDir | Out-Null

    $sumsUrl = "$ReleaseDownloadUrl/$tag/SHA256SUMS.txt"
    $assetUrl = "$ReleaseDownloadUrl/$tag/$asset"
    Assert-AllowedUrl -Url $sumsUrl
    Assert-AllowedUrl -Url $assetUrl

    $headers = @{ "User-Agent" = "lh-installer" }
    Invoke-WebRequest -UseBasicParsing -Uri $sumsUrl -Headers $headers -OutFile $sumsPath

    $noColor = -not [string]::IsNullOrEmpty($env:NO_COLOR)
    $showProgress = (-not [Console]::IsErrorRedirected) -and (-not $isNonInteractive) -and (-not $noColor)
    Download-ArchiveWithProgress -Url $assetUrl -OutFile $archivePath -Tag $tag -Variant $variant -ShowProgress $showProgress

    Write-StageLine -Step 3 -Total 4 -Label "Verifying SHA-256 checksum..."
    Assert-Checksum -SumsPath $sumsPath -AssetName $asset -ArchivePath $archivePath

    Write-StageLine -Step 4 -Total 4 -Label "Installing binary and official extensions..."
    Expand-Archive -LiteralPath $archivePath -DestinationPath $extractDir -Force

    $extractedExe = Join-Path $extractDir "lh.exe"
    if (-not (Test-Path -LiteralPath $extractedExe -PathType Leaf)) {
        throw "Archive $asset did not contain lh.exe"
    }
    $exeItem = Get-Item -LiteralPath $extractedExe -Force
    if (($exeItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw "Archive $asset contained a symbolic link or reparse point for lh.exe"
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $dest = Join-Path $InstallDir "lh.exe"
    $runId = [System.Guid]::NewGuid().ToString("N")
    $staged = Join-Path $InstallDir ("lh.exe.new." + $runId)
    $backup = Join-Path $InstallDir ("lh.exe.old." + $runId)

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
    $dataDir = if ($env:LH_DATA_DIR) { $env:LH_DATA_DIR } elseif ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA 'lh\data' } else { Join-Path $env:USERPROFILE 'AppData\Local\lh\data' }
    Write-Host "Preserved user state: $dataDir"
    Write-Host "Initializing official extensions..."
    try {
        $global:LASTEXITCODE = 0
        & $dest install official
        if ($LASTEXITCODE -ne 0) {
            Write-Warning "lh install official exited with code $LASTEXITCODE (non-fatal)."
        }
    } catch {
        Write-Warning "lh install official failed (non-fatal): $($_.Exception.Message)"
    }

    if (-not (Test-DirInUserPath -TargetDir $InstallDir)) {
        $shouldModifyPath = $false
        if ($ModifyPath) {
            $shouldModifyPath = $true
        } elseif (-not $NoModifyPath -and -not $isNonInteractive -and -not [Console]::IsInputRedirected) {
            Write-Host -NoNewline "Add $InstallDir to your user PATH? [Y/n] "
            $reply = [Console]::ReadLine()
            if ([string]::IsNullOrWhiteSpace($reply) -or ($reply.Trim() -match '^(y|yes)$')) {
                $shouldModifyPath = $true
            }
        }

        if ($shouldModifyPath) {
            Update-UserPathRegistry -TargetDir $InstallDir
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
