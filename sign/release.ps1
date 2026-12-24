# Makes a release of one program - called by the release.ps1 in every repo, so the rules exist once.
#
# What it does: checks that the release is exactly what GitHub has, builds into a folder of its own (dist\ and your data are
# not touched), adds licence, notices and Liesmich.txt, packs and signs the zip (`sign`, DESIGN.md 15.6) and publishes zip
# and signature as GitHub release v<version>. The version comes from Cargo.toml, "what is new" from CHANGELOG.md.
#
#   -Check   a rehearsal: the same zip, signed with a key made for this one time, stays in target\release-check\. Nothing is
#            uploaded, the release key is not touched, and what would stop a real release is only said.
#
# Requirements: git; for a real release the GitHub CLI (gh), signed in, and the release key.
param([Parameter(Mandatory)][string]$Folder, [switch]$Check)
$ErrorActionPreference = 'Stop'
$toolbox = Split-Path $PSScriptRoot -Parent
Set-Location $Folder
$Folder = (Get-Location).Path

function Stop-Or-Say($text) {
    if ($Check) { Write-Warning "A real release would stop here: $text" } else { throw $text }
}
# Git writes its progress to stderr; with 'Stop', Windows PowerShell would take that for an error.
function Invoke-Git($repo, [string[]]$arguments) {
    $ErrorActionPreference = 'Continue'
    $out = & git -C $repo @arguments 2>$null
    if ($LASTEXITCODE -ne 0) { throw "git $($arguments -join ' ') failed in $repo" }
    $out
}

# ---------- the GitHub CLI: asked for before the long build ----------
if (-not $Check) {
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw 'the GitHub CLI (gh) is missing: https://cli.github.com' }
    $ErrorActionPreference = 'Continue'
    gh auth status --hostname github.com *> $null
    $signedIn = $LASTEXITCODE -eq 0
    $ErrorActionPreference = 'Stop'
    if (-not $signedIn) { throw 'the GitHub CLI is not signed in - run: gh auth login' }
}

# ---------- what is released is what GitHub has ----------
# The program, and the kit that is compiled into it: whoever clones the program gets the kit from GitHub, too.
foreach ($repo in @($Folder, $toolbox) | Select-Object -Unique) {
    if (Invoke-Git $repo @('status', '--porcelain')) { Stop-Or-Say "there are uncommitted changes in $repo" }
    if (-not $Check) { Invoke-Git $repo @('fetch', '--quiet', 'origin') }
    if ((Invoke-Git $repo @('rev-parse', 'HEAD')) -ne (Invoke-Git $repo @('rev-parse', 'origin/main'))) {
        Stop-Or-Say "$repo is not at origin/main - push first, or go to main"
    }
}
$commit = Invoke-Git $Folder @('rev-parse', 'HEAD')
$kit = Invoke-Git $toolbox @('rev-parse', '--short=7', 'HEAD')

# ---------- build ----------
$target = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).target_directory
$work = Join-Path $target 'release-check'
$stage = Join-Path $work 'files'
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
& (Join-Path $Folder 'build.ps1') -Into $stage -ForRelease
if ($LASTEXITCODE -ne 0) { throw 'the build failed' }

$manifest = Get-Content (Join-Path $stage 'program.json') -Raw -Encoding utf8 | ConvertFrom-Json
$version = $manifest.version
$title = if ($manifest.name -is [string]) { $manifest.name } else { $manifest.name.en }
$name = "$($manifest.id)-$version"
$tag = "v$version"
# A tag without its release would silently give the release that old commit instead of this one.
if (Invoke-Git $Folder @('tag', '--list', $tag)) { Stop-Or-Say "the tag $tag is already there on this PC - delete it, or raise the version in Cargo.toml" }
if (-not (Test-Path (Join-Path $stage $manifest.exe))) { throw "the build has no $($manifest.exe)" }
if ($manifest.kit -ne $kit) { Stop-Or-Say "it was built with kit $($manifest.kit), the Toolbox's repo stands at $kit" }

# ---------- what lies beside the exe ----------
foreach ($file in 'README.md', 'LICENSE') { Copy-Item $file $stage -Force }
$crate = if (Test-Path 'toolbox\Cargo.toml') { 'toolbox' } else { '.' }
# In a build folder of its own: build.ps1 builds with other flags, and the two would undo each other's work every time.
$sign = @('run', '--release', '--quiet', '--target-dir', (Join-Path $toolbox 'target\sign'), '--manifest-path', (Join-Path $toolbox 'Cargo.toml'), '-p', 'sign', '--')
& cargo @sign notices (Resolve-Path $crate).Path (Join-Path $stage 'THIRD-PARTY-NOTICES.txt')
if ($LASTEXITCODE -ne 0) { throw 'the licences could not be collected' }
$utf8 = [Text.UTF8Encoding]::new($false)
$readme = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'Liesmich.txt'), $utf8)
$readme = $readme.Replace('{name}', $title).Replace('{exe}', $manifest.exe).Replace('{repository}', $manifest.repository).Replace('{version}', $version)
# With a byte order mark, so that every editor shows the umlauts.
[IO.File]::WriteAllText((Join-Path $stage 'Liesmich.txt'), $readme, [Text.UTF8Encoding]::new($true))

# A fresh Windows may not have VCRUNTIME140.dll: it has to be linked into every exe (.cargo\config.toml, DESIGN.md 9).
foreach ($file in Get-ChildItem $stage -Recurse -File -Filter '*.exe') {
    if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($file.FullName)) -match 'VCRUNTIME140') { throw "$($file.Name) needs the Visual C++ runtime - is .cargo\config.toml missing?" }
}

# Nothing of this PC: no data, no path of the user folder in a text (build.ps1 -ForRelease looks into the exe).
if (Test-Path (Join-Path $stage 'data')) { throw 'the build put a data folder into the release' }
$user = Split-Path $env:USERPROFILE -Leaf
foreach ($file in Get-ChildItem $stage -Recurse -File | Where-Object Extension -in '.txt', '.md', '.json', '') {
    if ([IO.File]::ReadAllText($file.FullName) -match "Users[\\/]+$([regex]::Escape($user))") { throw "$($file.Name) holds the path of your user folder" }
}

# ---------- what is new ----------
$changes = ([IO.File]::ReadAllText((Join-Path $Folder 'CHANGELOG.md'), $utf8) -replace "`r", '')
$part = [regex]::Match($changes, "(?ms)^## $([regex]::Escape($version))[^\n]*\n(.*?)(?=^## |\z)")
if (-not $part.Success) { throw "CHANGELOG.md has no heading '## $version'" }
$general = [IO.File]::ReadAllText((Join-Path $Folder 'RELEASE.md'), $utf8).Trim()
$notes = Join-Path $work 'notes.md'
[IO.File]::WriteAllText($notes, "$general`n`n## New in $version`n`n$($part.Groups[1].Value.Trim())`n", $utf8)

# ---------- pack, sign, publish ----------
if (-not $Check) {
    # "release not found" comes on stderr - with 'Stop', Windows PowerShell would end the script right there.
    $ErrorActionPreference = 'Continue'
    gh release view $tag *> $null
    $released = $LASTEXITCODE -eq 0
    $ErrorActionPreference = 'Stop'
    if ($released) { throw "$tag was already released - raise the version in Cargo.toml" }
    if (Invoke-Git $Folder @('ls-remote', '--tags', 'origin', "refs/tags/$tag")) { throw "the tag $tag is already there on GitHub - delete it, or raise the version in Cargo.toml" }
    # `sign` makes a new key if there is none, and no installed program would take a release signed with that.
    $keyFile = if ($env:TOOLBOX_RELEASE_KEY) { $env:TOOLBOX_RELEASE_KEY } else { Join-Path $env:USERPROFILE '.windows-toolbox\release-key' }
    if (-not (Test-Path -LiteralPath $keyFile)) { throw "the release key is missing: $keyFile - bring back your copy of it" }
    $public = & cargo @sign key
    if ($LASTEXITCODE -ne 0) { throw 'the release key could not be read' }
    if ("$public".Trim() -cne $manifest.update_key) { throw "the release key in $keyFile is not the one the programs accept (update_key in program.json)" }
}
$zip = Join-Path $work "$name.zip"
$key = $env:TOOLBOX_RELEASE_KEY
try {
    if ($Check) { $env:TOOLBOX_RELEASE_KEY = Join-Path $work 'key-of-this-check' }
    & cargo @sign pack $stage $zip
    if ($LASTEXITCODE -ne 0) { throw 'the zip could not be packed and signed' }
} finally {
    $env:TOOLBOX_RELEASE_KEY = $key
}
if ($Check) {
    Remove-Item (Join-Path $work 'key-of-this-check')
    Write-Host "The key named above was only for this rehearsal and is deleted again; your release key was not touched."
    Write-Host "Checked: $zip (not released)"
    return
}
gh release create $tag $zip "$zip.sig" --target $commit --title "$title $version" --notes-file $notes
if ($LASTEXITCODE -ne 0) { throw 'GitHub did not take the release' }
Remove-Item $work -Recurse -Force
Write-Host "Released: $title $tag"
