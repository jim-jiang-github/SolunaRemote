param(
    [ValidateSet('msvc', 'gnu')]
    [string]$Target = 'msvc',
    [string]$MsysRoot = 'C:\msys64'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$portable = Join-Path $root 'native\.tools\strawberry-perl'

function Test-CompatiblePerl([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $platform = & $Path -e 'print $^O'
    if ($LASTEXITCODE -ne 0) { return $false }
    if ($Target -eq 'gnu') { return ("$platform" -in @('cygwin', 'msys')) }
    return ("$platform" -eq 'MSWin32')
}

if ($env:OPENSSL_SRC_PERL) {
    if (-not (Test-CompatiblePerl $env:OPENSSL_SRC_PERL)) {
        throw "OPENSSL_SRC_PERL is incompatible with the $Target target. GNU requires MSYS/Cygwin Perl; MSVC requires Windows-native Perl."
    }
    return $env:OPENSSL_SRC_PERL
}

if ($Target -eq 'gnu') {
    $perl = Join-Path $MsysRoot 'usr\bin\perl.exe'
    if (-not (Test-CompatiblePerl $perl)) {
        throw 'GNU OpenSSL requires MSYS2 Perl. Install it with: pacman -S --needed perl make'
    }
    return $perl
}

$candidates = @(
    (Join-Path $portable 'perl\bin\perl.exe'),
    'C:\Strawberry\perl\bin\perl.exe'
)
$candidates += @(Get-Command perl.exe -All -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
foreach ($candidate in $candidates) {
    if (Test-CompatiblePerl $candidate) { return $candidate }
}

$tools = Join-Path $root 'native\.tools'
$archive = Join-Path $tools 'strawberry-perl-5.42.3.1-64bit-portable.zip'
$url = 'https://github.com/StrawberryPerl/Perl-Dist-Strawberry/releases/download/SP_54231_64bit/strawberry-perl-5.42.3.1-64bit-portable.zip'
$sha256 = '6a081a811781c30aca51dbc036afd93092af91e3297901f02c17043795a10690'
New-Item -ItemType Directory -Path $tools -Force | Out-Null
Write-Host 'Windows-native Perl not found. Preparing portable Strawberry Perl in native\.tools (no administrator rights required)...'
if (-not (Test-Path -LiteralPath $archive -PathType Leaf)) {
    $download = "$archive.download"
    Invoke-WebRequest -Uri $url -OutFile $download -UseBasicParsing
    if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ne $sha256) {
        Remove-Item -LiteralPath $download
        throw 'Portable Strawberry Perl download failed SHA256 verification.'
    }
    Move-Item -LiteralPath $download -Destination $archive
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $sha256) {
    throw "Portable Strawberry Perl archive failed SHA256 verification. Remove the invalid archive and retry: $archive"
}
New-Item -ItemType Directory -Path $portable -Force | Out-Null
& tar.exe -xf $archive -C $portable
if ($LASTEXITCODE -ne 0) { throw 'Portable Strawberry Perl extraction failed.' }
$perl = Join-Path $portable 'perl\bin\perl.exe'
if (-not (Test-CompatiblePerl $perl)) {
    throw "Portable Strawberry Perl is not usable: $perl"
}
return $perl
