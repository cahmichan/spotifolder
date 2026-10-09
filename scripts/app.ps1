param([switch]$Dev,[switch]$Build,[switch]$Offline)
$ErrorActionPreference='Stop'
$taskRoot=Split-Path -Parent $PSScriptRoot
$env:PATH="$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location $taskRoot
try {
    if($Dev){ if($Offline){throw 'Use the release launcher for offline mode.'}; & npm.cmd run start; if($LASTEXITCODE -ne 0){throw 'Development session failed'} }
    else {
        $binary=Join-Path $taskRoot 'Spotifolder.exe'
        $taskRelease=Join-Path $taskRoot 'src-tauri\target\release\spotifolder.exe'
        if($Build -or -not(Test-Path -LiteralPath $taskRelease)){ & npm.cmd run release; if($LASTEXITCODE -ne 0){throw 'Release build failed'} }
        & (Join-Path $PSScriptRoot 'package.ps1')
        if($Offline){Start-Process -FilePath $binary -ArgumentList '--offline' -WorkingDirectory $taskRoot -WindowStyle Hidden}
        else{Start-Process -FilePath $binary -WorkingDirectory $taskRoot -WindowStyle Hidden}
    }
}finally{Pop-Location}
