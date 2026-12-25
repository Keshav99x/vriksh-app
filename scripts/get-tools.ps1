# Gets what "Search in this project" needs, into Vriksh's own tools folder.
# Every version is fixed and every file is checked. Needs Python 3.12. Delete the two folders to undo.
#   Search model: minishlab/potion-base-8M, 31 MB, MIT, from Hugging Face
#   Graphify 0.9.133 and the packages it needs, 25 MB, Apache-2.0 for Graphify itself, from PyPI
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$model = Join-Path $root 'tools\search-model'
$from = 'https://huggingface.co/minishlab/potion-base-8M/resolve/bf8b056651a2c21b8d2565580b8569da283cab23'
$files = @{
    'config.json'       = '2a6ac0e9aaa356a68a5688070db78fc3a464fefe85d2f06a1905ce3718687553'
    'tokenizer.json'    = 'e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50'
    'model.safetensors' = 'f65d0f325faadc1e121c319e2faa41170d3fa07d8c89abd48ca5358d9a223de2'
}
New-Item -ItemType Directory -Force $model | Out-Null
foreach ($name in $files.Keys) {
    $file = Join-Path $model $name
    if ((Test-Path $file) -and (Get-FileHash $file).Hash -eq $files[$name]) { continue }
    Invoke-WebRequest "$from/$name" -OutFile "$file.part"
    if ((Get-FileHash "$file.part").Hash -ne $files[$name]) { throw "$name is not the expected file. It was not used." }
    Move-Item -Force "$file.part" $file
}
$graphify = Join-Path $root 'tools\graphify'
if (-not (Test-Path "$graphify\Scripts\graphify.exe")) {
    if (-not (Get-Command py -ErrorAction SilentlyContinue)) { throw 'Python 3.12 is needed for Graphify. Get it from https://www.python.org, with its launcher.' }
    py -3.12 -m venv $graphify
    if ($LASTEXITCODE) { throw 'Python 3.12 is needed for Graphify.' }
    & "$graphify\Scripts\python.exe" -m pip install --quiet --disable-pip-version-check --no-deps --only-binary :all: --require-hashes -r "$PSScriptRoot\graphify.txt"
    if ($LASTEXITCODE) { throw 'Graphify could not be installed.' }
}
'Ready.'
