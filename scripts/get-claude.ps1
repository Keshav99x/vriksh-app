# Gets Claude Code 2.1.358 from Anthropic's official npm package, for Vriksh only (330 MB).
# The file is checked before it is used. The Claude Code of your PC is not touched. Delete tools\claude to undo.
$ErrorActionPreference = 'Stop'
$version = '2.1.358'
$sha512 = 'b9yS5gEnQTGbNsu3FIhbqlgQ9g7Yplc9VCZWuOHR2Y4Wc996iZ/u8+3BE8W2IkPGn0+iqnaX/7gQ+NZbL3OHGA=='
$name = 'claude-code-win32-x64'
$tools = Join-Path (Split-Path $PSScriptRoot) 'tools'
$folder = Join-Path $tools "claude\node_modules\@anthropic-ai\$name"
if (Test-Path "$folder\claude.exe") { "Already there: $(& "$folder\claude.exe" --version)"; return }
$work = Join-Path $tools "claude-download-$PID"
New-Item -ItemType Directory $work | Out-Null
try {
    $file = Join-Path $work 'package.tgz'
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest "https://registry.npmjs.org/@anthropic-ai/$name/-/$name-$version.tgz" -OutFile $file
    $stream = [IO.File]::OpenRead($file)
    try { $hash = [Convert]::ToBase64String([Security.Cryptography.SHA512]::Create().ComputeHash($stream)) } finally { $stream.Close() }
    if ($hash -ne $sha512) { throw 'This is not the expected file. It was not used.' }
    & "$env:SystemRoot\System32\tar.exe" -xf $file -C $work
    if ($LASTEXITCODE) { throw 'The package could not be unpacked.' }
    New-Item -ItemType Directory -Force (Split-Path $folder) | Out-Null
    Move-Item "$work\package" $folder
} finally { Remove-Item -Recurse -Force $work }
"Ready: $(& "$folder\claude.exe" --version)"
