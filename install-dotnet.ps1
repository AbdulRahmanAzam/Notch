# The first version, in .NET. Builds it and installs it for you alone: no administrator needed.
#   .\install-dotnet.ps1              build and install (your tasks are kept)
#   .\install-dotnet.ps1 -Uninstall   remove the app (your tasks are kept in %LOCALAPPDATA%\Notch)
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$target = Join-Path $env:LOCALAPPDATA 'Programs\Notch'
$exe = Join-Path $target 'Notch.exe'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Notch.lnk'

if (-not $Uninstall) {
    # Build first, so a failed build leaves the working copy alone.
    $out = Join-Path $PSScriptRoot 'dist\Notch'
    dotnet publish (Join-Path $PSScriptRoot 'src\Notch') -c Release -r win-x64 --self-contained false -p:PublishReadyToRun=true -o $out -v q --nologo
    if ($LASTEXITCODE -ne 0) { throw 'The build failed; nothing was changed.' }
}

# Only the installed copy, found by its path.
Get-Process Notch -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | ForEach-Object { $_.Kill(); $_.WaitForExit(5000) | Out-Null }

if ($Uninstall) {
    Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Notch -ErrorAction SilentlyContinue
    if (Test-Path $link) { Remove-Item $link }
    if (Test-Path $exe) { Remove-Item $target -Recurse }
    'Notch was removed. Your tasks are still in ' + (Join-Path $env:LOCALAPPDATA 'Notch')
    return
}

New-Item $target -ItemType Directory -Force | Out-Null
Copy-Item (Join-Path $out '*') $target -Recurse -Force
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$s.TargetPath = $exe; $s.WorkingDirectory = $target; $s.Description = 'One task at a time, at the top of your screen'
$s.Save()
Start-Process $exe
"Notch is installed in $target and running."
