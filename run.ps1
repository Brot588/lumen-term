param(
    [string]$Bg = "$env:USERPROFILE\Pictures\lumen-bg.jpg",
    [int]$FontSize = 15
)

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$exe = Join-Path $root "target\release\lumen.exe"

if (-not (Test-Path $exe)) {
    Push-Location $root
    cargo build --release
    Pop-Location
}

if ($Bg -and (Test-Path $Bg)) {
    & $exe --bg $Bg --font-size $FontSize
} else {
    & $exe --font-size $FontSize
}
