param([switch]$Release)
$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path -Parent $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location (Join-Path $taskRoot 'spikes\phase0-playback')
try {
    if ($Release) {
        $binary = Join-Path (Get-Location) 'src-tauri\target\release\spotifolder-playback-spike.exe'
        if (-not (Test-Path -LiteralPath $binary)) {
            & npm.cmd run release
            if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
        }
        & $binary
    } else {
        & npm.cmd run start
        if ($LASTEXITCODE -ne 0) { throw 'Playback development session failed' }
    }
} finally { Pop-Location }
