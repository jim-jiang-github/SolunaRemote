param(
    [string]$MsysRoot = $env:MSYS2_LOCATION
)

$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($MsysRoot)) {
    $MsysRoot = 'C:\msys64'
}
$root = Split-Path $PSScriptRoot -Parent
$layout = Join-Path $root "native\installer-layout-$([guid]::NewGuid().ToString('N'))"
& (Join-Path $PSScriptRoot 'build-embedded.ps1') -OutputDirectory $layout -MsysRoot $MsysRoot

$tools = Join-Path $layout 'resources\host-tools'
New-Item -ItemType Directory -Path $tools -Force | Out-Null
foreach ($script in @('host-firewall.ps1', 'host-firewall-check.ps1', 'installer-firewall.ps1')) {
    Copy-Item -LiteralPath (Join-Path $root "app\$script") -Destination $tools
}

$executables = @(Get-ChildItem -LiteralPath $layout -Recurse -File -Filter '*.exe')
if ($executables.Count -ne 1 -or $executables[0].Name -ne 'solunaremote.exe') {
    throw 'The installer layout must contain only the SolunaRemote executable, never standalone engines.'
}
foreach ($library in @('soluna-host.dll', 'soluna-stream.dll')) {
    if (-not (Test-Path -LiteralPath (Join-Path $layout $library) -PathType Leaf)) {
        throw "Missing embedded engine: $library"
    }
}

$resources = @{}
foreach ($file in Get-ChildItem -LiteralPath $layout -Recurse -File) {
    if ($file.FullName -eq $executables[0].FullName) { continue }
    $relative = $file.FullName.Substring($layout.Length + 1).Replace('\', '/')
    $resources[$file.FullName] = $relative
}
$config = Join-Path $layout 'installer-config.json'
$json = @{ bundle = @{ resources = $resources } } | ConvertTo-Json -Depth 5
[IO.File]::WriteAllText($config, $json, [Text.UTF8Encoding]::new($false))

Push-Location (Join-Path $root 'src-tauri')
try {
    Write-Host 'Bundling embedded Windows installer...'
    & npx.cmd --no-install tauri bundle --bundles nsis --target x86_64-pc-windows-gnu `
        --features embedded-sunshine --config $config
    if ($LASTEXITCODE -ne 0) { throw 'Embedded Windows installer bundling failed.' }
} finally {
    Pop-Location
}
$package = Get-Content -LiteralPath (Join-Path $root 'package.json') -Raw | ConvertFrom-Json
$installer = Join-Path $root "src-tauri\target\x86_64-pc-windows-gnu\release\bundle\nsis\SolunaRemote_$($package.version)_x64-setup.exe"
if (-not (Test-Path -LiteralPath $installer -PathType Leaf)) {
    throw 'The embedded Windows installer was not produced.'
}
Write-Output "Embedded installer: $installer"
Write-Output "Installer layout: $layout"
