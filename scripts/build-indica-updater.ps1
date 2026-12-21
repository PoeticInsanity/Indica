param(
    [Parameter(Mandatory = $true)][string]$StageDir,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$OutFile,
    [string]$BuildId = '000000000000-20261219214713',
    [string[]]$Files = @('indica.exe', 'Indica Launcher.exe', 'README-BEFORE-INSTALL.md'),
    [string]$PayloadOut = '',
    [string]$TargetDir = 'D:\VodkaMod\target\updater',
    [string]$Cargo = 'cargo'
)

$ErrorActionPreference = 'Stop'
$stage = (Resolve-Path -LiteralPath $StageDir).Path.TrimEnd('\')
$outFile = [IO.Path]::GetFullPath($OutFile)
$crate = Join-Path (Split-Path -Parent $PSScriptRoot) 'tools\indica-updater'

if ([string]::IsNullOrWhiteSpace($PayloadOut)) {
    $PayloadOut = Join-Path ([IO.Path]::GetTempPath()) "indica-update-$Version-payload.zip"
}
$payloadOut = [IO.Path]::GetFullPath($PayloadOut)

$versionFile = Join-Path $stage 'indica-version.txt'
if (-not (Test-Path -LiteralPath $versionFile -PathType Leaf)) {
    throw "Missing $versionFile (create it with '$Version' first)."
}
$stagedVersion = (Get-Content -LiteralPath $versionFile -Raw).Trim().TrimStart('v')
if ($stagedVersion -cne $Version) {
    throw "indica-version.txt says '$stagedVersion' but -Version is '$Version'."
}

$wanted = [System.Collections.Generic.List[string]]::new()
foreach ($name in @($Files) + @('indica-version.txt')) {
    if (-not [string]::IsNullOrWhiteSpace($name) -and -not ($wanted -contains $name)) {
        $wanted.Add($name)
    }
}

$entries = [System.Collections.Generic.List[object]]::new()
foreach ($rel in $wanted) {
    if ($rel -match '(^[\\/]|[\\/]$|\.\.|:)') { throw "Unsafe payload path: $rel" }
    $full = Join-Path $stage $rel
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { throw "Missing payload file: $full" }
    $item = Get-Item -LiteralPath $full
    $entry = [ordered]@{
        path = $rel.Replace('\', '/')
        size = $item.Length
        sha256 = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    $entries.Add([pscustomobject]$entry)
}

$manifest = [ordered]@{
    format = 1
    version = $Version
    build_id = $BuildId
    created = [DateTime]::UtcNow.ToString('yyyy-MM-dd')
    files = @($entries.ToArray())
}
$manifestJson = ($manifest | ConvertTo-Json -Depth 6) + "`n"
$manifestBytes = [Text.Encoding]::UTF8.GetBytes($manifestJson)

$outDir = Split-Path -Parent $payloadOut
if (-not (Test-Path -LiteralPath $outDir)) { New-Item -ItemType Directory -Path $outDir -Force | Out-Null }
if (Test-Path -LiteralPath $payloadOut) { Remove-Item -LiteralPath $payloadOut -Force }

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$stream = [IO.File]::Open($payloadOut, [IO.FileMode]::Create)
try {
    $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create, $false)
    try {
        $jsonEntry = $zip.CreateEntry('update.json', [IO.Compression.CompressionLevel]::Optimal)
        $jsonStream = $jsonEntry.Open()
        try { $jsonStream.Write($manifestBytes, 0, $manifestBytes.Length) } finally { $jsonStream.Dispose() }
        foreach ($item in $entries) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $zip,
                (Join-Path $stage $item.path),
                $item.path,
                [IO.Compression.CompressionLevel]::Optimal)
        }
    } finally {
        $zip.Dispose()
    }
} finally {
    $stream.Dispose()
}
Write-Host "Payload: $payloadOut ($((Get-Item -LiteralPath $payloadOut).Length) bytes, $($entries.Count) files)"

$env:INDICA_UPDATE_PAYLOAD = $payloadOut
$env:CARGO_TARGET_DIR = $TargetDir
Push-Location -LiteralPath $crate
try {
    # Cargo writes progress to stderr; keep Windows PowerShell from treating that as an error.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $Cargo build --release --locked
        $cargoExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }
    if ($cargoExit -ne 0) { throw "cargo build failed with exit code $cargoExit" }
} finally {
    Pop-Location
}

$built = Join-Path $TargetDir 'release\indica-updater.exe'
if (-not (Test-Path -LiteralPath $built -PathType Leaf)) { throw "Missing built updater: $built" }
$exeOutDir = Split-Path -Parent $outFile
if (-not (Test-Path -LiteralPath $exeOutDir)) { New-Item -ItemType Directory -Path $exeOutDir -Force | Out-Null }
Copy-Item -LiteralPath $built -Destination $outFile -Force
$out = Get-Item -LiteralPath $outFile
$hash = (Get-FileHash -LiteralPath $outFile -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host "Built $outFile ($($out.Length) bytes, sha256 $hash)"
