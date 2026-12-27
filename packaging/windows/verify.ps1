#requires -Version 7.4
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Binary
)

$ErrorActionPreference = 'Stop'
$package = Get-Item -LiteralPath $Setup
$exe = Get-Item -LiteralPath $Binary
$key = Get-Item -LiteralPath "$PSScriptRoot/update-key.der"
# Cargo can hard-link release/rustx.exe to the corresponding file in deps.
# A hard link names the same file. Reparse points can redirect a path.
foreach ($file in $package, $exe, $key) {
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected directory or reparse point: $($file.Name)"
    }
}
if ($package.LinkType -or $key.LinkType) { throw 'Expected independent installer and public key files' }
if ($package.VersionInfo.ProductVersion.Trim() -cne $Version -or $exe.VersionInfo.ProductVersion -cne $Version) {
    throw 'Installer version mismatch'
}
Add-Type -Path "$PSScriptRoot/Installer.cs"
[RustX.Packaging.Installer]::Verify($package.FullName, $exe.FullName, $key.FullName)
Write-Host "RustX ${Version}: executable and public update key match the installer payloads"
