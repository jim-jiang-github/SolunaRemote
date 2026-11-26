param(
    [ValidateSet('installer', 'embedded', 'preview', 'store')]
    [string]$Mode = 'installer',
    [string]$Version,
    [switch]$ValidateOnly
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$failed = $false
$elapsed = [Diagnostics.Stopwatch]::StartNew()

function Invoke-LocalBuild([string]$Title, [string]$Script, [string[]]$Arguments = @()) {
    & (Join-Path $PSScriptRoot 'invoke-build-step.ps1') -Title $Title `
        -FilePath (Join-Path $PSHOME 'powershell.exe') -ArgumentList (
        @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot $Script)) + $Arguments)
}

try {
    Write-Host "[SolunaRemote] Build mode: $Mode"
    Write-Host "[SolunaRemote] Project: $root"
    if ($Mode -eq 'store') {
        if ($Version -notmatch '^(\d{1,5})\.(\d{1,5})\.(\d{1,5})\.0$') {
            throw '商店版本必须为 MAJOR.MINOR.PATCH.0。'
        }
        $parts = @([int]$Matches[1], [int]$Matches[2], [int]$Matches[3])
        if ($parts[0] -eq 0 -or ($parts | Where-Object { $_ -gt 65535 })) {
            throw '商店版本主版本号必须大于 0，各段不能超过 65535。'
        }
    }
    if ($ValidateOnly) {
        Write-Output "Validated: $Mode"
        exit 0
    }

    Set-Location -LiteralPath $root
    $name = "SolunaRemote-$Mode-$(Get-Date -Format 'yyyyMMdd-HHmmss-fff')-$([guid]::NewGuid().ToString('N').Substring(0, 8))"
    $output = if ($Mode -eq 'installer') {
        Join-Path $root 'src-tauri\target\x86_64-pc-windows-gnu\release\bundle\nsis'
    } else {
        Join-Path $root "release\$name"
    }
    Write-Host "[SolunaRemote] Output: $output"
    Write-Host '[SolunaRemote] First builds may take a long time downloading dependencies and compiling OpenSSL.'

    if ($Mode -eq 'embedded') {
        & (Join-Path $PSScriptRoot 'build-embedded.ps1') -OutputDirectory $output
    } elseif ($Mode -eq 'installer') {
        if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue) -or
            -not (Test-Path -LiteralPath (Join-Path $root 'node_modules\.bin\tauri.cmd'))) {
            throw '缺少 Node.js 或项目依赖。请先安装 Node.js，并在项目目录运行 npm ci。'
        }
        Invoke-LocalBuild 'Building embedded engines and Windows installer' 'tauri.ps1' @('-Mode', 'build')
        if (-not (Get-ChildItem -LiteralPath $output -Filter '*.exe' -File)) {
            throw '构建没有生成 EXE 安装程序。'
        }
    } else {
        if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue) -or
            -not (Test-Path -LiteralPath (Join-Path $root 'node_modules\.bin\tauri.cmd'))) {
            throw '缺少 Node.js 或项目依赖。请先安装 Node.js，并在项目目录运行 npm ci。'
        }
        Invoke-LocalBuild '[1/3] Building native streaming client' 'build-native.ps1'
        Invoke-LocalBuild '[2/3] Building Sunshine from source' 'prepare-host.ps1'
        if ($Mode -eq 'preview') {
            Invoke-LocalBuild '[3/3] Building preview MSIX' 'build-msix.ps1' @('-Preview', '-OutputDirectory', $output)
        } else {
            Invoke-LocalBuild '[3/3] Building Store MSIX' 'build-msix.ps1' @(
                '-IdentityName', '21715JimJiang.SolunaRemote',
                '-Publisher', 'CN=637A899D-E295-4D14-92B7-DCA009B34A94',
                '-PublisherDisplayName', 'Jim Jiang', '-Version', $Version, '-OutputDirectory', $output)
        }
    }
    Write-Host ("`nBuild completed in {0:n0}s. Output: {1}" -f $elapsed.Elapsed.TotalSeconds, $output) -ForegroundColor Green
} catch {
    Write-Host ("`nBuild failed after {0:n0}s: {1}" -f $elapsed.Elapsed.TotalSeconds, $_.Exception.Message) -ForegroundColor Red
    if ($ValidateOnly) { exit 1 }
    $failed = $true
}

if ($failed) { exit 1 }
