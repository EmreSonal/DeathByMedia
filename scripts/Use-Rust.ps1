$repoRoot = Split-Path $PSScriptRoot -Parent
$localCargo = Join-Path $repoRoot '.tools\cargo\bin\cargo.exe'
if (Test-Path -LiteralPath $localCargo) {
    $env:CARGO_HOME = Join-Path $repoRoot '.tools\cargo'
    $env:RUSTUP_HOME = Join-Path $repoRoot '.tools\rustup'
    $env:PATH = (Split-Path $localCargo) + [IO.Path]::PathSeparator + $env:PATH
}
if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Rust is missing. Install Rust, or run scripts\Setup-Rust.ps1 for a project-local toolchain.'
}
$sysroot = & rustc --print sysroot
if ($LASTEXITCODE) { throw 'Could not locate the Rust toolchain.' }
$gnuTools = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained'
if (Test-Path -LiteralPath $gnuTools) { $env:PATH = $gnuTools + [IO.Path]::PathSeparator + $env:PATH }
$llvmTools = Join-Path $repoRoot '.tools\llvm-mingw-20260908-ucrt-x86_64\bin'
if (Test-Path -LiteralPath $llvmTools) { $env:PATH = $llvmTools + [IO.Path]::PathSeparator + $env:PATH }
