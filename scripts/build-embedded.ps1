param(
    [Parameter(Mandatory = $true)][string]$OutputDirectory,
    [string]$MsysRoot = 'C:\msys64'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$output = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $output) {
    throw "Output directory already exists: $output"
}
$ucrt = Join-Path $MsysRoot 'ucrt64'
$bin = Join-Path $ucrt 'bin'
Write-Host '[1/7] Checking MSYS2 Perl and build tools...'
$env:OPENSSL_SRC_PERL = & (Join-Path $PSScriptRoot 'prepare-perl.ps1') -Target gnu -MsysRoot $MsysRoot
Write-Host "Perl: $env:OPENSSL_SRC_PERL"
foreach ($tool in @('gcc.exe', 'g++.exe', 'ar.exe', 'cmake.exe', 'ninja.exe', 'pkg-config.exe', 'objdump.exe')) {
    if (-not (Test-Path -LiteralPath (Join-Path $bin $tool) -PathType Leaf)) {
        throw "Missing MSYS2 UCRT64 tool: $tool"
    }
}
if (-not (Test-Path -LiteralPath (Join-Path $MsysRoot 'usr\bin\make.exe') -PathType Leaf)) {
    throw 'Missing MSYS2 make. Install it with: pacman -S --needed make'
}
$env:PATH = "$bin;$(Join-Path $MsysRoot 'usr\bin');$env:PATH"
$env:OPENSSL_DIR = $ucrt
$env:OPENSSL_LIB_DIR = Join-Path $ucrt 'lib'
$env:OPENSSL_INCLUDE_DIR = Join-Path $ucrt 'include'
$env:CC_x86_64_pc_windows_gnu = 'gcc'
$env:AR_x86_64_pc_windows_gnu = 'ar'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $bin 'g++.exe'
if (Test-Path Env:\GIT_EXEC_PATH) { Remove-Item Env:\GIT_EXEC_PATH }

$sunshine = Join-Path $root 'submodules\Sunshine'
foreach ($name in @('sunshine-user-data.patch', 'sunshine-session-status.patch')) {
    $patch = Join-Path $PSScriptRoot "patches\$name"
    & git -C $sunshine apply --ignore-space-change --reverse --check --quiet $patch
    if ($LASTEXITCODE -ne 0) {
        & git -C $sunshine apply --ignore-space-change --check $patch
        if ($LASTEXITCODE -ne 0) { throw "Cannot safely apply embedded Sunshine patch: $name" }
        & git -C $sunshine apply --ignore-space-change $patch
        if ($LASTEXITCODE -ne 0) { throw "Applying embedded Sunshine patch failed: $name" }
    }
}
$sunshineBuild = Join-Path $sunshine 'cmake-build-ucrt64-submodules'
$nativeBuild = Join-Path $root 'native\build-embedded-ucrt64'
$step = Join-Path $PSScriptRoot 'invoke-build-step.ps1'
$cmake = Join-Path $bin 'cmake.exe'
& $step -Title '[2/7] Configuring Sunshine and preparing dependencies' -FilePath $cmake -ArgumentList @(
    '-S', $sunshine, '-B', $sunshineBuild, '-G', 'Ninja', '-DCMAKE_BUILD_TYPE=Release',
    "-DCMAKE_C_COMPILER=$(Join-Path $bin 'gcc.exe')", "-DCMAKE_CXX_COMPILER=$(Join-Path $bin 'g++.exe')",
    '-DSUNSHINE_BUILD_EMBEDDED=ON', '-DSUNSHINE_ENABLE_TRAY=OFF',
    '-DBUILD_DOCS=OFF', '-DBUILD_TESTS=OFF', '-DDOTNET_EXECUTABLE=')
& $step -Title '[3/7] Compiling Sunshine host engine' -FilePath $cmake -ArgumentList @(
    '--build', $sunshineBuild, '--target', 'sunshine_embedded', '--parallel', '4')

$ffmpegPackages = @(Get-ChildItem -LiteralPath (Join-Path $sunshineBuild '_deps') -Directory -Filter 'ffmpeg-*' |
    Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'ffmpeg\lib\pkgconfig\libavcodec.pc') })
if ($ffmpegPackages.Count -ne 1) {
    throw 'Expected exactly one Sunshine FFmpeg dependency in the build directory.'
}
$ffmpegRoot = Join-Path $ffmpegPackages[0].FullName 'ffmpeg'
$env:PKG_CONFIG_PATH = Join-Path $ffmpegRoot 'lib\pkgconfig'
$nativeArguments = @('-S', (Join-Path $root 'native'), '-B', $nativeBuild, '-G', 'Ninja',
    '-DCMAKE_BUILD_TYPE=Release', '-DSOLUNA_BUILD_EMBEDDED=ON',
    "-DCMAKE_C_COMPILER=$(Join-Path $bin 'gcc.exe')", "-DCMAKE_CXX_COMPILER=$(Join-Path $bin 'g++.exe')")
$existingMoonlight = Join-Path $root 'native\build\_deps\moonlight-src'
if (Test-Path -LiteralPath (Join-Path $existingMoonlight '.git')) {
    $revision = & git -C $existingMoonlight rev-parse HEAD
    if ($LASTEXITCODE -eq 0 -and $revision -eq 'd5b38a3ac63927a11bebd8337df024f11eba34d5') {
        $nativeArguments += "-DFETCHCONTENT_SOURCE_DIR_MOONLIGHT=$existingMoonlight"
    }
}
& $step -Title '[4/7] Configuring native streaming client' -FilePath $cmake -ArgumentList $nativeArguments
& $step -Title '[5/7] Compiling native streaming client' -FilePath $cmake -ArgumentList @(
    '--build', $nativeBuild, '--target', 'soluna-stream', '--parallel', '4')

& (Join-Path $PSScriptRoot 'prepare-tauri.ps1')
if (-not $env:MAKEFLAGS) { $env:MAKEFLAGS = '-j4' }
& $step -Title '[6/7] Compiling Rust application and static OpenSSL (first build can be slow)' `
    -FilePath (Get-Command cargo.exe -ErrorAction Stop).Source -ArgumentList @(
    '+stable-x86_64-pc-windows-gnu', 'build', '--release', '--locked',
    '--manifest-path', (Join-Path $root 'src-tauri\Cargo.toml'),
    '--target', 'x86_64-pc-windows-gnu', '--features', 'embedded-sunshine')

Write-Host "`n[7/7] Packaging application, engine DLLs, assets and runtime dependencies..."
$release = Join-Path $root 'src-tauri\target\x86_64-pc-windows-gnu\release'
New-Item -ItemType Directory -Path $output | Out-Null
$exe = Join-Path $output 'solunaremote.exe'
Copy-Item -LiteralPath (Join-Path $release 'solunaremote.exe') -Destination $exe
$hostDll = Join-Path $output 'soluna-host.dll'
$streamDll = Join-Path $output 'soluna-stream.dll'
Copy-Item -LiteralPath (Join-Path $sunshineBuild 'soluna-host.dll') -Destination $hostDll
Copy-Item -LiteralPath (Join-Path $nativeBuild 'soluna-stream.dll') -Destination $streamDll
$hostDirectory = Join-Path $output 'resources\host'
$hostAssets = Join-Path $hostDirectory 'assets'
New-Item -ItemType Directory -Path $hostAssets -Force | Out-Null
$sourceAssets = Join-Path $sunshineBuild 'assets'
Copy-Item -LiteralPath (Join-Path $sourceAssets 'shaders') -Destination $hostAssets -Recurse
foreach ($image in @('box.png', 'desktop.png')) {
    Copy-Item -LiteralPath (Join-Path $sourceAssets $image) -Destination $hostAssets
}
$licenseDirectory = Join-Path $output 'licenses'
New-Item -ItemType Directory -Path $licenseDirectory | Out-Null
Copy-Item -LiteralPath (Join-Path $sunshine 'LICENSE') -Destination (Join-Path $licenseDirectory 'Sunshine-LICENSE')
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $output
Copy-Item -LiteralPath (Join-Path $root 'host\THIRD-PARTY-NOTICES.txt') -Destination $licenseDirectory
Copy-Item -LiteralPath (Join-Path $ffmpegRoot 'share') -Destination (Join-Path $licenseDirectory 'ffmpeg-share') -Recurse

$pending = [Collections.Generic.Queue[string]]::new()
$pending.Enqueue($exe)
$pending.Enqueue($hostDll)
$pending.Enqueue($streamDll)
$seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
while ($pending.Count -gt 0) {
    $binary = $pending.Dequeue()
    Write-Host "Checking runtime dependencies: $(Split-Path $binary -Leaf)"
    $imports = & (Join-Path $bin 'objdump.exe') -p $binary
    if ($LASTEXITCODE -ne 0) { throw "Cannot inspect DLL dependencies: $binary" }
    foreach ($line in $imports) {
        if ($line -notmatch 'DLL Name:\s*(\S+)') { continue }
        $name = $Matches[1]
        if (-not $seen.Add($name)) { continue }
        $source = Join-Path $release $name
        if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { $source = Join-Path $bin $name }
        if (Test-Path -LiteralPath $source -PathType Leaf) {
            $destination = Join-Path $output $name
            Copy-Item -LiteralPath $source -Destination $destination
            $pending.Enqueue($destination)
        } elseif ($name -notmatch '^(api-ms-win-|ext-ms-win-)' -and
                  -not (Test-Path -LiteralPath (Join-Path $env:SystemRoot "System32\$name") -PathType Leaf)) {
            throw "Cannot locate runtime DLL: $name"
        }
    }
}
Write-Output "Integrated application: $exe"
