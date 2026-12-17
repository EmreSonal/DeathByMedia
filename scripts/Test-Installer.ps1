[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path $PSScriptRoot -Parent
$testRoot = Join-Path $repoRoot 'work\installer-upgrade'
$originalDir = Join-Path $testRoot 'original-app'
$legacyRustDir = Join-Path $testRoot 'legacy-rust-app'
$originalId = 'E8C8A5B2-983F-4467-8D43-0FA51063C704'
$legacyId = '1B40A5A7-0560-4EBD-8D93-93775903A34E'
$originalKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{$originalId}_is1"
$legacyKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{$legacyId}_is1"
$installer = Join-Path $testRoot 'upgrade-setup.exe'
$oldInstallers = @(
    (Join-Path $testRoot 'csharp-setup.exe'),
    (Join-Path $testRoot 'legacy-rust-setup.exe')
)
$links = foreach ($folder in @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('DesktopDirectory'))) {
    foreach ($name in @('Death By Media Upgrade Test', 'Death By Media Upgrade Test (Rust)')) { Join-Path $folder "$name.lnk" }
}
foreach ($path in @($originalKey, $legacyKey) + $links) {
    if (Test-Path -LiteralPath $path) { throw "An existing installation or shortcut prevents an isolated test: $path" }
}
# Compile unchanged installation logic under isolated IDs/names. Never touch real registrations.
New-Item -ItemType Directory -Force -Path $testRoot | Out-Null
$csharpRoot = Join-Path (Split-Path $repoRoot -Parent) 'DeathByMedia'
$csharpSource = Get-Content "$csharpRoot\installer\DeathByMedia.iss" -Raw
$upgradeSource = Get-Content "$repoRoot\installer\DeathByMedia.iss" -Raw
$fixtures = @(
    @{ Name = 'csharp'; Source = $csharpSource; Publish = "$csharpRoot\artifacts\publish\win-x64"; Icon = "$csharpRoot\native\DeathByMedia.App\Assets\app.ico" },
    @{ Name = 'legacy-rust'; Source = $csharpSource.Replace('A5442488-25B2-4B10-BD63-9EA1C8F27142', '32A73979-5B4F-4E22-98AC-67F715B79453').Replace('Death By Media', 'Death By Media (Rust)').Replace('2.0.0', '3.0.0'); Publish = "$repoRoot\artifacts\publish\win-x64"; Icon = "$csharpRoot\native\DeathByMedia.App\Assets\app.ico" },
    @{ Name = 'upgrade'; Source = $upgradeSource; Publish = "$repoRoot\artifacts\publish\win-x64"; Icon = "$repoRoot\assets\app.ico" }
)
foreach ($fixture in $fixtures) {
    $source = $fixture.Source.Replace('A5442488-25B2-4B10-BD63-9EA1C8F27142', $originalId).Replace('32A73979-5B4F-4E22-98AC-67F715B79453', $legacyId).Replace('Death By Media', 'Death By Media Upgrade Test')
    $source = $source -replace '(?m)^OutputBaseFilename=.*', "OutputBaseFilename=$($fixture.Name)-setup"
    $source = $source -replace '(?m)^SetupIconFile=.*', "SetupIconFile=$($fixture.Icon)"
    $source = $source -replace '(?m)^Compression=.*', 'Compression=none'
    $path = Join-Path $testRoot "$($fixture.Name).iss"
    Set-Content -LiteralPath $path -Value $source -Encoding utf8
    & "$repoRoot\.tools\inno\ISCC.exe" /Q "/DPublishDir=$($fixture.Publish)" "/DOutputDir=$testRoot" $path
    if ($LASTEXITCODE) { throw 'Test fixture compilation failed.' }
}
function Run-Setup($Path, $Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    if (!$process.WaitForExit(180000)) { throw "Installer timed out: $Path" }
    if ($process.ExitCode -ne 0) { throw "Installer exited with $($process.ExitCode): $Path" }
}
$flags = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/TASKS=desktopicon')
$oldDataDir = $env:DEATHBYMEDIA_DATA_DIR
try {
    Run-Setup $oldInstallers[0] ($flags + @("/DIR=`"$originalDir`"", "/LOG=`"$testRoot\old-csharp.log`""))
    Run-Setup $oldInstallers[1] ($flags + @("/DIR=`"$legacyRustDir`"", "/LOG=`"$testRoot\old-rust.log`""))
    foreach ($path in @($originalKey, $legacyKey) + $links) {
        if (!(Test-Path -LiteralPath $path)) { throw "Previous installer fixture missing: $path" }
    }
    foreach ($dir in @($originalDir, $legacyRustDir)) {
        New-Item -ItemType Directory -Force -Path "$dir\portable-data" | Out-Null
        Set-Content -LiteralPath "$dir\portable-data\keep.txt" -Value 'saved data'
    }
    Run-Setup $installer ($flags + @("/LOG=`"$testRoot\upgrade.log`""))
    if (Test-Path -LiteralPath $legacyKey) { throw 'Separate Rust uninstall registration survived.' }
    $registration = Get-ItemProperty -LiteralPath $originalKey
    if (!$registration.DisplayName.StartsWith('Death By Media Upgrade Test') -or $registration.DisplayName.Contains('(Rust)') -or $registration.DisplayVersion -ne '3.0.0' -or $registration.InstallLocation.TrimEnd('\') -ne $originalDir) { throw 'Upgrade identity or previous installation directory was not retained.' }
    if ((Get-FileHash "$originalDir\DeathByMedia.exe").Hash -ne (Get-FileHash "$repoRoot\artifacts\publish\win-x64\DeathByMedia.exe").Hash) { throw 'Installed Rust executable differs from release.' }
    foreach ($path in @("$legacyRustDir\DeathByMedia.exe", "$originalDir\coreclr.dll", "$originalDir\Microsoft.UI.Xaml.dll", "$originalDir\DeathByMedia.Core.dll")) {
        if (Test-Path -LiteralPath $path) { throw "Old application payload survived: $path" }
    }
    foreach ($path in $links) {
        if ($path -like '*(Rust)*') {
            if (Test-Path -LiteralPath $path) { throw "Old Rust shortcut survived: $path" }
        } elseif (!(Test-Path -LiteralPath $path)) { throw "Replacement shortcut missing: $path" }
    }
    Run-Setup $installer ($flags + @("/LOG=`"$testRoot\repeat-upgrade.log`""))
    $env:DEATHBYMEDIA_DATA_DIR = Join-Path $testRoot 'smoke-data'
    Run-Setup "$originalDir\DeathByMedia.exe" @('--smoke-test')
    if (!(Test-Path "$env:DEATHBYMEDIA_DATA_DIR\gui-smoke.txt")) { throw 'Installed application failed desktop smoke check.' }
    Write-Host 'PASS: C# and earlier Rust replaced; original directory/identity retained; old runtimes and shortcuts removed; repeated upgrade and installed app startup.'
}
finally {
    $env:DEATHBYMEDIA_DATA_DIR = $oldDataDir
    foreach ($key in @($originalKey, $legacyKey)) {
        if (Test-Path -LiteralPath $key) {
            $registration = Get-ItemProperty -LiteralPath $key
            $installedDir = [IO.Path]::GetFullPath($registration.InstallLocation)
            if (!$installedDir.StartsWith([IO.Path]::GetFullPath($testRoot) + [IO.Path]::DirectorySeparatorChar)) { throw 'Refusing to uninstall outside the test directory.' }
            Run-Setup $registration.UninstallString.Trim('"') @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART')
            if (Test-Path -LiteralPath $key) { throw 'Test uninstall registration survived.' }
        }
    }
}
foreach ($dir in @($originalDir, $legacyRustDir)) {
    if ((Get-Content -LiteralPath "$dir\portable-data\keep.txt") -ne 'saved data') { throw 'Upgrade/uninstall removed saved data.' }
}
foreach ($path in $links) {
    if (Test-Path -LiteralPath $path) { throw "Test uninstall left a shortcut: $path" }
}
Write-Host "PASS: uninstall removes app registration/shortcuts and preserves saved data. Logs: $testRoot"
