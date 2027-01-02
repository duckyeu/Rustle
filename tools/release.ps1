# Publishes a new version of Rustle: checks, builds, commits, tags, pushes and uploads it.
# Every installed Rustle fetches it from there. Only run this when the owner wants a release.
#
#   powershell -ExecutionPolicy Bypass -File tools\release.ps1 0.3.0 "What is new, in one or two sentences."
#   ... -DryRun    does everything up to the finished program, and publishes nothing

param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][ValidatePattern('^[^"]+$')][string]$Notes,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$repository = 'duckyeu/Rustle'
Set-Location (Split-Path $PSScriptRoot)

function Invoke-Step([string]$What, [scriptblock]$Do) {
    Write-Host "== $What"
    & $Do
    if ($LASTEXITCODE -ne 0) { throw "$What did not work. No new version was published. After that is solved, run this again." }
}

# Rust writes the folders it built in into programs, and with them the name of the Windows user.
function Assert-NothingPrivate([string]$File) {
    $bytes = [IO.File]::ReadAllBytes($File)
    foreach ($encoding in [Text.Encoding]::ASCII, [Text.Encoding]::Unicode) {
        if ($encoding.GetString($bytes).IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "$File contains the name of a private folder. Nothing was published."
        }
    }
}

# Only versions that are newer reach anybody.
$manifest = [IO.File]::ReadAllText("$PWD\Cargo.toml")
$now = [regex]::Match($manifest, '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if ([version]$Version -lt [version]$now) { throw "Cargo.toml already has version $now." }
if ((git branch --show-current) -ne 'main') { throw 'Releases are made from main.' }
if (-not $DryRun) {
    # Everything that can be known now must not fail at the end, when half of it is public.
    Invoke-Step 'Sign-in at GitHub' { gh auth status --active | Out-Null }
    Invoke-Step 'Connection to GitHub' { git fetch --quiet --no-tags origin main }
    git merge-base --is-ancestor origin/main HEAD
    if ($LASTEXITCODE -ne 0) { throw 'GitHub has commits that are missing here. Pull them first.' }
    $releases = gh release list --repo $repository --limit 100 --json tagName,isDraft | Out-String | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'The releases cannot be read. Nothing was published.' }
    if ($releases | Where-Object { $_.tagName -eq "v$Version" -and -not $_.isDraft }) { throw "Version $Version is published already." }
}

if ($Version -ne $now) {
    $manifest = $manifest -replace "(?m)^version = `"$([regex]::Escape($now))`"", "version = `"$Version`""
    [IO.File]::WriteAllText("$PWD\Cargo.toml", $manifest)
}

# The program of this version also writes its number into Cargo.lock.
Invoke-Step 'Tests' { cargo test --offline --workspace --target-dir target/app }
Invoke-Step 'Format' { cargo fmt --all --check }
Invoke-Step 'Lints' { cargo clippy --offline --all-targets --workspace --target-dir target/clippy -- -D warnings }
# Without private folders, and with the C runtime, because a fresh Windows does not have it.
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-Ctarget-feature=+crt-static'
    "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo"
    "--remap-path-prefix=$env:USERPROFILE\.rustup=rustup"
    "--remap-path-prefix=$PWD=rustle"
) -join [char]0x1f
Invoke-Step 'Build' { cargo build --release --offline -p rustle-app --target-dir target/release-app }
$program = "$PWD\target\release-app\release\rustle.exe"
# The same question that every installed Rustle asks before it takes the new one. A program with
# windows does not make PowerShell wait, so that has to be asked for.
$check = Start-Process $program -ArgumentList '--check', $Version -Wait -PassThru -WindowStyle Hidden
if ($check.ExitCode -ne 0) { throw 'The finished program does not start, or has another version.' }

Assert-NothingPrivate $program

# Uploaded under the name that Rustle looks for.
New-Item -ItemType Directory -Force target\release-app\upload | Out-Null
$upload = "$PWD\target\release-app\upload\Rustle.exe"
Copy-Item -Force $program $upload
if ($DryRun) { Write-Host "Ready in $upload. Nothing was published."; exit 0 }

# Installed here as well. A running program can be renamed but not overwritten.
$old = "target\Rustle-previous.exe"
try { Move-Item -Force dist\Rustle.exe $old } catch { Move-Item dist\Rustle.exe "target\Rustle-$(Get-Date -Format yyyyMMddHHmmss).exe" }
Copy-Item $program dist\Rustle.exe

Invoke-Step 'Add' { git add --all }
# Everything that is new since the last push becomes public with it.
git -c core.quotePath=false diff --cached --name-only --diff-filter=d origin/main | ForEach-Object { Assert-NothingPrivate "$PWD\$_" }
git diff --cached --quiet
if ($LASTEXITCODE -ne 0) { Invoke-Step 'Commit' { git commit --quiet -m "Rustle $Version" -m $Notes } }
# A tag that is left from a run that failed moves along, because nobody has that version yet.
Invoke-Step 'Tag' { git tag --force "v$Version" }
Invoke-Step 'Push' { git push --quiet origin main "+refs/tags/v$Version" }
if ($releases | Where-Object { $_.tagName -eq "v$Version" }) {
    Invoke-Step 'Remove the unfinished draft' { gh release delete "v$Version" --repo $repository --yes }
}
# As a draft first: nobody gets a release whose program is still on its way.
Invoke-Step 'Upload' { gh release create "v$Version" $upload --repo $repository --title "Rustle $Version" --notes $Notes --draft --verify-tag }
Invoke-Step 'Publish' { gh release edit "v$Version" --repo $repository --draft=false --latest }

$latest = gh api "repos/$repository/releases/latest" | Out-String | ConvertFrom-Json
$asset = $latest.assets | Where-Object name -eq 'Rustle.exe'
$digest = (Get-FileHash $upload -Algorithm SHA256).Hash.ToLower()
if ($latest.tag_name -ne "v$Version" -or $asset.digest -ne "sha256:$digest") { throw 'GitHub offers something else.' }
Write-Host "Rustle $Version is published. Installed copies fetch it within six hours."
