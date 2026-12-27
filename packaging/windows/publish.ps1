#requires -Version 7.4

function Assert-LocalRelease {
    if ((gh repo view $repo --json visibility --jq '.visibility') -cne 'PRIVATE') {
        throw 'Local releases require a private repository'
    }
    $current = & $readApi "actions/runs/$($run.databaseId)"
    if ($current.run_attempt -ne 1 -or $current.id -ne $run.databaseId -or
        $current.event -cne 'push' -or $current.path -cne '.github/workflows/windows-release.yml' -or
        $current.head_branch -cne $tag -or $current.head_sha -cne $Commit -or
        $current.status -cne 'completed' -or $current.conclusion -cne 'failure' -or
        !(Test-RustXRunnerBillingBlock $run $tag $Commit $readApi)) {
        throw 'Local release requires the original tagged run blocked before any package step'
    }
    $tags = git ls-remote --tags --refs origin
    $latest = $tags | ForEach-Object {
        if ($_ -cmatch 'refs/tags/v(\d+\.\d+\.\d+)$') { [version]$Matches[1] }
    } | Sort-Object -Descending | Select-Object -First 1
    if ("v$latest" -cne $tag) { throw 'Only the latest patch tag can be published locally' }
}

function Assert-RustXDraft {
    param([string[]]$Paths, $Assets)
    if (@($Assets).Count -ne 3 -or $Paths.Count -ne 3) { throw 'Unexpected asset count. Release left in draft.' }
    foreach ($path in $Paths) {
        $digest = 'sha256:' + (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        $asset = @($Assets | Where-Object name -ceq ([IO.Path]::GetFileName($path)))
        if ($asset.Count -ne 1 -or $asset[0].digest -cne $digest -or $asset[0].state -cne 'uploaded') {
            throw 'Uploaded assets mismatch. Release left in draft.'
        }
    }
}

function Publish-RustXCandidate {
    param([string]$Dir, [switch]$LocalBuild)
    $base=Join-Path $dir "RustX-$Version-windows-x64"
    $binary="$base-update.bin"
    $setup="$base-setup.exe"
    foreach ($path in @($binary,$setup)) {
        $file=Get-Item -LiteralPath $path
        if ($file.Length -lt 1MB -or $file.Length -gt 256MB -or $file.LinkType) { throw 'Unexpected release file' }
    }
    if ([Diagnostics.FileVersionInfo]::GetVersionInfo($binary).ProductVersion -cne $Version) { throw 'Wrong executable version' }
    $visibility = gh repo view $repo --json visibility --jq '.visibility'
    if ($visibility -cnotin @('PUBLIC', 'PRIVATE', 'INTERNAL')) { throw 'Unknown repository visibility' }
    if ($LocalBuild -and $visibility -cne 'PRIVATE') { throw 'Local releases require a private repository' }
    if ($visibility -ceq 'PUBLIC') {
        foreach ($path in $setup,$binary) {
            gh attestation verify $path --repo $repo --source-ref "refs/tags/$tag" --source-digest $Commit --signer-workflow "$repo/.github/workflows/windows-release.yml" --deny-self-hosted-runners
            if ($LASTEXITCODE) { throw "Cannot verify build provenance for $path" }
        }
    }
    & "$PSScriptRoot/verify.ps1" -Version $Version -Setup $setup -Binary $binary
    Assert-CandidateRevision
    if ($LocalBuild) { Assert-LocalRelease }
    & "$PSScriptRoot/signing.ps1" -Version $Version -Binary $binary
    $paths = @($setup,$binary,"$binary.sig")
    Assert-CandidateRevision
    $notes = @()
    if ($LocalBuild) {
        $notes = @('--notes', 'Built and tested locally on Windows x64. GitHub Actions could not start the package job.')
    }
    gh release create $tag @paths @notes --repo $repo --verify-tag --draft --title "RustX $Version" --generate-notes
    $assets=gh release view $tag --repo $repo --json assets | ConvertFrom-Json
    Assert-RustXDraft -Paths $paths -Assets $assets.assets
    Assert-CandidateRevision
    if ($LocalBuild) { Assert-LocalRelease }
    gh release edit $tag --repo $repo --draft=false --latest
    gh release view $tag --repo $repo --json url,tagName,isDraft --jq '.'
}
