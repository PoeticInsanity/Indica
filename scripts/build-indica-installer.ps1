param(
    [string]$Version = '0.2.0-exp.4',
    [Parameter(Mandatory = $true)][string]$Payload,
    [Parameter(Mandatory = $true)][string]$Icon,
    [Parameter(Mandatory = $true)][string]$OutFile,
    [string]$MakeNSIS = 'D:\VodkaMod\tools\nsis\nsis-3.10\makensis.exe'
)

$ErrorActionPreference = 'Stop'
$Payload = (Resolve-Path -LiteralPath $Payload).Path.TrimEnd('\')
$Icon = (Resolve-Path -LiteralPath $Icon).Path
$OutFile = [IO.Path]::GetFullPath($OutFile)
$nsi = Join-Path $PSScriptRoot 'indica-setup.nsi'
if (-not (Test-Path -LiteralPath $MakeNSIS -PathType Leaf)) {
    throw "makensis.exe not found at '$MakeNSIS'. Pass -MakeNSIS or install NSIS 3.x."
}

# Derive the uninstall allowlist from the staged payload: shipped files are deleted,
# and directories are removed only when empty so user saves/settings/mods survive.
$temp = Join-Path ([IO.Path]::GetTempPath()) ('indica-installer-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    $list = Join-Path $temp 'uninstall-files.nsh'
    $lines = [System.Collections.Generic.List[string]]::new()
    $files = Get-ChildItem -LiteralPath $Payload -Recurse -File -Force | Sort-Object FullName
    foreach ($file in $files) {
        $rel = $file.FullName.Substring($Payload.Length).TrimStart('\')
        if ($rel -match '"|\$') { throw "Unsupported character in payload path: $rel" }
        $lines.Add("  Delete `"`$INSTDIR\$rel`"")
    }
    $dirs = Get-ChildItem -LiteralPath $Payload -Recurse -Directory -Force | Sort-Object { $_.FullName.Length } -Descending
    foreach ($dir in $dirs) {
        $rel = $dir.FullName.Substring($Payload.Length).TrimStart('\')
        if ($rel -match '"|\$') { throw "Unsupported character in payload path: $rel" }
        $lines.Add("  RMDir `"`$INSTDIR\$rel`"")
    }
    $lines | Set-Content -LiteralPath $list -Encoding ASCII
    Write-Host "Payload: $($files.Count) files, $($dirs.Count) folders"

    $outDir = Split-Path -Parent $OutFile
    if (-not (Test-Path -LiteralPath $outDir)) { New-Item -ItemType Directory -Path $outDir | Out-Null }
    if (Test-Path -LiteralPath $OutFile) { Remove-Item -LiteralPath $OutFile -Force }
    & $MakeNSIS /V2 "/DVERSION=$Version" "/DPAYLOAD=$Payload" "/DICON=$Icon" "/DOUTFILE=$OutFile" "/DUNINSTALL_FILES=$list" $nsi
    if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }
    if (-not (Test-Path -LiteralPath $OutFile -PathType Leaf) -or (Get-Item -LiteralPath $OutFile).Length -lt 1MB) {
        throw "Installer '$OutFile' is missing or unexpectedly small"
    }
    $hash = (Get-FileHash -LiteralPath $OutFile -Algorithm SHA256).Hash.ToLowerInvariant()
    $length = (Get-Item -LiteralPath $OutFile).Length
    Write-Host "Built $OutFile ($length bytes, sha256 $hash)"
}
finally {
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}
