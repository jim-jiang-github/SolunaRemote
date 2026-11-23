param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('installer', 'embedded', 'preview', 'store')]
    [string]$Mode,
    [string]$Version,
    [switch]$ValidateOnly
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$failed = $false

try {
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
    $output = Join-Path $root "release\$name"

    if ($Mode -eq 'embedded') {
        & (Join-Path $PSScriptRoot 'build-embedded.ps1') -OutputDirectory $output
        Write-Host "`n构建成功：$output"
    } else {
        if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue) -or
            -not (Test-Path -LiteralPath (Join-Path $root 'node_modules\.bin\tauri.cmd'))) {
            throw '缺少 Node.js 或项目依赖。请先安装 Node.js，并在项目目录运行 npm ci。'
        }
        & (Join-Path $PSScriptRoot 'build-native.ps1')
        & (Join-Path $PSScriptRoot 'prepare-host.ps1')
        if ($Mode -eq 'installer') {
            & npm.cmd run dist:tauri
            if ($LASTEXITCODE -ne 0) { throw 'EXE 安装程序构建失败。' }
            $output = Join-Path $root 'src-tauri\target\release\bundle\nsis'
            if (-not (Get-ChildItem -LiteralPath $output -Filter '*.exe' -File)) {
                throw '构建没有生成 EXE 安装程序。'
            }
        } elseif ($Mode -eq 'preview') {
            & (Join-Path $PSScriptRoot 'build-msix.ps1') -Preview -OutputDirectory $output
        } else {
            & (Join-Path $PSScriptRoot 'build-msix.ps1') `
                -IdentityName '21715JimJiang.SolunaRemote' `
                -Publisher 'CN=637A899D-E295-4D14-92B7-DCA009B34A94' `
                -PublisherDisplayName 'Jim Jiang' -Version $Version -OutputDirectory $output
        }
        Write-Host "`n构建成功：$output"
    }
} catch {
    Write-Host "`n构建失败：$($_.Exception.Message)" -ForegroundColor Red
    if ($ValidateOnly) { exit 1 }
    $failed = $true
}

if (-not $ValidateOnly) { [void](Read-Host '按 Enter 关闭窗口') }
if ($failed) { exit 1 }
