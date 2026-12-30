# Local single-exe release packaging for the Rust native build.
# Usage (in rust-native):
#   powershell -ExecutionPolicy Bypass -File .\release.ps1 [-Offline] [-SkipClippy]
# Output: dist-rust\MonitorBrightness-rust-<version>-win-x64.zip (root contains only MonitorBrightness.exe)
# Official release uses .github\workflows\release-rust.yml (rust-v* tag -> prerelease).
param(
    [switch]$Offline,
    [switch]$SkipClippy
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

$model = Join-Path $root 'crates\mb-domain\src\model.rs'
$line = Select-String -Path $model -Pattern 'APP_VERSION: &str = "([^"]+)"' | Select-Object -First 1
if (-not $line) { throw 'APP_VERSION not found' }
$version = $line.Matches[0].Groups[1].Value

$cargoArgs = @()
if ($Offline) { $cargoArgs += '--offline' }

& cargo test --workspace --locked @cargoArgs
if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
if (-not $SkipClippy) {
    & cargo clippy --workspace --all-targets --locked @cargoArgs -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'clippy failed' }
}
& cargo build --release -p mb-ui --locked @cargoArgs
if ($LASTEXITCODE -ne 0) { throw 'release build failed' }

$exe = Join-Path $root 'target\release\MonitorBrightness.exe'
$size = (Get-Item $exe).Length
if ($size -gt 3MB) { throw "single exe size $size exceeds 3MB hard limit" }

$dist = Join-Path $root 'dist-rust'
New-Item -ItemType Directory -Path $dist -Force | Out-Null
$zip = Join-Path $dist ("MonitorBrightness-rust-{0}-win-x64.zip" -f $version)
if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path $exe -DestinationPath $zip -CompressionLevel Optimal
$sha = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()

"version=$version"
"exe=$exe size=$size"
"zip=$zip"
"sha256=$sha"
