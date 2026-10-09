param()
$ErrorActionPreference='Stop'
$taskRoot=Split-Path -Parent $PSScriptRoot
$taskSource=Join-Path $taskRoot 'src-tauri/target/release/spotifolder.exe'
$taskDestination=Join-Path $taskRoot 'Spotifolder.exe'
if(-not(Test-Path -LiteralPath $taskSource -PathType Leaf)){throw 'Build the release first with npm run release.'}
$taskSourceHash=(Get-FileHash -LiteralPath $taskSource -Algorithm SHA256).Hash
if(Test-Path -LiteralPath $taskDestination){
    if((Get-FileHash -LiteralPath $taskDestination -Algorithm SHA256).Hash -ne $taskSourceHash){
        $taskPrevious=Join-Path $taskRoot ('Spotifolder.previous-'+(Get-Date -Format 'yyyyMMdd-HHmmssfff')+'.exe')
        Move-Item -LiteralPath $taskDestination -Destination $taskPrevious
        Copy-Item -LiteralPath $taskSource -Destination $taskDestination
    }
}else{Copy-Item -LiteralPath $taskSource -Destination $taskDestination}
if((Get-FileHash -LiteralPath $taskDestination -Algorithm SHA256).Hash -ne $taskSourceHash){throw 'Portable executable verification failed.'}
$taskShell=New-Object -ComObject WScript.Shell
$taskShortcut=$taskShell.CreateShortcut((Join-Path $taskRoot 'Spotifolder Offline.lnk'))
$taskShortcut.TargetPath=$taskDestination
$taskShortcut.Arguments='--offline'
$taskShortcut.WorkingDirectory=$taskRoot
$taskShortcut.IconLocation="$taskDestination,0"
$taskShortcut.Description='Browse saved music without connecting to Spotify'
$taskShortcut.Save()
Write-Output "Ready: $taskDestination"
