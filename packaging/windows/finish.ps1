#requires -Version 7.4
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$repo='Anerson-Auf/RustX'
$tag="v$Version"
$deadline=[DateTime]::UtcNow.AddMinutes(100)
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
if ($visibility -ceq 'PUBLIC') {
    foreach ($path in $setup,$binary) {
        gh attestation verify $path --repo $repo --source-ref "refs/tags/$tag" --source-digest $Commit --signer-workflow "$repo/.github/workflows/windows-release.yml" --deny-self-hosted-runners
        if ($LASTEXITCODE) { throw "Cannot verify build provenance for $path" }
    }
}
Assert-CandidateRevision
& "$PSScriptRoot/signing.ps1" -Version $Version -Binary $binary
$paths = @($setup,$binary,"$binary.sig")
Assert-CandidateRevision
gh release create $tag @paths --repo $repo --verify-tag --draft --title "RustX $Version" --generate-notes
$assets=gh release view $tag --repo $repo --json assets | ConvertFrom-Json
foreach ($path in $paths) {
    $digest='sha256:'+(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    $asset=@($assets.assets | Where-Object name -ceq ([IO.Path]::GetFileName($path)))
    if ($asset.Count -ne 1 -or $asset[0].digest -cne $digest) { throw 'Uploaded assets mismatch. Release left in draft.' }
}
Assert-CandidateRevision
gh release edit $tag --repo $repo --draft=false --latest
gh release view $tag --repo $repo --json url,tagName,isDraft --jq '.'


