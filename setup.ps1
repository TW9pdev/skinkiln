# Downloads the engine and the models (about 2.8 GB) from their authors, and checks each file.
param([string]$Root = $PSScriptRoot, [string]$System = [Environment]::SystemDirectory)
$ErrorActionPreference = 'Stop'
# The engine needs the Visual C++ runtime. Many PCs have it already.
$runtime = 'msvcp140.dll', 'msvcp140_codecvt_ids.dll', 'vcomp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'
if ($runtime | Where-Object { -not (Test-Path (Join-Path $System $_)) }) {
    Write-Host 'The Microsoft Visual C++ runtime is missing. Install it from Microsoft, then run this again:'
    Write-Host 'https://aka.ms/vs/17/release/vc_redist.x64.exe'
    exit 1
}
$hf = 'https://huggingface.co'
$files = @(
    @{ Path = 'models/flux-2-klein-base-4b-Q4_K_M.gguf'; Hash = '5e3893a005ec1b0515ba6c23f6a93bec37ddf7fd2dfcf101fef4e19bc53c3a1c'
       Url = "$hf/unsloth/FLUX.2-klein-base-4B-GGUF/resolve/2ea5cccd7d42769c39a848d55a6ebe5987b97354/flux-2-klein-base-4b-Q4_K_M.gguf" }
    @{ Path = 'models/flux2-vae.safetensors'; Hash = '868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3'
       Url = "$hf/Comfy-Org/Flux-2-Klein-4B/resolve/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/split_files/vae/flux2-vae.safetensors" }
    @{ Path = 'models/sking_v73.safetensors'; Hash = '6691a0f12852d56164c44c72fa58c12dd2114731429372db723f7709128869f7'
       Url = "$hf/EntropyDrop/Sking/resolve/76d7a6e0755681305b4d79233abbc38efb1aa489/sking_v73_flux_4b_000027000.safetensors" }
    @{ Path = 'engine.zip'; Hash = 'c5243240d92027d2b59e835e8e863d83bfad5494b2ba551707189767ef56b8f8'
       Url = 'https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1307-0a45f1e/sd-master-0a45f1e-bin-win-vulkan-x64.zip' }
)
New-Item -ItemType Directory -Force (Join-Path $Root 'models') | Out-Null
$engine = Join-Path $Root 'engine'
# Written after a complete install: says which engine is there.
$stamp = Join-Path $engine 'installed.txt'
foreach ($file in $files) {
    $path = Join-Path $Root $file.Path
    if ($file.Path -eq 'engine.zip' -and (Test-Path $stamp) -and (Get-Content $stamp -TotalCount 1) -eq $file.Hash) {
        Write-Host 'Already there: engine'; continue
    }
    if (Test-Path $path) {
        if ((Get-FileHash $path -Algorithm SHA256).Hash -eq $file.Hash) { Write-Host "Already there: $($file.Path)"; continue }
        throw "$($file.Path) is not the expected file. Move it away, then run this script again."
    }
    Write-Host "Downloading $($file.Path)"
    # .part files are resumed if the script was interrupted.
    if (-not ((Test-Path "$path.part") -and (Get-FileHash "$path.part" -Algorithm SHA256).Hash -eq $file.Hash)) {
        & curl.exe -fL --retry 3 -C - -o "$path.part" $file.Url
        if ($LASTEXITCODE -ne 0) { throw "Download failed: $($file.Url)" }
    }
    if ((Get-FileHash "$path.part" -Algorithm SHA256).Hash -ne $file.Hash) {
        Remove-Item "$path.part"
        throw "Wrong checksum for $($file.Path). Run this script again."
    }
    Move-Item "$path.part" $path
}
$zip = Join-Path $Root 'engine.zip'
if (Test-Path $zip) {
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    # An older engine is replaced as a whole. Close Skinkiln first.
    if (Test-Path $engine) { Remove-Item $engine -Recurse -Force }
    Expand-Archive $zip $engine -Force
    # Only the server is used.
    'sd-cli.exe', 'start-server.bat', 'start-server.sh' | ForEach-Object { Join-Path $engine $_ } | Where-Object { Test-Path $_ } | Remove-Item
    Set-Content $stamp $hash -Encoding ascii
    Remove-Item $zip
}
Write-Host 'Ready.'
