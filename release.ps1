# Makes a release of the Toolbox on GitHub; "-Check" only rehearses it (nothing is uploaded, no release key). The rules
# stand once for all programs: sign\release.ps1. An installed Toolbox finds the release with "Update".
param([switch]$Check)
$ErrorActionPreference = 'Stop'
# Every Toolbox reads programs.json from GitHub ("Get programs"), signed. toolbox\tests\programs.json is the list this version is
# tested with; forgotten here, users would get the old list.
$lists = 'programs.json', 'toolbox\tests\programs.json' | ForEach-Object { [IO.File]::ReadAllText((Join-Path $PSScriptRoot $_)) -replace "`r", '' }
if ($lists[0] -cne $lists[1]) {
    $text = 'programs.json and toolbox\tests\programs.json differ - copy the NEWER one over the other; if programs.json changed, sign it: cargo run --release -p sign -- file programs.json'
    if ($Check) { Write-Warning "A real release would stop here: $text" } else { throw $text }
}
& (Join-Path $PSScriptRoot 'sign\release.ps1') -Folder $PSScriptRoot -Check:$Check
