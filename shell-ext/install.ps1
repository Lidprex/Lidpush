# Local testing only. Needs Windows 11 x64, Developer Mode, and LidPush already installed.
param([string]$AppDir = "$env:LOCALAPPDATA\LidPush", [switch]$Uninstall)
$ErrorActionPreference = "Stop"

Get-AppxPackage -Name "Lidprex.LidPush" | Remove-AppxPackage
if ($Uninstall) { Stop-Process -Name explorer -Force; return }

if (-not (Test-Path "$AppDir\lidpush.exe")) {
    throw "lidpush.exe not found in $AppDir. Run again with -AppDir `"<install folder>`"."
}
cargo build --release --manifest-path "$PSScriptRoot\Cargo.toml"
if ($LASTEXITCODE -ne 0) { throw "Build failed." }

Stop-Process -Name explorer, dllhost -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 1
Copy-Item "$PSScriptRoot\target\release\lidpush_shell.dll", "$PSScriptRoot\AppxManifest.xml" $AppDir -Force
Copy-Item "$PSScriptRoot\..\src-tauri\icons\128x128.png" "$AppDir\lidpush-logo.png" -Force
Add-AppxPackage -Register "$AppDir\AppxManifest.xml" -ExternalLocation $AppDir
Stop-Process -Name explorer -Force
Write-Host "Done. Right-click a folder."
