# Builds Notch (Rust) and installs it for you alone: no administrator needed. Build files are removed afterwards.
#   .\install.ps1              build and install (your tasks are kept)
#   .\install.ps1 -Uninstall   remove the app (your tasks are kept in %LOCALAPPDATA%\Notch)
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$target = Join-Path $env:LOCALAPPDATA 'Programs\Notch'
$exe = Join-Path $target 'Notch.exe'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Notch.lnk'
$build = Join-Path $env:TEMP 'notch-build'

if (-not $Uninstall) {
    # Build first, so a failed build leaves the working copy alone.
    cargo build --release --offline --quiet --manifest-path (Join-Path $PSScriptRoot 'rust\Cargo.toml') --target-dir $build
    if ($LASTEXITCODE -ne 0) { throw 'The build failed; nothing was changed.' }
}

# Only the installed copy, found by its path. It is asked first, so that it can save and let Claude leave.
Get-Process Notch -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | ForEach-Object {
    taskkill /PID $_.Id | Out-Null
    if (-not $_.WaitForExit(8000)) { $_.Kill(); $_.WaitForExit(5000) | Out-Null }
}

if ($Uninstall) {
    Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Notch -ErrorAction SilentlyContinue
    if (Test-Path $link) { Remove-Item $link }
    if (Test-Path $exe) { Remove-Item $target -Recurse }
    'Notch was removed. Your tasks are still in ' + (Join-Path $env:LOCALAPPDATA 'Notch')
    return
}

New-Item $target -ItemType Directory -Force | Out-Null
Copy-Item (Join-Path $build 'release\Notch.exe') $exe -Force
# What the .NET version needed next to it, and this one does not.
'Notch.dll', 'Notch.pdb', 'Notch.deps.json', 'Notch.runtimeconfig.json', 'Notch.Core.dll', 'Notch.Core.pdb', 'Microsoft.Windows.SDK.NET.dll', 'WinRT.Runtime.dll' |
    ForEach-Object { Join-Path $target $_ } | Where-Object { Test-Path $_ } | Remove-Item
Remove-Item $build -Recurse -Force
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$s.TargetPath = $exe; $s.WorkingDirectory = $target; $s.Description = 'One task at a time, at the top of your screen'
$s.Save()
# Through Explorer, so that it does not depend on the window this was run from.
Start-Process explorer.exe $link
"Notch is installed in $target and running."
