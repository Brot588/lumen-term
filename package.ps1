param(
    [string]$Version = "1.0.23"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $dist = Join-Path $root "dist"
    Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Path $dist | Out-Null

    $name = "lumen-$Version-windows-x64"
    $stage = Join-Path $dist $name
    New-Item -ItemType Directory -Path $stage | Out-Null

    Copy-Item "target\release\lumen.exe" $stage
    Copy-Item "lumen.toml", "lumen.example.toml", "README.md", "LICENSE", "CHANGELOG.md", "ROADMAP.md" $stage
    Copy-Item "themes" $stage -Recurse
    Copy-Item "assets" $stage -Recurse

    $zip = Join-Path $dist "$name.zip"
    Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash
    Set-Content -Path (Join-Path $dist "SHA256SUMS.txt") -Value "$hash  $name.zip"
    Remove-Item $stage -Recurse -Force

    Write-Host "built $zip"
    Write-Host "sha256 $hash"
} finally {
    Pop-Location
}

























