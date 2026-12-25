# Builds Vriksh and puts it beside the app, in the folder update. Vriksh takes it at its next start: it checks the file,
# copies the chats, and goes back to the version before if the new one does not start.
#
#   pwsh scripts/build.ps1            build, then make it ready
#   pwsh scripts/build.ps1 -NoBuild   make ready what target\release has
#   pwsh scripts/build.ps1 -Now       replace Vriksh.exe itself, while Vriksh is closed. The version before goes to update\previous.exe
param([switch]$NoBuild, [switch]$Now)
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$app = Join-Path $root 'Vriksh.exe'
$built = Join-Path $root 'target\release\Vriksh.exe'
$update = Join-Path $root 'update'

if (-not $NoBuild) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Rust is missing. Get it from https://rustup.rs, with the C++ build tools of Visual Studio.' }
    # Who has the logos of the agents in this folder gets them. All others get letters.
    $logos = if (Test-Path (Join-Path $root 'crates\vriksh-app\icons\private\claude-color.png')) { '--features', 'own-logos' } else { @() }
    cargo build --release --locked --manifest-path (Join-Path $root 'Cargo.toml') --target-dir (Join-Path $root 'target') -p vriksh-app @logos
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
New-Item -ItemType Directory -Force $update | Out-Null
$next = Join-Path $update 'Vriksh.exe'
$sum = Join-Path $update 'Vriksh.sha256'
$hash = (Get-FileHash $built).Hash
# Without the sum nothing is taken, so a half copied file never is.
if (Test-Path $sum) { Remove-Item $sum }

if ($Now -or -not (Test-Path $app)) {
    # A program that runs cannot be written over, and it may have an agent at work.
    if (Get-Process Vriksh -ErrorAction SilentlyContinue) {
        Write-Host 'Vriksh is open. Close it, or run this without -Now: then it takes the new version at its next start.'
        exit 1
    }
    if (Test-Path $app) { Copy-Item $app (Join-Path $update 'previous.exe') -Force }
    Copy-Item $built "$app.new" -Force
    Move-Item "$app.new" $app -Force
    if ((Get-FileHash $app).Hash -ne $hash) { throw 'The copy is not the same as what was built.' }
    Write-Host "Ready: $app"
    exit 0
}
Copy-Item $built $next -Force
if ((Get-FileHash $next).Hash -ne $hash) { throw 'The copy is not the same as what was built.' }
Set-Content $sum $hash
Write-Host 'Ready. Vriksh takes it the next time it starts.'
