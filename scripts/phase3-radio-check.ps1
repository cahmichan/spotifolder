param([int]$MaxSpotifyCalls = 200, [int]$StartIndex = 0)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$run = Join-Path $root ('evidence/phase3-radio-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Path $run | Out-Null
$seeds = Get-Content (Join-Path $root 'spikes/phase0-radio/seeds.json') -Raw -Encoding utf8 | ConvertFrom-Json
$results = @()
$totalCalls = 0
for ($i = $StartIndex; $i -lt $seeds.Count; $i++) {
  foreach ($a in @(0.2, 0.8)) {
    $cache = Join-Path $run ("cache-$i-$a.sqlite")
    foreach ($temperature in @('cold', 'warm')) {
      if ($temperature -eq 'cold' -and ($totalCalls + 60) -gt $MaxSpotifyCalls) { Write-Output "Stopping before the cumulative Spotify call cap ($MaxSpotifyCalls). Evidence: $run"; exit 0 }
      $ErrorActionPreference = 'Continue' 
      $output = & (Join-Path $root 'src-tauri/target/release/radio_cli.exe') --cache $cache $seeds[$i].artist $seeds[$i].track $a 42 2>&1
      $code = $LASTEXITCODE
      $ErrorActionPreference = 'Stop'
      $output | Set-Content (Join-Path $run ("$i-$a-$temperature.log")) -Encoding utf8
      $row = [ordered]@{ artist=$seeds[$i].artist; track=$seeds[$i].track; adventurousness=$a; temperature=$temperature; cache=$cache; exit_code=$code }
      $report = ($output | Select-String '^Report: (.+)$' | Select-Object -Last 1)
      if ($report) {
        $path = $report.Matches[0].Groups[1].Value
        $data = Get-Content -LiteralPath $path -Raw -Encoding utf8 | ConvertFrom-Json
        Copy-Item -LiteralPath $path -Destination (Join-Path $run ("$i-$a-$temperature.json"))
        $totalCalls += $data.spotify_calls
        $row.report=$path
        foreach ($key in @('attempted','exact_resolved','exact_ratio','station_size','spotify_calls','lastfm_calls','lastfm_cache_hits','resolution_cache_hits','resolution_cache_reads','elapsed_ms')) { $row[$key]=$data.$key }
        $row.duplicate_ids=@($data.tracks | Group-Object id | Where-Object Count -gt 1).Count
        $row.duplicate_isrc=@($data.tracks | Where-Object isrc | Group-Object isrc | Where-Object Count -gt 1).Count
      }
      $results += [pscustomobject]$row
      $results | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $run 'summary.json') -Encoding utf8
      Write-Output "$i $a $temperature exit=$code exact=$($row.exact_resolved)/$($row.attempted) size=$($row.station_size) calls=$($row.spotify_calls) ms=$($row.elapsed_ms)"
      if ($code -ne 0) { Write-Output 'Stopping bounded evaluation after a failure. Logs preserved.'; exit $code }
    }
  }
}
Write-Output "Evidence: $run"
