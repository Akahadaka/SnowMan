# Packs the program that `npm run tauri build` made as a zip, for players who do not want to install SnowMan.
# The zip lands beside the installer.
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot/../.."
$release = "$root/app/src-tauri/target/release"
$version = (Get-Content "$root/app/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version

$folder = "$release/portable"
if (Test-Path $folder) { Remove-Item $folder -Recurse }
$null = New-Item -ItemType Directory $folder
Copy-Item "$release/SnowMan.exe" $folder
Copy-Item "$root/LICENSE" "$folder/LICENSE.txt"
Copy-Item "$root/README.md" "$folder/README.txt"

$zip = "$release/bundle/nsis/SnowMan_${version}_x64-portable.zip"
Compress-Archive -Path "$folder/*" -DestinationPath $zip -Force
Write-Output $zip
