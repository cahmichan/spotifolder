param(
    [string]$Artist,
    [string]$Track = '-',
    [ValidateRange(0.0,1.0)][double]$Adventurousness = 0.2,
    [long]$RandomSeed = 42,
    [switch]$CheckLastFm
)
$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path -Parent $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = Join-Path $taskRoot 'spikes\phase0-playback\src-tauri\target'
$manifest = Join-Path $taskRoot 'src-tauri\Cargo.toml'
if ($CheckLastFm) {
    & cargo run --manifest-path $manifest --bin radio_cli -- --check-lastfm
} else {
    if (-not $Artist) { throw 'Supply -Artist and optionally -Track (use - for artist radio).' }
    $slider = $Adventurousness.ToString([System.Globalization.CultureInfo]::InvariantCulture)
    & cargo run --manifest-path $manifest --bin radio_cli -- $Artist $Track $slider $RandomSeed
}
if ($LASTEXITCODE -ne 0) { throw 'Radio command failed; see message above.' }
