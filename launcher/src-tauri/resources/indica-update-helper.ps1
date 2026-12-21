param(
    [Parameter(Mandatory = $true)][string]$StageDir,
    [Parameter(Mandatory = $true)][string]$InstallDir,
    [int]$ParentPid = 0,
    [string]$Relaunch = ''
)
# Indica private update helper. Runs after the launcher exits, backs up every
# replaced file, applies only managed payload files (never user data/config),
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
        $entries += [pscustomobject]@{ Rel = $rel; Source = $file.FullName; Dest = (Join-Path $InstallDir ($rel.Replace('/', '\'))) }
    }
    if ($entries.Count -eq 0) { throw 'payload contains no files' }
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $backupRoot = Join-Path $InstallDir ("backups\updates\$stamp-$version")
    $backupFiles = Join-Path $backupRoot 'files'
    New-Item -ItemType Directory -Path $backupFiles -Force | Out-Null
    $replaced = @()
    $added = @()
    try {
        foreach ($e in $entries) {
            $parent = Split-Path -Parent $e.Dest
            if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
            if (Test-Path -LiteralPath $e.Dest -PathType Leaf) {
                $bak = Join-Path $backupFiles ($e.Rel.Replace('/', '\'))
                $bakParent = Split-Path -Parent $bak
                if (-not (Test-Path -LiteralPath $bakParent)) { New-Item -ItemType Directory -Path $bakParent -Force | Out-Null }
                Copy-Item -LiteralPath $e.Dest -Destination $bak -Force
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
        Log "applied $($entries.Count) files; replaced=$($replaced.Count) added=$($added.Count); backup=$backupRoot"
        Set-Content -LiteralPath (Join-Path $StageDir 'update-result.txt') -Value "ok version=$version" -Encoding ascii
        Start-Relaunch
        exit 0
    } catch {
        $why = $_.Exception.Message
        Log "apply failed: $why; rolling back"
        foreach ($r in $replaced) {
            try { Copy-Item -LiteralPath $r.Backup -Destination $r.Dest -Force } catch { Log "restore failed: $($r.Dest): $($_.Exception.Message)" }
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
