#requires -Version 5.1
<#
.SYNOPSIS
Assemble the lightweight Indica payload, portable ZIP and NSIS Setup.exe.
.DESCRIPTION
Follows VODKA rc.4's lightweight distribution model: ships the launcher,
runtime, approved 211-file shader pack, required support files and licenses,
but not the graphics runtimes that the launcher already downloads and
SHA-256 verifies (D3D12 Agility, DLSS family, FSR, XeSS, Streamline, MFG,
SDL3). Optional -OfflineRuntimeRoot includes those files for an offline
package without changing the default lightweight output.
.EXAMPLE
.\scripts\build-indica-light-package.ps1 -RuntimeExe ..\target\release\vodka.exe `
  -LauncherExe ..\launcher\src-tauri\target\release\larp-launcher.exe `
  -ShaderPack ..\staging\indica-0.1.2-shader-pack -OutDir ..\staging\indica-light `
  -BuildId <commit12>-<timestamp> -XinputProxy ..\staging\xinput1_4.dll `
  -PortableZip ..\staging\Indica-portable.zip -SetupExe ..\staging\Indica-Setup.exe
#>
[CmdletBinding()]
param(
    [string]$Version = '0.2.0-exp.4',
    [Parameter(Mandatory = $true)][string]$RuntimeExe,
    [Parameter(Mandatory = $true)][string]$LauncherExe,
    [Parameter(Mandatory = $true)][string]$ShaderPack,
    [Parameter(Mandatory = $true)][string]$OutDir,
    [Parameter(Mandatory = $true)][string]$BuildId,
    [string]$XinputProxy = '',
    [string]$OfflineRuntimeRoot = '',
    [switch]$IncludeMods,
    [string]$ModsDir = '',
    [string]$PortableZip = '',
    [string]$SetupExe = '',
    [string]$MakeNSIS = 'D:\VodkaMod\tools\nsis\nsis-3.10\makensis.exe',
    [switch]$SkipPortableZip,
    [switch]$SkipSetup
)

$ErrorActionPreference = 'Stop'
$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
function Resolve-File([string]$Path, [string]$Label) {
    if ([string]::IsNullOrWhiteSpace($Path)) { throw "$Label path is required." }
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { throw "$Label not found: $full" }
    return $full
}
function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Assert-BytesContain([byte[]]$Bytes, [string]$Text, [string]$Label) {
    $haystack = [Text.Encoding]::GetEncoding(28591).GetString($Bytes)
    if (-not $haystack.Contains($Text)) { throw "$Label does not contain expected marker '$Text'." }
}

if ($Version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z][0-9A-Za-z.-]*)?$') {
    throw "Invalid version '$Version'."
}
if ($BuildId -cnotmatch '^[0-9a-f]{12}-[0-9]{14}$') {
    throw "BuildId must look like <commit12>-<yyyyMMddHHmmss>: '$BuildId'."
}

$RuntimeExe = Resolve-File $RuntimeExe 'RuntimeExe'
$LauncherExe = Resolve-File $LauncherExe 'LauncherExe'
$ShaderPack = (Resolve-Path -LiteralPath $ShaderPack).Path.TrimEnd('\')
if (-not (Test-Path -LiteralPath $ShaderPack -PathType Container)) { throw "ShaderPack folder not found: $ShaderPack" }
$OutDir = [IO.Path]::GetFullPath($OutDir).TrimEnd('\')
$repoRoot = [IO.Path]::GetFullPath($repo).TrimEnd('\')
if ($OutDir -eq $repoRoot -or $OutDir -eq [IO.Path]::GetPathRoot($OutDir).TrimEnd('\') -or -not $OutDir) {
    throw "Refusing unsafe OutDir '$OutDir'."
}

# Pairing and version metadata: both executables must carry the same shared ID,
# and all displayed version metadata must agree.
$rbytes = [IO.File]::ReadAllBytes($RuntimeExe)
$lbytes = [IO.File]::ReadAllBytes($LauncherExe)
Assert-BytesContain $rbytes "VODKA-BUILD-ID:$BuildId;" $RuntimeExe
Assert-BytesContain $lbytes "VODKA-BUILD-ID:$BuildId;" $LauncherExe
Assert-BytesContain $rbytes $Version $RuntimeExe
Assert-BytesContain $lbytes $Version $LauncherExe

# Approved 211-file shader pack and compiled launcher fingerprint.
$shaderFiles = @(Get-ChildItem -LiteralPath $ShaderPack -Recurse -File -Force)
if ($shaderFiles.Count -ne 211) { throw "ShaderPack must contain exactly 211 files (found $($shaderFiles.Count))." }
$dxil = @($shaderFiles | Where-Object { $_.Extension -ieq '.dxil' })
if ($dxil.Count -ne 103) { throw "ShaderPack must contain 103 DXIL files (found $($dxil.Count))." }
$names = @{}
$hasher = [Security.Cryptography.IncrementalHash]::CreateHash([Security.Cryptography.HashAlgorithmName]::SHA256)
$fileHasher = [Security.Cryptography.SHA256]::Create()
try {
    $sorted = @($shaderFiles | ForEach-Object {
        $rel = $_.FullName.Substring($ShaderPack.Length + 1).Replace('\', '/')
        if ($rel -notmatch '^(nvidia-od/)?[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface|cbvs|srvs|tsrvs|tuavs)$') {
            throw "Unexpected shader-pack file name: $rel"
        }
        $rel
    } | Sort-Object -CaseSensitive)
    foreach ($name in $sorted) {
        if ($names.ContainsKey($name)) { throw "Duplicate shader-pack file: $name" }
        $names[$name] = $true
        $stream = [IO.File]::OpenRead((Join-Path $ShaderPack ($name.Replace('/', '\'))))
        try { $digest = $fileHasher.ComputeHash($stream) } finally { $stream.Dispose() }
        $hasher.AppendData([Text.Encoding]::UTF8.GetBytes($name))
        $hasher.AppendData([byte[]]@(0))
        $hasher.AppendData($digest)
    }
    $packHash = ([BitConverter]::ToString($hasher.GetHashAndReset()) -replace '-', '').ToLowerInvariant()
} finally {
    $hasher.Dispose()
    $fileHasher.Dispose()
}
$pcsetup = Get-Content -Raw -LiteralPath (Join-Path $repo 'launcher\src-tauri\src\pcsetup.rs')
$pinMatch = [regex]::Match($pcsetup, '(?m)^[ \t]*const SHADER_PACK_SHA256:\s*&str\s*=\s*"([0-9a-f]{64})";')
if (-not $pinMatch.Success) { throw 'Missing SHADER_PACK_SHA256 in launcher/src-tauri/src/pcsetup.rs.' }
if ($packHash -cne $pinMatch.Groups[1].Value) {
    throw "ShaderPack fingerprint $packHash disagrees with launcher SHADER_PACK_SHA256 $($pinMatch.Groups[1].Value)."
}

# Build a clean payload directory.
if (Test-Path -LiteralPath $OutDir) { Remove-Item -LiteralPath $OutDir -Recurse -Force }
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

Copy-Item -LiteralPath $LauncherExe -Destination (Join-Path $OutDir 'Indica Launcher.exe') -Force
Copy-Item -LiteralPath $RuntimeExe -Destination (Join-Path $OutDir 'indica.exe') -Force
[IO.File]::WriteAllText((Join-Path $OutDir 'indica-version.txt'), "$Version`n", [Text.Encoding]::ASCII)
[IO.File]::WriteAllBytes((Join-Path $OutDir 'indica-portable.txt'), [byte[]]@())
$iconSource = Join-Path $repo 'launcher\src-tauri\icons\icon.ico'
Copy-Item -LiteralPath $iconSource -Destination (Join-Path $OutDir 'Indica.ico') -Force
Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $OutDir 'LICENSE') -Force
Copy-Item -LiteralPath (Join-Path $repo 'README.md') -Destination (Join-Path $OutDir 'README.md') -Force
$before = [IO.File]::ReadAllText((Join-Path $repo 'docs\README-BEFORE-INSTALL.md'), [Text.Encoding]::UTF8)
$before = $before.Replace('{{VERSION}}', $Version).Replace('{{BUILD_ID}}', $BuildId)
[IO.File]::WriteAllText((Join-Path $OutDir 'README-BEFORE-INSTALL.md'), $before, [Text.UTF8Encoding]::new($false))
New-Item -ItemType Directory -Path (Join-Path $OutDir 'licenses') -Force | Out-Null
Copy-Item -Path (Join-Path $repo 'licenses\*') -Destination (Join-Path $OutDir 'licenses') -Force
New-Item -ItemType Directory -Path (Join-Path $OutDir 'shader-replace') -Force | Out-Null
Copy-Item -Path (Join-Path $ShaderPack '*') -Destination (Join-Path $OutDir 'shader-replace') -Recurse -Force

if ($XinputProxy) {
    $XinputProxy = Resolve-File $XinputProxy 'XinputProxy'
    $xhash = Get-Sha256 $XinputProxy
    if ($xhash -cne 'f561f66920004256fe78048a17dbe2142da5b6f944128725ed6438f80802c873') {
        throw "Unexpected xinput1_4.dll SHA-256: $xhash"
    }
    Copy-Item -LiteralPath $XinputProxy -Destination (Join-Path $OutDir 'xinput1_4.dll') -Force
} else {
    Write-Warning 'No -XinputProxy supplied; the ViceHook XInput loader is omitted.'
}

if ($IncludeMods) {
    if (-not $ModsDir) { throw '-IncludeMods needs -ModsDir.' }
    $ModsDir = (Resolve-Path -LiteralPath $ModsDir).Path.TrimEnd('\')
    Copy-Item -LiteralPath $ModsDir -Destination (Join-Path $OutDir 'mods') -Recurse -Force
}
if ($OfflineRuntimeRoot) {
    $OfflineRuntimeRoot = (Resolve-Path -LiteralPath $OfflineRuntimeRoot).Path.TrimEnd('\')
    foreach ($item in @('D3D12', 'dlss', 'fsr', 'xess', 'streamline', 'SDL3.dll', 'sdl3-license.txt')) {
        $source = Join-Path $OfflineRuntimeRoot $item
        if (-not (Test-Path -LiteralPath $source)) { throw "OfflineRuntimeRoot is missing $item" }
        Copy-Item -LiteralPath $source -Destination (Join-Path $OutDir $item) -Recurse -Force
    }
}

$payloadFiles = @(Get-ChildItem -LiteralPath $OutDir -Recurse -File -Force)
$payloadBytes = ($payloadFiles | Measure-Object Length -Sum).Sum
Write-Host "Lightweight payload: $OutDir"
Write-Host "  files=$($payloadFiles.Count) bytes=$payloadBytes"
foreach ($label in @('Indica Launcher.exe', 'indica.exe', 'indica-version.txt')) {
    $p = Join-Path $OutDir $label
    Write-Host ("  {0}: {1} bytes sha256 {2}" -f $label, (Get-Item -LiteralPath $p).Length, (Get-Sha256 $p))
}

function New-DeterministicZip([string]$Root, [string]$ZipPath) {
    $zipPath = [IO.Path]::GetFullPath($ZipPath)
    $parent = Split-Path -Parent $zipPath
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $files = @(Get-ChildItem -LiteralPath $Root -Recurse -File -Force | Sort-Object { $_.FullName.Substring($Root.Length + 1).Replace('\', '/') })
    $stream = [IO.File]::Open($zipPath, [IO.FileMode]::Create)
    try {
        $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create, $false)
        try {
            foreach ($file in $files) {
                $rel = $file.FullName.Substring($Root.Length + 1).Replace('\', '/')
                $entry = $zip.CreateEntry($rel, [IO.Compression.CompressionLevel]::Optimal)
                $entry.LastWriteTime = [DateTimeOffset]::new(2026, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
                $out = $entry.Open()
                try {
                    $input = [IO.File]::OpenRead($file.FullName)
                    try { $input.CopyTo($out) } finally { $input.Dispose() }
                } finally { $out.Dispose() }
            }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
    Write-Host ("Portable ZIP: {0} ({1} bytes, sha256 {2})" -f $zipPath, (Get-Item -LiteralPath $zipPath).Length, (Get-Sha256 $zipPath))
}

if (-not $SkipPortableZip -and $PortableZip) {
    New-DeterministicZip $OutDir $PortableZip
}
if (-not $SkipSetup -and $SetupExe) {
    $installer = Join-Path $PSScriptRoot 'build-indica-installer.ps1'
    & $installer -Version $Version -Payload $OutDir -Icon $iconSource -OutFile $SetupExe -MakeNSIS $MakeNSIS
}
