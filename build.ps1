# Builds the Helm apps. Rust here uses the GNU toolchain, so MinGW (WinLibs) must be on PATH.
#   .\build.ps1                  release builds of both -> target\release\helm.exe, helm-monitor.exe
#   .\build.ps1 files            just the file manager
#   .\build.ps1 monitor          just the task manager
#   .\build.ps1 files -Dev       run one app with hot reload
param(
  [ValidateSet('all', 'files', 'monitor')][string]$App = 'all',
  [switch]$Dev
)

$mingw = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Filter 'BrechtSanders.WinLibs*' -ErrorAction SilentlyContinue |
  Select-Object -First 1
if ($mingw) { $env:PATH = "$($mingw.FullName)\mingw64\bin;$env:PATH" }
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
# One rustc per thread (32 here) ran the PC out of memory with a game open.
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '8' }

$apps = if ($App -eq 'all') { 'files', 'monitor' } else { , $App }
foreach ($name in $apps) {
  Set-Location "$PSScriptRoot\apps\$name"
  if ($Dev) { pnpm tauri dev } else { pnpm tauri build --no-bundle }
  if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
Set-Location $PSScriptRoot
