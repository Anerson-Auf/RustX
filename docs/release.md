# Releasing RustX for Windows

Use PowerShell 7.4+, Git and an authenticated GitHub CLI under the Windows account that holds the RustX signing key. The private key is protected by DPAPI at `%LOCALAPPDATA%\RustXSigning\signing-key.dpapi`. Keep it when cleaning build files. Only the public key belongs in Git.

1. For a minor or major release, set the RustX package version in `Cargo.toml` and `Cargo.lock` before committing to main. For a patch, leave the version unchanged.
2. Run `.\packaging\windows\release.ps1 -Check`. On the release machine this is option 4 in `Downloads\releasesss\Release.ps1`.
3. Run again without `-Check`. The script verifies origin and atomically pushes main and a tag. It uses the package version if it is newer than the latest stable tag, otherwise it increments the patch number. If HEAD is already tagged, it resumes that version.
4. GitHub Actions tests and builds the x64 executable and setup package. The local script checks the candidate commit and version, signs the update payload, uploads a draft and verifies all three SHA-256 digests before publishing. For public releases it also checks the installer and update payload against the workflow, tag and source commit with `gh attestation verify` before signing.

## Build an installer without publishing

With Inno Setup 6 installed in its default location, run the following from the project directory on a clean, tagged `main`. Both remote refs must match the checkout.

```powershell
.\packaging\windows\release.ps1 -InstallerOnly
```

The script builds one x64 binary with the locked dependencies and one Cargo job. It uses a temporary folder inside `dist` for build output. Before moving the installer to `dist\RustX-<version>-windows-x64-setup.exe`, it compares the executable and public update key inside the package with the build inputs using SHA-256. It checks the file versions and remote refs again. An existing installer is never overwritten. The check expects the two files and non-solid ZIP compression specified in `setup.iss`. Update the verifier when changing that layout.

## If Actions cannot start

Option 4 also builds the local installer when the tagged `package` job has zero steps and GitHub reports an account billing failure. A failed test, compilation error, cancellation or missing artifact stops the release. Run `.\packaging\windows\billing.tests.ps1` to check this decision offline.

By default the command exits with an error after this local build. The installer is for manual installation. This path skips the CI test suite, signing and publication. To resume, rerun the original tagged workflow after resolving billing. Run option 4 again on the same commit once the workflow succeeds. The installer does not carry an Authenticode signature.

### Publish a tested local build

For the private repository only, the release operator can explicitly enable a fallback for a billing block on the first attempt of the latest tag.

```powershell
& "$HOME\Downloads\releasesss\Release.ps1" 4 -PublishLocal
# Equivalent from the project directory
.\packaging\windows\release.ps1 -PublishLocal
```

Use either command once. A successful Actions run still takes precedence. If the runner cannot start because of billing, the script builds from the tagged checkout and runs the same locked RustX binary tests as CI with one test thread. The build and tests have separate 30- and 12-minute limits. It checks the installer against the executable and public key, then signs the update and checks the draft assets as usual. The release notes identify the local build.

If a setup file for this version already exists in `dist`, the script preserves it. Only files from the fresh build are uploaded. An interrupted upload can leave a draft. Inspect its assets before retrying. Never move a tag to replace an existing release.
