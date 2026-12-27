#requires -Version 7.4
# Exercise the release decision without running git, a build or a network request.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/billing.ps1"
$sha = '1' * 40
$tag = 'v1.0.2'
$run = @{ status='completed'; conclusion='failure'; headBranch=$tag; headSha=$sha; databaseId=101 }
$job = @{ id=177; name='package'; steps=@(); head_sha=$sha; head_branch=$tag; run_id=101; conclusion='failure' }
$billing = "The job was not started because recent account payments have failed or your spending limit needs to be increased."
$failure = @{ path='.github'; annotation_level='failure'; message=$billing }
$jobs = @($job)
$notes = @($failure)
$mock = {
    param($path)
    switch ($path) {
        'actions/runs/101/jobs' { @{jobs=$jobs} }
        'check-runs/177/annotations' { $notes }
        default { throw "Unexpected endpoint $path" }
    }
}

function Assert-Decision([bool]$Expected, [string]$Case) {
    $outcome = Test-RustXRunnerBillingBlock $run $tag $sha $mock
    if ($outcome -isnot [bool] -or $outcome -ne $Expected) { throw "Unexpected decision for $Case" }
}
Assert-Decision $true 'no runner due to billing'
$job.steps = @(@{ name='tests'; conclusion='failure' })
Assert-Decision $false 'tests started'
$job.steps = $null
Assert-Decision $false 'missing step data'
$job.steps = @()
$failure.message = 'Job failed'
Assert-Decision $false 'unrelated failure'
$failure.message = $billing
$failure.path = 'build.rs'
Assert-Decision $false 'source annotation'
$failure.path = '.github'
$notes = @($failure, $failure)
Assert-Decision $false 'ambiguous cause'
$notes = @($failure)
$jobs = @($job, $job)
Assert-Decision $false 'duplicate jobs'
$jobs = @($job)
$job.head_sha = '2' * 40
Assert-Decision $false 'wrong revision'
$job.head_sha = $sha
$run.headBranch = 'main'
Assert-Decision $false 'branch run'
$run.headBranch = $tag
$run.conclusion = 'cancelled'
Assert-Decision $false 'cancelled run'
$run.conclusion = 'success'
Assert-Decision $false 'successful run'
Write-Host 'Release routing checks passed'
