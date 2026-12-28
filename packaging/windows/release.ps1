#requires -Version 7.4
[CmdletBinding()]
param([switch]$Check, [switch]$Next, [switch]$PushOnly, [switch]$InstallerOnly, [switch]$PublishLocal)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    if ($PublishLocal -and ($Next -or $PushOnly -or $InstallerOnly)) { throw 'Incompatible release options' }
    if ($InstallerOnly -and ($Next -or $PushOnly -or $Check)) { throw 'Use -InstallerOnly by itself' }
    if (!$Next) {
        $remote = git remote get-url origin
        if ($remote -notmatch '^https://github.com/Anerson-Auf/RustX(\.git)?$') { throw 'Unexpected remote' }
        $changes = git status --short
        if ((git branch --show-current) -ne 'main') { throw 'Switch to main first' }
        git fetch origin --prune --tags
        $changesets = (git rev-list --left-right --count HEAD...origin/main) -split '\s+'
        if ($changesets[1] -ne '0') { throw 'Sync main first' }
        if ($changes -and !$Check) { throw 'Commit your changes first' }
    }
    $last = git tag --list | Where-Object { $_ -cmatch '^v\d+\.\d+\.\d+$' } |
        ForEach-Object { [version]$_.Substring(1) } | Sort-Object -Descending | Select-Object -First 1
    if (!$last) { $last = [version]'0.1.0' }
    $manifest = Get-Content -LiteralPath 'Cargo.toml' -Raw
    if ($manifest -cnotmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$') { throw 'Expected a stable RustX package version' }
    $declared = [version]$Matches[1]
    $version = if ($declared -gt $last) { $declared.ToString(3) } else {
        '{0}.{1}.{2}' -f $last.Major,$last.Minor,($last.Build+1)
    }
    if ($Next) { return $version }
    $head = git rev-parse HEAD
    $existing = git tag --points-at HEAD | Where-Object { $_ -cmatch '^v\d+\.\d+\.\d+$' }
    if ($Check) {
        Write-Host "RustX main $head / next v$version / tagged $existing"
        if ($changes) { Write-Host 'Working tree has changes' }
        return
    }
    if ($existing) {
        if (@($existing).Count -ne 1) { throw 'Multiple tags' }
        $version = $existing.Substring(1)
        if ($InstallerOnly) {
            & "$PSScriptRoot/installer.ps1" -Version $version -Commit $head
            return
        }
    } else {
        if ($InstallerOnly) { throw 'Local packaging requires an existing tag on main' }
        if ((git ls-remote --tags origin "refs/tags/v$version")) { throw 'Tag exists' }
        git push --atomic origin "${head}:refs/heads/main" "${head}:refs/tags/v$version"
        git fetch origin --tags
    }
    if ($PushOnly) { return }
    & "$PSScriptRoot/finish.ps1" -Version $version -Commit $head -PublishLocal:$PublishLocal
} finally {
    Pop-Location
}


