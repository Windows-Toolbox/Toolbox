# Makes a release of the Toolbox on GitHub; "-Check" only rehearses it (nothing is uploaded, no release key). The rules
# stand once for all programs: sign\release.ps1. An installed Toolbox finds the release with "Update".
param([switch]$Check)
$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'sign\release.ps1') -Folder $PSScriptRoot -Check:$Check
