[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path $PSScriptRoot -Parent
$tools = Join-Path $repoRoot '.tools'
New-Item -ItemType Directory -Force -Path $tools | Out-Null
$installer = Join-Path $tools 'rustup-init.exe'
Invoke-WebRequest 'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-gnu/rustup-init.exe' -OutFile $installer
$env:CARGO_HOME = Join-Path $tools 'cargo'
$env:RUSTUP_HOME = Join-Path $tools 'rustup'
& $installer -y --no-modify-path --profile minimal --default-host x86_64-pc-windows-gnu --default-toolchain stable
if ($LASTEXITCODE) { throw 'Rust setup failed.' }
$archive = Join-Path $tools 'llvm-mingw.zip'
if (!(Test-Path -LiteralPath $archive)) {
    Invoke-WebRequest 'https://github.com/mstorsjo/llvm-mingw/releases/download/20260908/llvm-mingw-20260908-ucrt-x86_64.zip' -OutFile $archive
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '1BCF74D06B724AEECAA6412CA85F5B26FB1DA770E7CDCEFA9263C9C5C3AD34B6') { throw 'LLVM MinGW checksum did not match.' }
Expand-Archive -LiteralPath $archive -DestinationPath $tools -Force
New-Item -ItemType Directory -Force -Path (Join-Path $tools 'gnu-libs') | Out-Null
Copy-Item (Join-Path $tools 'llvm-mingw-20260908-ucrt-x86_64\x86_64-w64-mingw32\lib\libshlwapi.a') -Destination (Join-Path $tools 'gnu-libs')
. "$PSScriptRoot\Use-Rust.ps1"
rustup component add rustfmt clippy
if ($LASTEXITCODE) { throw 'Rust development component setup failed.' }
