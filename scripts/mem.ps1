param([int]$RootProcessId = 0, [int]$Samples = 30, [int]$IntervalSeconds = 1, [string]$OutputPath = '')
$ErrorActionPreference='Stop'
if($Samples -lt 2 -or $Samples -gt 1800 -or $IntervalSeconds -lt 1 -or $IntervalSeconds -gt 60){throw 'Use 2–1800 samples at intervals of 1–60 seconds.'}
$taskRoot=Split-Path -Parent $PSScriptRoot
$expected=@([IO.Path]::GetFullPath((Join-Path $taskRoot 'src-tauri/target/release/spotifolder.exe')),[IO.Path]::GetFullPath((Join-Path $taskRoot 'Spotifolder.exe')))
if(-not $RootProcessId){$taskProcesses=@(Get-Process spotifolder -ErrorAction SilentlyContinue | Where-Object {$_.Path -in $expected});if($taskProcesses.Count -ne 1){throw 'Supply RootProcessId for the intended Spotifolder instance.'};$RootProcessId=$taskProcesses[0].Id}
$rootProcess=Get-Process -Id $RootProcessId
if($rootProcess.Path -notin $expected){throw 'Root process is not a workspace release.'}
$expected=$rootProcess.Path
$seenCpu=@{}; $rows=@(); $started=Get-Date
for($sample=0;$sample -lt $Samples;$sample++){
  $inventory=@(Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId)
  $ids=[Collections.Generic.HashSet[int]]::new();[void]$ids.Add($RootProcessId)
  do{$changed=$false;foreach($process in $inventory){if($ids.Contains([int]$process.ParentProcessId) -and $ids.Add([int]$process.ProcessId)){$changed=$true}}}while($changed)
  $workingSet=0L; $cpuDelta=0.0
  foreach($processId in $ids){$process=Get-Process -Id $processId -ErrorAction SilentlyContinue;if($process){$workingSet+=$process.WorkingSet64;$key="$processId/$($process.StartTime.Ticks)";$cpu=[double]$process.TotalProcessorTime.TotalSeconds;if($seenCpu.ContainsKey($key)){$cpuDelta+=[Math]::Max(0,$cpu-$seenCpu[$key])};$seenCpu[$key]=$cpu}}
  $rows+=[pscustomobject]@{elapsed_seconds=((Get-Date)-$started).TotalSeconds;working_set_mb=$workingSet/1MB;cpu_delta_seconds=$cpuDelta;process_count=$ids.Count}
  if($sample -lt $Samples-1){Start-Sleep -Seconds $IntervalSeconds}
}
$duration=$rows[-1].elapsed_seconds-$rows[0].elapsed_seconds
$report=[ordered]@{root_process_id=$RootProcessId;executable=$expected;scope='Spotifolder and descendant processes, including WebView2; playback/visibility state is not verified';samples=$Samples;duration_seconds=$duration;max_working_set_mb=($rows.working_set_mb | Measure-Object -Maximum).Maximum;average_working_set_mb=($rows.working_set_mb | Measure-Object -Average).Average;cpu_percent_of_one_core=100*($rows.cpu_delta_seconds | Measure-Object -Sum).Sum/$duration;rows=$rows}
$json=$report | ConvertTo-Json -Depth 5
if($OutputPath){$json | Set-Content -LiteralPath $OutputPath -Encoding utf8}
$json
