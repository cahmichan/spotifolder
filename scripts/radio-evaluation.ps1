param([int]$SeedIndex = -1, [ValidateRange(0,9)][int]$StartIndex = 0)
$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path -Parent $PSScriptRoot
$seeds = Get-Content -LiteralPath (Join-Path $taskRoot 'spikes\phase0-radio\seeds.json') -Raw | ConvertFrom-Json
if ($SeedIndex -lt -1 -or $SeedIndex -ge $seeds.Count) { throw 'SeedIndex must be -1 (all seeds) or a zero-based seed index.' }
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = Join-Path $taskRoot 'spikes\phase0-playback\src-tauri\target'
$manifest = Join-Path $taskRoot 'src-tauri\Cargo.toml'
& cargo build --manifest-path $manifest --bin radio_cli
if ($LASTEXITCODE -ne 0) { throw 'Radio build failed' }
$cli = Join-Path $env:CARGO_TARGET_DIR 'debug\radio_cli.exe'
foreach ($i in 0..($seeds.Count-1)) {
    if ($i -lt $StartIndex) { continue }
    if ($SeedIndex -ge 0 -and $i -ne $SeedIndex) { continue }
    foreach ($slider in @('0.2','0.8')) {
        Write-Host "Evaluating seed $($i+1): $($seeds[$i].artist) / $($seeds[$i].track), adventurousness $slider"
        & $cli $seeds[$i].artist $seeds[$i].track $slider '42'
        if ($LASTEXITCODE -ne 0) { throw 'Evaluation stopped on an error; fix login/rate limits before continuing.' }
        Start-Sleep -Seconds 2
    }
}
Write-Host 'Reports saved in %APPDATA%\spotifolder\radio-results. Listening ratings are still required.'
