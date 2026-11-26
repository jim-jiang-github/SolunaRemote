param(
    [Parameter(Mandatory = $true)][string]$InstallDirectory,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
try {
    $app = Join-Path $InstallDirectory 'solunaremote.exe'
    $hostExecutable = $app
    $marker = Join-Path $PSScriptRoot 'firewall-installed.json'
    $powershell = Join-Path $PSHOME 'powershell.exe'
    if ($Uninstall) {
        & $powershell -NoProfile -NonInteractive -OutputFormat Text -ExecutionPolicy Bypass `
            -File (Join-Path $PSScriptRoot 'host-firewall.ps1') -Executable $hostExecutable -AppExecutable $app -Remove
        if ($LASTEXITCODE -ne 0) { throw 'Removing installation firewall rules failed.' }
        if (Test-Path -LiteralPath $marker) { Remove-Item -LiteralPath $marker }
    } else {
        foreach ($library in @('soluna-host.dll', 'soluna-stream.dll')) {
            if (-not (Test-Path -LiteralPath (Join-Path $InstallDirectory $library) -PathType Leaf)) {
                throw "Missing embedded engine: $library"
            }
        }
        if (Test-Path -LiteralPath $marker) { Remove-Item -LiteralPath $marker }
        & $powershell -NoProfile -NonInteractive -OutputFormat Text -ExecutionPolicy Bypass `
            -File (Join-Path $PSScriptRoot 'host-firewall.ps1') -Executable $hostExecutable -AppExecutable $app
        if ($LASTEXITCODE -ne 0) { throw 'Configuring installation firewall rules failed.' }
        & $powershell -NoProfile -NonInteractive -OutputFormat Text -ExecutionPolicy Bypass `
            -File (Join-Path $PSScriptRoot 'host-firewall-check.ps1') -Executable $hostExecutable -AppExecutable $app
        if ($LASTEXITCODE -ne 0) { throw 'Installation firewall rules could not be verified.' }
        @{ app = [IO.Path]::GetFullPath($app); host = [IO.Path]::GetFullPath($hostExecutable) } |
            ConvertTo-Json -Compress | Set-Content -LiteralPath $marker -Encoding UTF8
    }
    exit 0
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
