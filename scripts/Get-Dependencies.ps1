[CmdletBinding()]
param([switch]$IncludeInstaller)
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path $PSScriptRoot -Parent
$downloadRoot = Join-Path $repoRoot '.tools\downloads'
$mediaRoot = Join-Path $repoRoot 'tools\media'
New-Item -ItemType Directory -Force -Path $downloadRoot,$mediaRoot | Out-Null

function Receive-File([string]$Url, [string]$Destination) {
    if (!(Test-Path -LiteralPath $Destination)) {
        Write-Host "Downloading $Url"
        Invoke-WebRequest -Uri $Url -OutFile ($Destination + '.partial')
        Move-Item -LiteralPath ($Destination + '.partial') -Destination $Destination
    }
}

$ffmpegVersion = '9.0.1'
$ffmpegUrl = "https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-$ffmpegVersion-essentials_build.zip"
$ffmpegZip = Join-Path $downloadRoot "ffmpeg-$ffmpegVersion.zip"
if (!(Test-Path (Join-Path $mediaRoot 'ffmpeg.exe'))) {
    Receive-File $ffmpegUrl $ffmpegZip
    $checksumFile = $ffmpegZip + '.sha256'
    Receive-File ($ffmpegUrl + '.sha256') $checksumFile
    $expected = ((Get-Content -Raw $checksumFile).Trim() -split '\s+')[0]
    if ((Get-FileHash $ffmpegZip -Algorithm SHA256).Hash -ne $expected) { throw 'FFmpeg download checksum did not match.' }
    $extracted = Join-Path $downloadRoot "ffmpeg-$ffmpegVersion"
    Expand-Archive -LiteralPath $ffmpegZip -DestinationPath $extracted -Force
    $ffRoot = (Get-ChildItem $extracted -Directory | Select-Object -First 1).FullName
    Copy-Item -LiteralPath (Join-Path $ffRoot 'bin\ffmpeg.exe'),(Join-Path $ffRoot 'bin\ffprobe.exe') -Destination $mediaRoot
    Copy-Item -LiteralPath (Join-Path $ffRoot 'LICENSE') -Destination (Join-Path $mediaRoot 'FFmpeg-LICENSE.txt')
    if (Test-Path (Join-Path $ffRoot 'README.txt')) { Copy-Item (Join-Path $ffRoot 'README.txt') (Join-Path $mediaRoot 'FFmpeg-README.txt') }
}
$dlpVersion = '2026.08.19'
$dlpBase = "https://github.com/yt-dlp/yt-dlp/releases/download/$dlpVersion"
$dlpPath = Join-Path $mediaRoot 'yt-dlp.exe'
Receive-File "$dlpBase/yt-dlp.exe" $dlpPath
$dlpSums = Join-Path $downloadRoot "yt-dlp-$dlpVersion-SHA2-256SUMS"
Receive-File "$dlpBase/SHA2-256SUMS" $dlpSums
$dlpExpected = ((Get-Content $dlpSums | Where-Object { $_ -match '\s+yt-dlp.exe$' }) -split '\s+')[0]
if ((Get-FileHash $dlpPath -Algorithm SHA256).Hash -ne $dlpExpected) { throw 'yt-dlp download checksum did not match.' }
Receive-File "https://raw.githubusercontent.com/yt-dlp/yt-dlp/$dlpVersion/LICENSE" (Join-Path $mediaRoot 'yt-dlp-LICENSE.txt')
$denoVersion = '2.9.6'
$denoUrl = "https://github.com/denoland/deno/releases/download/v$denoVersion/deno-x86_64-pc-windows-msvc.zip"
$denoZip = Join-Path $downloadRoot "deno-$denoVersion.zip"
if (!(Test-Path (Join-Path $mediaRoot 'deno.exe'))) {
    Receive-File $denoUrl $denoZip
    if ((Get-FileHash $denoZip -Algorithm SHA256).Hash -ne '15e5300b0ba3c3695a7621d90160a746ec9e710228cee639afa9d580f6e3cd11') { throw 'Deno download checksum did not match.' }
    Expand-Archive -LiteralPath $denoZip -DestinationPath $mediaRoot -Force
}
Receive-File "https://raw.githubusercontent.com/denoland/deno/v$denoVersion/LICENSE.md" (Join-Path $mediaRoot 'Deno-LICENSE.txt')
@{
    ffmpeg = @{ version = $ffmpegVersion; url = $ffmpegUrl; sha256 = (Get-FileHash (Join-Path $mediaRoot 'ffmpeg.exe')).Hash }
    ffprobe = @{ sha256 = (Get-FileHash (Join-Path $mediaRoot 'ffprobe.exe')).Hash }
    ytdlp = @{ version = $dlpVersion; url = "$dlpBase/yt-dlp.exe"; sha256 = (Get-FileHash $dlpPath).Hash }
    deno = @{ version = $denoVersion; url = $denoUrl; sha256 = (Get-FileHash (Join-Path $mediaRoot 'deno.exe')).Hash }
} | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $mediaRoot 'versions.json')

if ($IncludeInstaller) {
    $innoPath = Join-Path $repoRoot '.tools\inno\ISCC.exe'
    if (!(Test-Path $innoPath)) {
        $innoSetup = Join-Path $downloadRoot 'innosetup-7.1.0-x64.exe'
        Receive-File 'https://github.com/jrsoftware/issrc/releases/download/is-7_1_0/innosetup-7.1.0-x64.exe' $innoSetup
        $signature = Get-AuthenticodeSignature $innoSetup
        if ($signature.Status -ne 'Valid') { throw "Inno Setup signature could not be verified: $($signature.Status)" }
        $innoDir = Join-Path $repoRoot '.tools\inno'
        $install = Start-Process -FilePath $innoSetup -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=`"$innoDir`"") -WindowStyle Hidden -Wait -PassThru
        if ($install.ExitCode -ne 0) { throw "Inno Setup installation failed: $($install.ExitCode)" }
    }
}
Write-Host 'Dependencies ready.'
