param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('dev', 'build')]
    [string]$Mode
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
if ($Mode -eq 'build') {
    & (Join-Path $PSScriptRoot 'build-installer.ps1')
    exit 0
}
if ($env:OS -eq 'Windows_NT') {
    $env:OPENSSL_SRC_PERL = & (Join-Path $PSScriptRoot 'prepare-perl.ps1')
    $opensslRoot = Join-Path $root 'native\build\vcpkg_installed\x64-windows-release'
    if (-not (Test-Path -LiteralPath (Join-Path $opensslRoot 'include\openssl\ssl.h'))) {
        throw 'The native build must install the OpenSSL headers before building the Rust app.'
    }
    $env:OPENSSL_DIR = $opensslRoot
}
& (Join-Path $PSScriptRoot 'prepare-tauri.ps1')
Push-Location (Join-Path $root 'src-tauri')
try {
    npx.cmd --no-install tauri dev
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}
