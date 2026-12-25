# Gets Codex 0.180.0 from OpenAI's official npm package, for Vriksh only.
# The file is checked before it is used. The Codex of your PC is not touched. Delete tools\codex to undo.
$ErrorActionPreference = 'Stop'
$version = '0.180.0-win32-x64'
$sha512 = 'd2lvL89PG2IqUOoF66EeGOUP9swhXcXDrjcEUqf0oEwa6jUWbGGpi6pnZWugr4UsqsHNcPgMlA5JnHINRH6g0Q=='
$program = 'vendor\x86_64-pc-windows-msvc\bin\codex.exe'
$tools = Join-Path (Split-Path $PSScriptRoot) 'tools'
$folder = Join-Path $tools 'codex\node_modules\@openai\codex-win32-x64'
if (Test-Path "$folder\$program") { "Already there: $(& "$folder\$program" --version)"; return }
$work = Join-Path $tools "codex-download-$PID"
New-Item -ItemType Directory $work | Out-Null
try {
    $file = Join-Path $work 'package.tgz'
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest "https://registry.npmjs.org/@openai/codex/-/codex-$version.tgz" -OutFile $file
    $stream = [IO.File]::OpenRead($file)
    try { $hash = [Convert]::ToBase64String([Security.Cryptography.SHA512]::Create().ComputeHash($stream)) } finally { $stream.Close() }
    if ($hash -ne $sha512) { throw 'This is not the expected file. It was not used.' }
    & "$env:SystemRoot\System32\tar.exe" -xf $file -C $work
    if ($LASTEXITCODE) { throw 'The package could not be unpacked.' }
    New-Item -ItemType Directory -Force (Split-Path $folder) | Out-Null
    Move-Item "$work\package" $folder
} finally { Remove-Item -Recurse -Force $work }
"Ready: $(& "$folder\$program" --version)"
