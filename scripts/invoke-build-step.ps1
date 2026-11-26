param(
    [Parameter(Mandatory = $true)][string]$Title,
    [Parameter(Mandatory = $true)][string]$FilePath,
    [string[]]$ArgumentList = @()
)

$ErrorActionPreference = 'Stop'
$elapsed = [Diagnostics.Stopwatch]::StartNew()
Write-Host "`n[$(Get-Date -Format 'HH:mm:ss')] $Title"
$process = New-Object Diagnostics.Process
$process.StartInfo.FileName = $FilePath
$process.StartInfo.UseShellExecute = $false
$process.StartInfo.WorkingDirectory = (Get-Location).ProviderPath
# These build arguments contain paths but no embedded quotes or trailing directory separators.
$process.StartInfo.Arguments = ($ArgumentList | ForEach-Object { '"' + $_ + '"' }) -join ' '
try {
    $process.Start() | Out-Null
    while (-not $process.WaitForExit(15000)) {
        Write-Host ("[{0}] Still running: {1} ({2:n0}s elapsed)" -f (Get-Date -Format 'HH:mm:ss'), $Title, $elapsed.Elapsed.TotalSeconds)
    }
    if ($process.ExitCode -ne 0) {
        throw "$Title failed (exit code $($process.ExitCode))."
    }
    Write-Host ("Completed: {0} ({1:n0}s)" -f $Title, $elapsed.Elapsed.TotalSeconds)
} finally {
    $process.Dispose()
}
