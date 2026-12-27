# Builds the pip package into pip\dist. Everything else that the build makes is removed again.
$ErrorActionPreference = 'Stop'
$build = Join-Path $env:TEMP 'notch-pip-build'
$exe = Join-Path $PSScriptRoot 'winnotch\Notch.exe'
cargo build --release --offline --quiet --manifest-path (Join-Path $PSScriptRoot '..\rust\Cargo.toml') --target-dir $build
if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
Copy-Item (Join-Path $build 'release\Notch.exe') $exe -Force
python -m pip wheel --quiet --no-deps --wheel-dir (Join-Path $PSScriptRoot 'dist') $PSScriptRoot
$ok = $LASTEXITCODE -eq 0
Remove-Item $build -Recurse -Force
Remove-Item $exe
'build', 'winnotch.egg-info' | ForEach-Object { Join-Path $PSScriptRoot $_ } | Where-Object { Test-Path $_ } | Remove-Item -Recurse -Force
if (-not $ok) { throw 'The package could not be made.' }
Get-ChildItem (Join-Path $PSScriptRoot 'dist')
