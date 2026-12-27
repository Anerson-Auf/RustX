#requires -Version 7.4
# Test the publication gate with synthetic GitHub responses. Never sign or upload.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/billing.ps1"
. "$PSScriptRoot/publish.ps1"

$repo = 'example/fixture'
$Commit = '1' * 40
$tag = 'v1.0.10'
$latest = $tag
$visibility = 'PRIVATE'
$run = @{ status='completed'; conclusion='failure'; headBranch=$tag; headSha=$Commit; databaseId=101 }
$currentRun = @{
    id=101; run_attempt=1; event='push'; path='.github/workflows/windows-release.yml'
    head_branch=$tag; head_sha=$Commit; status='completed'; conclusion='failure'
}
$job = @{ id=177; name='package'; steps=@(); head_sha=$Commit; head_branch=$tag; run_id=101; conclusion='failure' }
$readApi = {
    param($path)
    switch ($path) {
        'actions/runs/101' { $currentRun }
        'actions/runs/101/jobs' { @{jobs=@($job)} }
        'check-runs/177/annotations' {
            @{ path='.github'; annotation_level='failure'; message='The job was not started because your spending limit needs to be increased.' }
        }
        default { throw "Unexpected endpoint $path" }
    }
}

function gh {
    if (($args -join ' ') -cne "repo view $repo --json visibility --jq .visibility") { throw 'Unexpected gh command' }
    $visibility
}
function git {
    if (($args -join ' ') -cne 'ls-remote --tags --refs origin') { throw 'Unexpected git command' }
    "$Commit refs/tags/v1.0.9"
    "$Commit refs/tags/$tag"
    "$Commit refs/tags/$latest"
}
function Assert-Refused([string]$Case, [string]$Reason) {
    try { Assert-LocalRelease }
    catch {
        if ($_.Exception.Message -notlike $Reason) { throw }
        return
    }
    throw "Accepted $Case"
}
Assert-LocalRelease
foreach ($visibility in 'PUBLIC','INTERNAL','') { Assert-Refused 'visibility' '*private repository' }
$visibility = 'PRIVATE'
$latest = 'v1.0.11'
Assert-Refused 'old version' '*latest patch tag*'
$latest = $tag
foreach ($key in 'run_attempt','event','path','head_sha','head_branch','status','conclusion','id') {
    $old = $currentRun[$key]
    $currentRun[$key] = '2'
    Assert-Refused $key '*original tagged run*'
    $currentRun[$key] = $old
}
$job.steps = @(@{name='Test';conclusion='failure'})
Assert-Refused 'failed tests' '*original tagged run*'
$job.steps = @()
Assert-LocalRelease

$paths = @("$PSScriptRoot/billing.ps1", "$PSScriptRoot/publish.ps1", "$PSScriptRoot/finish.ps1")
$assets = foreach ($path in $paths) {
    @{ name=[IO.Path]::GetFileName($path); state='uploaded'; digest='sha256:'+(Get-FileHash $path).Hash.ToLowerInvariant() }
}
Assert-RustXDraft $paths $assets
function Assert-DraftRejected($Files) {
    try { Assert-RustXDraft $paths $Files }
    catch {
        if ($_.Exception.Message -notlike '*left in draft*') { throw }
        return
    }
    throw 'Accepted an invalid release'
}
Assert-DraftRejected ($assets + $assets[0])
Assert-DraftRejected @($assets[0], $assets[1], $assets[0])
$assets[0].state = 'new'
Assert-DraftRejected $assets
$assets[0].state = 'uploaded'
$assets[1].digest = $assets[2].digest
Assert-DraftRejected $assets
Write-Host 'Local publication checks passed'
