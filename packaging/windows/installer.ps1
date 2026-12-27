#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [scriptblock]$AfterTests
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$project = (Resolve-Path -LiteralPath "$PSScriptRoot/../..").Path
$tag = "v$Version"
$filename = "RustX-$Version-windows-x64-setup.exe"
$dist = Join-Path $project 'dist'
$destination = Join-Path $dist $filename
$compiler = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Inno Setup 6/ISCC.exe'

function Assert-InstallerRevision {
    if ((git remote get-url origin) -notmatch '^https://github.com/Anerson-Auf/RustX(\.git)?$' -or
        (git branch --show-current) -cne 'main' -or (git rev-parse HEAD) -cne $Commit -or
        (git rev-parse "refs/tags/$tag") -cne $Commit -or (git status --porcelain)) {
        throw 'A clean, tagged RustX main checkout is required'
    }
    $refs = @(git ls-remote origin refs/heads/main "refs/tags/$tag")
    if ($refs.Count -ne 2 -or @($refs | Where-Object { !$_.StartsWith("$Commit" + [char]9) }).Count) {
        throw 'Remote tag or main changed'
    }
}

function Invoke-InstallerStep {
    param([string]$Program, [string[]]$Arguments, [int]$Seconds)
    $log = Join-Path $work 'step'
    $process = Start-Process -FilePath $Program -ArgumentList $Arguments -WorkingDirectory $project -Environment $buildEnv -WindowStyle Hidden -PassThru -RedirectStandardOutput "$log.out" -RedirectStandardError "$log.err"
    try {
        try { $process.PriorityClass = 'BelowNormal' } catch { if (!$process.HasExited) { throw } }
        if (!$process.WaitForExit($Seconds * 1000)) {
            throw "$Program exceeded $Seconds seconds (PID $($process.Id))"
        }
        if ($process.ExitCode) {
            Get-Content -LiteralPath "$log.out","$log.err" -Tail 20 | Out-Host
            throw "$Program exited with $($process.ExitCode)"
        }
    } finally {
        if (!$process.HasExited) {
            # Kill only the process tree rooted at the handle we started.
            $process.Kill($true)
            if (!$process.WaitForExit(15000)) { throw "Still running: PID $($process.Id)" }
        }
        $process.Dispose()
    }
}

Push-Location $project
try {
    Assert-InstallerRevision
    if (!(Test-Path -LiteralPath $compiler -PathType Leaf)) { throw 'Install Inno Setup 6 first' }
    if (!(Test-Path -LiteralPath $dist)) { New-Item -ItemType Directory -Path $dist | Out-Null }
    $folder = Get-Item -LiteralPath $dist
    if (!$folder.PSIsContainer -or $folder.LinkType -or $folder.FullName -ne $dist) { throw 'Invalid dist directory' }
    if (!$AfterTests -and (Test-Path -LiteralPath $destination)) { throw "Will not overwrite $destination" }

    $workspace = New-Item -ItemType Directory -Path (Join-Path $dist ('.build-' + [guid]::NewGuid().ToString('N')))
    $work = $workspace.FullName
    try {
        $buildEnv = @{
            RUSTX_VERSION = $Version
            CARGO_INCREMENTAL = '0'
            CARGO_TARGET_DIR = "$work\target"
            TEMP = $work
            TMP = $work
        }
        Write-Host "Building RustX $tag locally with one Cargo job"
        $options = @('--locked','--release','-p','rustx','--bin','rustx','--target','x86_64-pc-windows-msvc','-j','1')
        Invoke-InstallerStep 'cargo.exe' (@('build') + $options) 1800
        $exe = Join-Path $work 'target/x86_64-pc-windows-msvc/release/rustx.exe'
        if ([Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductVersion -cne $Version) { throw 'Executable version mismatch' }
        if ($AfterTests) {
            Write-Host "Testing RustX $tag with one test thread"
            Invoke-InstallerStep 'cargo.exe' (@('test') + $options + @('--','--test-threads=1')) 720
            $summary = Get-Content -LiteralPath "$work/step.out" -Tail 6 |
                Where-Object { $_ -cmatch '^test result: ok\. [1-9]\d* passed; 0 failed; \d+ ignored; \d+ measured; 0 filtered out;' }
            if (!$summary) { throw 'Missing complete RustX test result' }
            Write-Host $summary
        }

        Write-Host 'Packaging Windows x64 installer'
        Invoke-InstallerStep $compiler @('/Qp',"/DVersion=$Version",('"/DBinary={0}"' -f $exe),('"/O{0}"' -f $work),'packaging/windows/setup.iss') 120
        $setup = Join-Path $work $filename
        Invoke-InstallerStep "$PSHOME\pwsh.exe" @('-NoProfile','-NonInteractive','-File','packaging/windows/verify.ps1','-Version',$Version,'-Setup',('"{0}"' -f $setup),'-Binary',('"{0}"' -f $exe)) 30
        Get-Content -LiteralPath "$work/step.out" | Out-Host
        Assert-InstallerRevision
        if ($AfterTests) {
            if (Test-Path -LiteralPath $destination) {
                Write-Host "Existing local installer preserved: $destination"
            } else {
                [IO.File]::Copy($setup, $destination, $false)
                Write-Host "Verified local installer: $destination"
                Write-Host "SHA-256 $((Get-FileHash -LiteralPath $destination).Hash)"
            }
            Copy-Item -LiteralPath $exe -Destination "$work/RustX-$Version-windows-x64-update.bin"
            & $AfterTests $work
            return
        }
        [IO.File]::Move($setup, $destination, $false)
        Write-Host "Verified local installer: $destination"
        Write-Host "SHA-256 $((Get-FileHash -LiteralPath $destination).Hash)"
    } finally {
        $item = Get-Item -LiteralPath $work
        if ($item.Parent.FullName -ne $dist -or $item.FullName -ne $workspace.FullName -or
            $item.Name -cnotmatch '^\.build-[0-9a-f]{32}$' -or $item.LinkType -or (Get-Item -LiteralPath $dist).LinkType -or
            (Get-ChildItem -LiteralPath $work -Recurse -Force -Attributes ReparsePoint | Select-Object -First 1)) {
            throw "Unexpected build directory, cleanup stopped: $work"
        }
        $relative = "dist/$($item.Name)"
        # dist itself is ignored. With -X, git may report the whole parent directory.
        $preview = @(git clean -ndx -- $relative)
        if ($preview.Count -ne 1 -or $preview[0] -cne "Would remove $relative/") {
            throw "Unexpected cleanup plan for $relative"
        }
        git clean -fdx -- $relative
    }
} finally {
    Pop-Location
}
