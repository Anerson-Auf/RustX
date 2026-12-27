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
if ($package.LinkType -or $exe.LinkType -or $key.LinkType) { throw 'Unexpected link in installer inputs' }
if ($package.VersionInfo.ProductVersion.Trim() -cne $Version -or $exe.VersionInfo.ProductVersion -cne $Version) {
    throw 'Installer version mismatch'
}
Add-Type -Path "$PSScriptRoot/Installer.cs"
[RustX.Packaging.Installer]::Verify($package.FullName, $exe.FullName, $key.FullName)
Write-Host "RustX ${Version}: executable and public update key match the installer payloads"
