[CmdletBinding()]
param([switch]$SkipDependencies, [switch]$SkipTests, [switch]$SkipInstaller)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\Use-Rust.ps1"
Push-Location $repoRoot
try {
    if (!$SkipDependencies) { & "$PSScriptRoot\Get-Dependencies.ps1" -IncludeInstaller:(!$SkipInstaller) }
    foreach ($name in @('ffmpeg.exe','ffprobe.exe','yt-dlp.exe','deno.exe')) {
        if (!(Test-Path -LiteralPath "tools\media\$name")) { throw "Missing $name. Run scripts\Get-Dependencies.ps1 first." }
    }
    if (!$SkipTests) {
        $env:DEATHBYMEDIA_TEST_TOOLS = Join-Path $repoRoot 'tools\media'
        cargo test --locked
        if ($LASTEXITCODE) { throw 'Rust regression tests failed.' }
    }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Rust build failed.' }
    $publish = Join-Path $repoRoot 'artifacts\publish\win-x64'
    $resolvedPublish = [IO.Path]::GetFullPath($publish)
    $expectedPublish = [IO.Path]::GetFullPath((Join-Path $repoRoot 'artifacts\publish\win-x64'))
    if ($resolvedPublish -ne $expectedPublish -or !$resolvedPublish.StartsWith([IO.Path]::GetFullPath($repoRoot) + [IO.Path]::DirectorySeparatorChar)) { throw 'Unsafe publish directory.' }
    if (Test-Path -LiteralPath $resolvedPublish) { Remove-Item -LiteralPath $resolvedPublish -Recurse -Force }
    New-Item -ItemType Directory -Force -Path "$publish\Tools" | Out-Null
    Copy-Item target\release\DeathByMedia.exe,LICENSE,THIRD-PARTY-NOTICES.md -Destination $publish
    Copy-Item tools\media\* -Destination "$publish\Tools"
    $hostTriple = ((rustc -vV | Select-String '^host:').Line -split '\s+')[1]
    cargo metadata --locked --offline --filter-platform $hostTriple --format-version 1 | Set-Content artifacts\cargo-metadata.json -Encoding utf8
    if ($LASTEXITCODE) { throw 'Dependency metadata generation failed.' }
    $metadata = Get-Content artifacts\cargo-metadata.json -Raw | ConvertFrom-Json
    $licenseFile = Join-Path $publish 'RUST-DEPENDENCY-LICENSES.txt'
    foreach ($package in $metadata.packages | Sort-Object name,version) {
        "$($package.name) $($package.version) [$($package.license)]" | Add-Content $licenseFile -Encoding utf8
        $directory = Split-Path $package.manifest_path -Parent
        foreach ($license in Get-ChildItem -LiteralPath $directory -File | Where-Object Name -Match '^(LICENSE|COPYING|NOTICE)') {
            Get-Content -LiteralPath $license.FullName -Raw | Add-Content $licenseFile -Encoding utf8
        }
    }
    New-Item -ItemType Directory -Force -Path outputs | Out-Null
    if (!$SkipInstaller) {
        $compiler = Join-Path $repoRoot '.tools\inno\ISCC.exe'
        if (!(Test-Path -LiteralPath $compiler)) { throw 'Run scripts\Get-Dependencies.ps1 -IncludeInstaller first.' }
        & $compiler /Q "/DPublishDir=$publish" "/DOutputDir=$repoRoot\outputs" installer\DeathByMedia.iss
        if ($LASTEXITCODE) { throw 'Installer compilation failed.' }
        $installer = Join-Path $repoRoot 'outputs\DeathByMedia-Setup-1.0.0-win-x64.exe'
        "$((Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant())  $([IO.Path]::GetFileName($installer))" | Set-Content outputs\SHA256SUMS.txt -Encoding ascii
    }
    Write-Host "Rust app: $publish\DeathByMedia.exe"
}
finally { Pop-Location }
