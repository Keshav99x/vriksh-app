# Gets what dictation needs into Vriksh's own tools folder: whisper.cpp and two models, about 1.5 GB.
# Both models know many languages. Every file is checked. Needs an NVIDIA graphics card. Delete tools\whisper to undo.
$ErrorActionPreference = 'Stop'
if (-not (Test-Path (Join-Path $env:SystemRoot 'System32\nvcuda.dll'))) { throw 'No NVIDIA graphics driver was found on this PC. This version of Whisper needs one. Nothing was loaded.' }
$folder = Join-Path $PSScriptRoot '..\tools\whisper'
New-Item -ItemType Directory -Path $folder -Force | Out-Null
function Get-WhisperAsset($url, $name, $checksum) {
    $file = Join-Path $folder $name
    if ((Test-Path -LiteralPath $file) -and (Get-FileHash -LiteralPath $file).Hash -eq $checksum) { return }
    curl.exe -fL --silent --show-error --retry 3 -o "$file.part" $url
    if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath "$file.part").Hash -ne $checksum) { throw "Could not verify $name" }
    Move-Item -LiteralPath "$file.part" -Destination $file -Force
}
Get-WhisperAsset 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cuda-12.4.0-x64.zip' 'cuda.zip' '34f872ce724ca1ff0a4afca481853e5ee74250f8cb22153e499f953562846039'
Expand-Archive -LiteralPath (Join-Path $folder 'cuda.zip') -DestinationPath $folder -Force
Get-WhisperAsset 'https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin' 'turbo.bin' '394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2'
Get-WhisperAsset 'https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin' 'small.bin' 'ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb'
