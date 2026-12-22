param(
    [Parameter(Mandatory = $true)][string]$StageDir,
    [Parameter(Mandatory = $true)][string]$InstallDir,
    [int]$ParentPid = 0,
    [string]$Relaunch = ''
)
# Indica private update helper. Runs after the launcher exits, backs up every
# replaced file, applies only managed payload files (never user data/config),
# retires previously managed files omitted by the selected target payload,
# rolls back on failure and optionally relaunches the launcher.
$ErrorActionPreference = 'Stop'
$StageDir = [IO.Path]::GetFullPath($StageDir)
$InstallDir = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
$log = Join-Path $StageDir 'apply-log.txt'
function Log([string]$m) {
    try { Add-Content -LiteralPath $log -Value ("[{0}] {1}" -f (Get-Date).ToString('yyyy-MM-dd HH:mm:ss'), $m) } catch {}
}
function Start-Relaunch {
    if ($Relaunch -and (Test-Path -LiteralPath $Relaunch -PathType Leaf)) {
        try { Start-Process -FilePath $Relaunch -WorkingDirectory $InstallDir | Out-Null } catch { Log "relaunch failed: $($_.Exception.Message)" }
    }
}
function Is-ManagedPath([string]$rel) {
    $lower = $rel.ToLowerInvariant()
    if ($lower -in @('indica.exe', 'indica launcher.exe', 'indica-version.txt')) { return $true }
    if ($lower.StartsWith('shader-replace/')) {
        $leaf = $lower.Substring('shader-replace/'.Length)
        return [bool]($leaf -match '^(nvidia-od/)?[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface|cbvs|srvs|tsrvs|tuavs)$')
    }
    return $false
}
function Backup-File([string]$source, [string]$backupRoot, [string]$rel) {
    $bak = Join-Path $backupRoot ($rel.Replace('/', '\'))
    $bakParent = Split-Path -Parent $bak
    if (-not (Test-Path -LiteralPath $bakParent)) { New-Item -ItemType Directory -Path $bakParent -Force | Out-Null }
    Copy-Item -LiteralPath $source -Destination $bak -Force
    return $bak
}
try {
    Log "helper start stage=$StageDir install=$InstallDir parent=$ParentPid"
    if ($ParentPid -gt 0) {
        $deadline = (Get-Date).AddSeconds(60)
        while (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue) {
            if ((Get-Date) -gt $deadline) { break }
            Start-Sleep -Milliseconds 200
        }
    }
    Start-Sleep -Milliseconds 400
    if (-not (Test-Path -LiteralPath (Join-Path $InstallDir 'indica.exe')) -and -not (Test-Path -LiteralPath (Join-Path $InstallDir 'Indica Launcher.exe'))) {
        throw "install folder does not look like Indica: $InstallDir"
    }
    $feedPath = Join-Path $StageDir 'feed.json'
    $zipPath = Join-Path $StageDir 'payload.zip'
    if (-not (Test-Path -LiteralPath $feedPath -PathType Leaf)) { throw 'missing staged feed.json' }
    if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf)) { throw 'missing staged payload.zip' }
    $feed = Get-Content -LiteralPath $feedPath -Raw | ConvertFrom-Json
    $version = [string]$feed.version
    $actualHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne ([string]$feed.payload_sha256).ToLowerInvariant()) { throw 'staged payload SHA-256 mismatch' }
    if ((Get-Item -LiteralPath $zipPath).Length -ne [int64]$feed.payload_size) { throw 'staged payload size mismatch' }
    $extract = Join-Path $StageDir 'extracted'
    if (Test-Path -LiteralPath $extract) { Remove-Item -LiteralPath $extract -Recurse -Force }
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extract -Force
    $deny = @(
        'data/', 'cache/', 'logs/', 'backups/', '.indica-updates/',
        'launcher-config.json', 'indica-portable.txt', '.indica-install.lock',
        '.indica-managed-files.json',
        'mods/vicehook.ini', 'mods/kerosene/settings.ini', 'mods/kerosene/state.ini',
        'mods/kerosene/restore_point.ini', 'mods/kerosene/themes/indica.ini',
        'mods/kerosene/themes/indica-logo.png', 'mods/vi_radio.toml', 'vi_radio.toml'
    )
    $entries = @()
    $extractRoot = [IO.Path]::GetFullPath($extract).TrimEnd('\') + '\'
    foreach ($file in Get-ChildItem -LiteralPath $extract -Recurse -File -Force) {
        $rel = $file.FullName.Substring($extractRoot.Length).Replace('\', '/')
        $lower = $rel.ToLowerInvariant()
        if ($rel.StartsWith('/') -or $rel.Contains(':') -or $rel.Split('/') -contains '..' -or $rel.Split('/') -contains '') {
            throw "unsafe payload path: $rel"
        }
        foreach ($d in $deny) {
            if ($d.EndsWith('/')) { if ($lower.StartsWith($d)) { throw "payload tries to replace protected folder: $rel" } }
            elseif ($lower -eq $d) { throw "payload tries to replace protected file: $rel" }
        }
        if (-not (Is-ManagedPath $rel)) { throw "payload contains non-managed file: $rel" }
        $entries += [pscustomobject]@{ Rel = $rel; Source = $file.FullName; Dest = (Join-Path $InstallDir ($rel.Replace('/', '\'))) }
    }
    if ($entries.Count -eq 0) { throw 'payload contains no files' }
    foreach ($required in @('indica.exe', 'Indica Launcher.exe', 'indica-version.txt')) {
        if (-not (Test-Path -LiteralPath (Join-Path $extract $required) -PathType Leaf)) { throw "payload is missing $required" }
    }
    $payloadVersion = (Get-Content -LiteralPath (Join-Path $extract 'indica-version.txt') -Raw).Trim()
    if ($payloadVersion -cne $version) { throw "payload version '$payloadVersion' does not match feed version '$version'" }
    $inventoryPath = Join-Path $InstallDir '.indica-managed-files.json'
    $newManaged = @($entries | ForEach-Object { $_.Rel } | Sort-Object { $_.ToLowerInvariant() })
    $newLower = @{}
    foreach ($r in $newManaged) { $newLower[$r.ToLowerInvariant()] = $true }
    $oldManaged = @()
    if (Test-Path -LiteralPath $inventoryPath -PathType Leaf) {
        try {
            $parsed = Get-Content -LiteralPath $inventoryPath -Raw | ConvertFrom-Json
            if ($null -ne $parsed) { $oldManaged = @($parsed | ForEach-Object { [string]$_ }) }
        } catch { Log "old managed inventory unreadable: $($_.Exception.Message)" }
    } else {
        # Older releases did not write the inventory. Only the three fixed
        # root files are retired from that era; shader-replace files are never
        # guessed from a folder scan (a custom replacement could share the
        # pattern). v0.1.2 and exp.4 ship the same 211-file shader set, and
        # every release written by this helper records its inventory.
        $legacy = @()
        foreach ($rootFile in @('indica.exe', 'Indica Launcher.exe', 'indica-version.txt')) {
            if (Test-Path -LiteralPath (Join-Path $InstallDir $rootFile) -PathType Leaf) { $legacy += $rootFile }
        }
        $oldManaged = $legacy
    }
    $stale = @()
    foreach ($old in $oldManaged) {
        if (-not $old) { continue }
        if ($newLower.ContainsKey($old.ToLowerInvariant())) { continue }
        if (-not (Is-ManagedPath $old)) { Log "ignoring non-managed stale inventory entry: $old"; continue }
        $stale += $old
    }
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $backupRoot = Join-Path $InstallDir ("backups\updates\$stamp-$version")
    $backupFiles = Join-Path $backupRoot 'files'
    New-Item -ItemType Directory -Path $backupFiles -Force | Out-Null
    $replaced = @()
    $added = @()
    $removed = @()
    try {
        foreach ($rel in $stale) {
            $dest = Join-Path $InstallDir ($rel.Replace('/', '\'))
            if (Test-Path -LiteralPath $dest -PathType Leaf) {
                $bak = Backup-File $dest $backupFiles $rel
                $removed += [pscustomobject]@{ Dest = $dest; Backup = $bak }
                Remove-Item -LiteralPath $dest -Force
            }
        }
        foreach ($e in $entries) {
            $parent = Split-Path -Parent $e.Dest
            if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
            if (Test-Path -LiteralPath $e.Dest -PathType Leaf) {
                $bak = Backup-File $e.Dest $backupFiles $e.Rel
                $replaced += [pscustomobject]@{ Dest = $e.Dest; Backup = $bak }
            } else {
                $added += $e.Dest
            }
            $ok = $false
            for ($try = 0; $try -lt 6 -and -not $ok; $try++) {
                try { Copy-Item -LiteralPath $e.Source -Destination $e.Dest -Force; $ok = $true }
                catch { if ($try -eq 5) { throw }; Start-Sleep -Milliseconds 350 }
            }
        }
        $inventoryTmp = Join-Path $StageDir 'managed-files.tmp'
        $inventoryJson = ConvertTo-Json -InputObject @($newManaged) -Depth 3
        Set-Content -LiteralPath $inventoryTmp -Value $inventoryJson -Encoding ascii
        Move-Item -LiteralPath $inventoryTmp -Destination $inventoryPath -Force
        Log "applied $($entries.Count) files; replaced=$($replaced.Count) added=$($added.Count) retired=$($removed.Count); backup=$backupRoot"
        Set-Content -LiteralPath (Join-Path $StageDir 'update-result.txt') -Value "ok version=$version" -Encoding ascii
        Start-Relaunch
        exit 0
    } catch {
        $why = $_.Exception.Message
        Log "apply failed: $why; rolling back"
        foreach ($r in $replaced) {
            try { Copy-Item -LiteralPath $r.Backup -Destination $r.Dest -Force } catch { Log "restore failed: $($r.Dest): $($_.Exception.Message)" }
        }
        foreach ($r in $removed) {
            try { Copy-Item -LiteralPath $r.Backup -Destination $r.Dest -Force } catch { Log "retired-file restore failed: $($r.Dest): $($_.Exception.Message)" }
        }
        foreach ($a in $added) { try { if (Test-Path -LiteralPath $a) { Remove-Item -LiteralPath $a -Force } } catch {} }
        Set-Content -LiteralPath (Join-Path $StageDir 'update-error.txt') -Value $why -Encoding utf8
        Start-Relaunch
        exit 1
    }
} catch {
    Log "helper failed: $($_.Exception.Message)"
    try { Set-Content -LiteralPath (Join-Path $StageDir 'update-error.txt') -Value $_.Exception.Message -Encoding utf8 } catch {}
    Start-Relaunch
    exit 1
}
