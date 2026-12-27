#requires -Version 7.4
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [switch]$PublishLocal
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$repo='Anerson-Auf/RustX'
$tag="v$Version"
$deadline=[DateTime]::UtcNow.AddMinutes(100)
. "$PSScriptRoot/publish.ps1"
function Assert-CandidateRevision {
    if ((git rev-parse HEAD) -ne $Commit -or (git status --porcelain)) { throw 'Checkout has changed' }
    foreach ($ref in @('main',$tag)) {
        if ((gh api "repos/$repo/commits/$ref" --jq .sha) -ne $Commit) { throw "Remote $ref no longer matches" }
    }
}
Assert-CandidateRevision
if ((gh release list --repo $repo --limit 50 --json tagName --jq '.[].tagName') -contains $tag) { throw "Release $tag already exists" }
Write-Host "Waiting for Windows candidate $tag at $Commit"
while ($true) {
    $runs = @(gh run list --repo $repo --workflow windows-release.yml --commit $Commit --event push --json databaseId,headBranch,headSha,status,conclusion,url | ConvertFrom-Json | ForEach-Object { $_ } | Where-Object { $_.headSha -eq $Commit -and $_.headBranch -in $tag,'main' })
    $run = $runs | Where-Object headBranch -eq $tag | Select-Object -First 1
    if (!$run) { $run = $runs | Select-Object -First 1 }
    if ($run -and $run.status -eq 'completed') {
        if ($run.conclusion -ne 'success') {
            . "$PSScriptRoot/billing.ps1"
            $readApi = {
                param($path)
                gh api "repos/$repo/$path" | ConvertFrom-Json
            }
            if (Test-RustXRunnerBillingBlock $run $tag $Commit $readApi) {
                if ($PublishLocal) {
                    Assert-LocalRelease
                    & "$PSScriptRoot/installer.ps1" -Version $Version -Commit $Commit -AfterTests {
                        param($Candidate)
                        Publish-RustXCandidate -Dir $Candidate -LocalBuild
                    }
                    return
                }
                Write-Warning "Actions billing prevented the package job from starting. No release will be published. $($run.url)"
                & "$PSScriptRoot/installer.ps1" -Version $Version -Commit $Commit
                throw "Local installer only. Rerun the tagged workflow after resolving billing, then resume release $tag."
            }
            throw "Release workflow failed $($run.url)"
        }
        $artifacts = gh api "repos/$repo/actions/runs/$($run.databaseId)/artifacts" | ConvertFrom-Json
        $candidate = @($artifacts.artifacts | Where-Object { $_.name -eq 'candidate' -and !$_.expired })
        if ($candidate.Count -eq 1) { break }
        if ($run.headBranch -eq $tag) { throw 'Missing candidate' }
    }
    if ([DateTime]::UtcNow -gt $deadline) { throw 'Timed out waiting for Windows build' }
    Start-Sleep -Seconds 30
}
$dir=Join-Path $PWD "target/installer/$tag-$($run.databaseId)"
if (Test-Path -LiteralPath $dir) { $dir += "-$([guid]::NewGuid())" }
gh run download $run.databaseId --repo $repo --name candidate --dir $dir
if ((Get-Content -LiteralPath "$dir/commit.txt" -Raw).Trim() -cne $Commit) { throw 'Wrong candidate commit' }
Publish-RustXCandidate -Dir $dir
