#requires -Version 7.4

function Test-RustXRunnerBillingBlock {
    param($Run, [string]$Tag, [string]$Commit, [scriptblock]$ReadApi)
    if ($Run.status -cne 'completed' -or $Run.conclusion -cne 'failure' -or
        $Run.headBranch -cne $Tag -or $Run.headSha -cne $Commit) { return $false }

    $id = $Run.databaseId
    if ("$id" -notmatch '^\d+$') { return $false }
    $jobs = & $ReadApi "actions/runs/$id/jobs"
    $build = @($jobs.jobs | Where-Object name -ceq 'package')
    if ($build.Count -ne 1) { return $false }
    $job = $build[0]
    if ($job.run_id -ne $id -or $job.head_sha -cne $Commit -or $job.head_branch -cne $Tag -or
        $job.conclusion -cne 'failure' -or $job.steps -isnot [array] -or $job.steps.Count -ne 0 -or
        "$($job.id)" -notmatch '^\d+$') { return $false }

    $notes = @(& $ReadApi "check-runs/$($job.id)/annotations")
    $errors = @($notes | Where-Object annotation_level -ceq 'failure')
    return $errors.Count -eq 1 -and $errors[0].path -ceq '.github' -and
        $errors[0].message -match '^The job was not started because (recent account payments have failed|your spending limit needs to be increased)'
}
