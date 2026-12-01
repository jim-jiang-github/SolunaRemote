param(
    [string]$MsysRoot = 'C:\msys64'
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = Split-Path $PSScriptRoot -Parent
$ucrt = Join-Path $msysRoot 'ucrt64'
$bin = Join-Path $ucrt 'bin'
$sunshine = Join-Path $root 'submodules\Sunshine'
$sunshineBuild = Join-Path $sunshine 'cmake-build-ucrt64-source-submodules'
$destination = Join-Path $root 'host\bin-source'
$marker = Join-Path $destination 'release.json'
$package = Get-Content -LiteralPath (Join-Path $root 'package.json') -Raw | ConvertFrom-Json

foreach ($tool in @('gcc.exe', 'g++.exe', 'ar.exe', 'cmake.exe', 'ninja.exe', 'pkg-config.exe', 'objdump.exe')) {
    if (-not (Test-Path -LiteralPath (Join-Path $bin $tool) -PathType Leaf)) {
        throw "Missing MSYS2 UCRT64 tool: $tool"
    }
}
foreach ($file in @(
    'CMakeLists.txt',
    'third-party\Simple-Web-Server\CMakeLists.txt',
    'third-party\libdisplaydevice\CMakeLists.txt',
    'third-party\lizardbyte-common\CMakeLists.txt',
    'third-party\moonlight-common-c\CMakeLists.txt'
)) {
    if (-not (Test-Path -LiteralPath (Join-Path $sunshine $file) -PathType Leaf)) {
        throw "Sunshine source or submodule is missing: $file"
    }
}

$revision = (& git -C $sunshine rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $revision -notmatch '^[0-9a-f]{40}$') {
    throw 'Cannot determine the checked-out Sunshine source revision.'
}
if (Test-Path -LiteralPath $marker) {
    $release = Get-Content -LiteralPath $marker -Raw | ConvertFrom-Json
    if ($release.source -in @('submodules/Sunshine', 'third-party/Sunshine') -and
        $release.sourceRevision -eq $revision -and $release.version -eq $package.version -and
        (Test-Path -LiteralPath (Join-Path $destination 'sunshine.exe') -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $destination 'assets\desktop.png') -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $destination 'assets\box.png') -PathType Leaf)) {
        Write-Output "Sunshine source build already prepared: $revision"
        exit 0
    }
    throw 'Existing source-built host bundle differs. Inspect it before replacing files.'
}
if (Test-Path -LiteralPath $destination) {
    throw 'Source-built host bundle directory already exists without a build manifest.'
}

$env:PATH = "$bin;$(Join-Path $msysRoot 'usr\bin');$env:PATH"
$env:OPENSSL_DIR = $ucrt
$env:OPENSSL_LIB_DIR = Join-Path $ucrt 'lib'
$env:OPENSSL_INCLUDE_DIR = Join-Path $ucrt 'include'
$env:CC = Join-Path $bin 'gcc.exe'
$env:AR = Join-Path $bin 'ar.exe'
if (Test-Path Env:\GIT_EXEC_PATH) { Remove-Item Env:\GIT_EXEC_PATH }
$env:BRANCH = 'local'
$env:BUILD_VERSION = $package.version
$cmakeArguments = @('-S', $sunshine, '-B', $sunshineBuild, '-G', 'Ninja',
    '-DCMAKE_BUILD_TYPE=Release', '-DSUNSHINE_BUILD_EMBEDDED=OFF',
    '-DSUNSHINE_ENABLE_TRAY=OFF', '-DBUILD_DOCS=OFF', '-DBUILD_TESTS=OFF',
    '-DDOTNET_EXECUTABLE=')
$cachedFfmpeg = @(Get-ChildItem -LiteralPath (Join-Path $sunshine 'cmake-build-ucrt64-submodules\_deps') `
    -Directory -Filter 'ffmpeg-*' -ErrorAction SilentlyContinue |
    Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'ffmpeg\lib\libavcodec.a') })
if ($cachedFfmpeg.Count -eq 1) {
    $ffmpegRoot = Join-Path $cachedFfmpeg[0].FullName 'ffmpeg'
    $cmakeArguments += "-DFFMPEG_PREPARED_BINARIES=$ffmpegRoot"
}
& cmake @cmakeArguments
if ($LASTEXITCODE -ne 0) { throw 'Sunshine configuration failed.' }
& cmake --build $sunshineBuild --target sunshine --parallel 4
if ($LASTEXITCODE -ne 0) { throw 'Sunshine source build failed.' }

$sourceExe = Join-Path $sunshineBuild 'sunshine.exe'
$sourceAssets = Join-Path $sunshineBuild 'assets'
if (-not (Test-Path -LiteralPath $sourceExe -PathType Leaf)) {
    throw 'Sunshine build completed without producing sunshine.exe.'
}
if (-not (Test-Path -LiteralPath (Join-Path $sourceAssets 'shaders') -PathType Container)) {
    throw 'Sunshine build did not produce its runtime shader assets.'
}

$ffmpegPackages = @()
if (-not $ffmpegRoot) {
    $ffmpegPackages = @(Get-ChildItem -LiteralPath (Join-Path $sunshineBuild '_deps') -Directory -Filter 'ffmpeg-*' |
        Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'ffmpeg\lib\pkgconfig\libavcodec.pc') })
    if ($ffmpegPackages.Count -ne 1) {
        throw 'Expected exactly one Sunshine FFmpeg dependency in the build directory.'
    }
    $ffmpegRoot = Join-Path $ffmpegPackages[0].FullName 'ffmpeg'
}
$temporary = Join-Path $root ('host\.sunshine-source-' + [guid]::NewGuid().ToString('N'))
try {
    $hostAssets = Join-Path $temporary 'assets'
    New-Item -ItemType Directory -Path $hostAssets -Force | Out-Null
    Copy-Item -LiteralPath $sourceExe -Destination (Join-Path $temporary 'sunshine.exe')
    Get-ChildItem -LiteralPath $sourceAssets -Force |
        Copy-Item -Destination $hostAssets -Recurse
    $commonAssets = Join-Path $sunshine 'src_assets\common\assets'
    foreach ($image in @('box.png', 'desktop.png')) {
        $imagePath = Join-Path $commonAssets $image
        if (-not (Test-Path -LiteralPath $imagePath -PathType Leaf)) {
            throw "Required Sunshine runtime image is missing: $image"
        }
        Copy-Item -LiteralPath $imagePath -Destination $hostAssets
    }
    New-Item -ItemType Directory -Path (Join-Path $temporary 'licenses') | Out-Null
    Copy-Item -LiteralPath (Join-Path $sunshine 'LICENSE') -Destination (Join-Path $temporary 'licenses\Sunshine-LICENSE')
    Copy-Item -LiteralPath (Join-Path $ffmpegRoot 'share') -Destination (Join-Path $temporary 'licenses\ffmpeg-share') -Recurse
    Copy-Item -LiteralPath (Join-Path $root 'host\THIRD-PARTY-NOTICES.txt') `
        -Destination (Join-Path $temporary 'THIRD-PARTY-NOTICES.txt')

    $pending = [Collections.Generic.Queue[string]]::new()
    $pending.Enqueue((Join-Path $temporary 'sunshine.exe'))
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    while ($pending.Count -gt 0) {
        $binary = $pending.Dequeue()
        $imports = & (Join-Path $bin 'objdump.exe') -p $binary
        if ($LASTEXITCODE -ne 0) { throw "Cannot inspect Sunshine DLL dependencies: $binary" }
        foreach ($line in $imports) {
            if ($line -notmatch 'DLL Name:\s*(\S+)') { continue }
            $name = $Matches[1]
            if (-not $seen.Add($name)) { continue }
            $source = Join-Path $bin $name
            if (Test-Path -LiteralPath $source -PathType Leaf) {
                $dependency = Join-Path $temporary $name
                Copy-Item -LiteralPath $source -Destination $dependency
                $pending.Enqueue($dependency)
            } elseif ($name -notmatch '^(api-ms-win-|ext-ms-win-)' -and
                      -not (Test-Path -LiteralPath (Join-Path $env:SystemRoot "System32\$name") -PathType Leaf)) {
                throw "Cannot locate Sunshine runtime DLL: $name"
            }
        }
    }

    $null = & (Join-Path $temporary 'sunshine.exe') (Join-Path $temporary 'sunshine.conf') '--version'
    if ($LASTEXITCODE -ne 0) { throw 'The source-built Sunshine executable failed its startup check.' }
    Remove-Item -LiteralPath (Join-Path $temporary 'sunshine.conf') -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath (Join-Path $temporary 'config')) {
        Remove-Item -LiteralPath (Join-Path $temporary 'config') -Recurse -Force
    }
    @{
        source = 'submodules/Sunshine'
        sourceRevision = $revision
        version = $package.version
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $temporary 'release.json') -Encoding ascii
    Move-Item -LiteralPath $temporary -Destination $destination
    Write-Output "Prepared source-built Sunshine: $revision"
} finally {
    if (Test-Path -LiteralPath $temporary) {
        Remove-Item -LiteralPath $temporary -Recurse -Force
    }
}
