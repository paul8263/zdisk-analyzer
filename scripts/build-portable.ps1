# Build a self-contained portable Windows package under dist/.
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$versionLine = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
$version = $versionLine.Matches[0].Groups[1].Value

$name = "zdisk-analyzer-$version-windows-x64-portable"
$dist = Join-Path $root "dist"
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null

Copy-Item (Join-Path $root "target\release\zdisk-analyzer.exe") (Join-Path $stage "zdisk-analyzer.exe")
Copy-Item (Join-Path $root "README.md") (Join-Path $stage "README.md")
Copy-Item (Join-Path $root "README_CN.md") (Join-Path $stage "README_CN.md")

$zip = Join-Path $dist "$name.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
$zipped = $false
for ($attempt = 1; $attempt -le 5; $attempt++) {
    try {
        Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip -ErrorAction Stop
        $zipped = $true
        break
    } catch {
        # Antivirus scanners can briefly lock a freshly built exe; retry shortly.
        Start-Sleep -Seconds 2
    }
}
if (-not $zipped) { throw "Failed to create $zip" }

Write-Output "Portable package: $zip"
