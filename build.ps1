# Builds the Toolbox in release mode and installs it into dist\ – that folder is the installed program:
# dist\Toolbox.exe, dist\program.json, and dist\data\ with your settings (never touched by a build).
# Works while the Toolbox is running: the running exe is put aside (see below) and the new one starts next time.
#
# Requirement: Rust (https://rustup.rs). Nothing pops up; the first build takes a few minutes.
#
# .\build.ps1 -Next builds the developer's preview into dist-next\ instead: a second Toolbox that runs next to the one
# in daily use (DESIGN.md 13). At its first build it gets that one's look and list of programs.
#
# .\build.ps1 -ForRelease is for release.ps1: if the exe holds the path of your user folder, and so your Windows name,
# the script stops with an error before it installs anything. Without the switch that is only a warning. -Into <folder>
# installs there instead of into dist\.
param([switch]$Next, [switch]$ForRelease, [string]$Into)
$ErrorActionPreference = 'Stop'
# Run from the script's folder, wherever it was started from. $PSScriptRoot is empty when the lines are pasted
# instead of run as a file – then the current folder is used.
if ($PSScriptRoot) { Set-Location $PSScriptRoot }

$dist = if ($Into) { $Into } elseif ($Next) { 'dist-next' } else { 'dist' }
$channel = $env:TOOLBOX_CHANNEL
$env:TOOLBOX_CHANNEL = if ($Next) { 'next' } else { $null } # compiled into the exe (toolbox\src\main.rs)
# The exe names the source file of every possible panic, and the libraries lie in the user folder (.cargo\registry): the
# compiler writes ~ instead, or everybody who gets the exe could read your Windows name in it. Passed with --config, never
# with the variable RUSTFLAGS: --config adds to .cargo\config.toml, RUSTFLAGS would replace it, and crt-static with it.
# The single quotes make it a TOML text in which a backslash is just a backslash.
$remap = @()
if ("$env:USERPROFILE".Contains("'")) {
    Write-Warning "The path of your user folder has a ' in it, so it cannot be taken out of the exe. The build goes on without that."
} elseif ($env:USERPROFILE) {
    $remap = @('--config', "target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=$($env:USERPROFILE)=~']")
}
cargo build --release -p toolbox @remap
$env:TOOLBOX_CHANNEL = $channel
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE } # stop here, so that no old exe is installed after a failed build

# Where cargo builds: target\ in this repo, or the shared build folder of a .cargo\config.toml further up.
$target = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).target_directory
$release = Join-Path $target 'release'

# Searches a file for the path of the user folder without the drive (Users\<name>), as UTF-8 and as UTF-16, upper and
# lower case alike. Returns the message about a hit, or nothing.
function Find-UserFolder($file) {
    if (-not $env:USERPROFILE) { return }
    $folder = (Split-Path $env:USERPROFILE -NoQualifier).Trim('\')
    # \, / and the doubled \\ of a quoted path; then the rest of the path, to show where it comes from.
    $pattern = (($folder -split '\\' | ForEach-Object { [regex]::Escape($_) }) -join '[\\/]+') + '[^\x00-\x1f"<>|:*?\ufffd]{0,80}'
    $bytes = [IO.File]::ReadAllBytes($file)
    $texts = @(
        [Text.Encoding]::UTF8.GetString($bytes)
        [Text.Encoding]::Unicode.GetString($bytes)
        # A UTF-16 text may also begin at an odd place.
        if ($bytes.Length -gt 1) { [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1) }
    )
    $hits = @($texts | ForEach-Object { [regex]::Matches($_, $pattern, 'IgnoreCase, CultureInvariant') } | ForEach-Object { $_.Value })
    if ($hits.Count -eq 0) { return }
    $examples = ($hits | Select-Object -Unique -First 3 | ForEach-Object { "  $_" }) -join "`n"
    "$file holds the path of your user folder, and so your Windows name ($($hits.Count) times), for example:`n$examples`n" +
    "Known cause: this clone lies below your user folder. The path of its own dist folder is compiled into the exe " +
    "(TOOLBOX_DIST in kit\src\build.rs), and --remap-path-prefix does not reach it. " +
    "Way out: make the release from a clone outside the user folder."
}
$found = Find-UserFolder (Join-Path $release 'toolbox.exe')
if ($found -and $ForRelease) { throw $found }
if ($found) { Write-Warning $found }

New-Item -ItemType Directory -Force $dist | Out-Null # only ever created, never deleted: dist\data\ is yours

# Windows locks a running exe: it cannot be overwritten or deleted, but it can be renamed. So the old one becomes
# "Toolbox.<time>.old.exe" – it keeps running – and the new one takes its place. Old .old.exe files are removed as
# soon as they no longer run (those still running stay).
Get-ChildItem $dist\*.old.exe -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue
}
function Install-Exe($from, $to) {
    $installed = Join-Path $dist $to
    if (Test-Path $installed) {
        try {
            Copy-Item $from $installed -Force # the usual case: the program is not running
            return
        } catch {
            $old = [IO.Path]::GetFileNameWithoutExtension($to) + '.' + (Get-Date -Format 'HHmmss') + '.old.exe'
            Rename-Item $installed $old # it is running: put it aside
            Write-Host "$to is running - the running version is now called $old, the new one starts next time."
        }
    }
    Copy-Item $from $installed -Force
}
Install-Exe (Join-Path $release 'toolbox.exe') 'Toolbox.exe'
# What the Toolbox says about itself; written by its build script from toolbox\Cargo.toml.
Copy-Item (Join-Path $release 'toolbox.program.json') "$dist\program.json" -Force
# The preview's first settings: the same look and list – dist-next\ lies next to dist\, so the relative folders fit.
# "Restart after a crash" stays with the Toolbox in daily use, or both would start a crashed program.
$own = "$dist\data\settings.json"
if ($Next -and (Test-Path 'dist\data\settings.json') -and -not (Test-Path $own)) {
    $settings = Get-Content 'dist\data\settings.json' -Raw -Encoding utf8 | ConvertFrom-Json
    $settings.restart_after_crash = @()
    New-Item -ItemType Directory -Force "$dist\data" | Out-Null
    [IO.File]::WriteAllText((Join-Path (Get-Location) $own), ($settings | ConvertTo-Json -Depth 20))
}
Write-Host "Done: $dist\Toolbox.exe"
