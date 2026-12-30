# Prints what CHANGELOG.md says about the version in Cargo.toml: the text of its release.
# With a tag such as v0.1.0, also checks that it's the same version.
param([string] $Tag)
$ErrorActionPreference = 'Stop'

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
if ($Tag -and $Tag -ne "v$version") { throw "The tag is $Tag, but Cargo.toml says $version." }

$changelog = (Get-Content CHANGELOG.md -Raw) -replace "`r", ''
$notes = [regex]::Match($changelog, "(?ms)^## $([regex]::Escape($version))\b[^\n]*\n(.*?)(?=^## |\z)").Groups[1].Value.Trim()
if (-not $notes) { throw "CHANGELOG.md says nothing about $version." }
$notes
