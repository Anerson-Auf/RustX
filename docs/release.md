# Releasing RustX for Windows

Use PowerShell 7.4+, Git and an authenticated GitHub CLI under the Windows account that holds the RustX signing key. The private key is protected by DPAPI at `%LOCALAPPDATA%\RustXSigning\signing-key.dpapi`. Keep it when cleaning build files. Only the public key belongs in Git.

1. Commit the changes on main.
2. Run `.\packaging\windows\release.ps1 -Check`. On the release machine this is option 4 in `Downloads\releasesss\Release.ps1`.
3. Run again without `-Check`. The script verifies origin and atomically pushes main and the next patch tag. If HEAD is already tagged, it resumes that version.
4. GitHub Actions tests and builds the x64 executable and setup package. The local script checks the candidate commit and version, signs the update payload, uploads a draft and verifies all three SHA-256 digests before publishing. For public releases it also checks the installer and update payload against the workflow, tag and source commit with `gh attestation verify` before signing.

For local packaging without publishing, run the Inno Setup 6 compiler with `/DBinary` pointing to the release executable, `/DVersion` set to the version number and `packaging/windows/setup.iss` as the script. RustX verifies its own update signature. The installer does not carry an Authenticode signature.
