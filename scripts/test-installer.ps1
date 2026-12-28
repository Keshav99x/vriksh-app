# Tries out\Vriksh-Setup.exe on a machine that nobody uses, such as GitHub's. It installs, repairs and removes Vriksh.
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This is only for a build machine: it would remove your own Vriksh.' }
$setup, $app = (Resolve-Path out\Vriksh-Setup.exe).Path, "$env:LOCALAPPDATA\Programs\Vriksh"
$data, $entry = "$env:LOCALAPPDATA\Vriksh", 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1C2B0E-5E0B-4C8C-9E1D-7A9F2D3B8C41}_is1'
function Run($program) { (Start-Process $program '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru).ExitCode }
function Must($what, $true_) { if (-not $true_) { throw "Not so: $what" }; "ok: $what" }

# The chats of a copy from the ZIP file, which is open.
New-Item -ItemType Directory -Force $data | Out-Null
Set-Content "$data\chats.db" 'my chats'
$held = [IO.File]::Open("$data\open.lock", 'OpenOrCreate', 'ReadWrite', 'None')
Must 'nothing is installed while Vriksh is open' ((Run $setup) -ne 0 -and -not (Test-Path $app))
$held.Close()

Must 'it installs without an administrator' ((Run $setup) -eq 0 -and (Test-Path "$app\Vriksh.exe") -and (Test-Path $entry))
Must 'it is in the start menu' (Test-Path "$([Environment]::GetFolderPath('Programs'))\Vriksh.lnk")
Must 'the program is the one that was built' ((Get-FileHash "$app\Vriksh.exe").Hash -eq (Get-FileHash $env:PROGRAM).Hash)
Must 'Windows knows its version' ((Get-ItemProperty $entry).DisplayVersion -eq $env:VERSION)
# An older version waits, and one is kept from before.
New-Item -ItemType Directory "$app\update" | Out-Null
'Vriksh.exe', 'Vriksh.sha256', 'previous.exe' | ForEach-Object { Set-Content "$app\update\$_" 'old' }
Must 'it installs again over itself' ((Run $setup) -eq 0)
Must 'an older version that waited is gone, and the one before is kept' (-not (Test-Path "$app\update\Vriksh.sha256") -and (Test-Path "$app\update\previous.exe"))

$held = [IO.File]::Open("$data\open.lock", 'OpenOrCreate', 'ReadWrite', 'None')
Run "$app\unins000.exe" | Out-Null
Must 'an open Vriksh is not removed' (Test-Path "$app\Vriksh.exe")
$held.Close()
Run "$app\unins000.exe" | Out-Null
# The program that removes ends a moment after it has said so.
for ($n = 0; (Test-Path $app) -and $n -lt 50; $n++) { Start-Sleep -Milliseconds 200 }
Must 'it is removed' (-not (Test-Path $app) -and -not (Test-Path $entry))
Must 'the chats stay' ((Get-Content "$data\chats.db") -eq 'my chats')
Remove-Item $data -Recurse
