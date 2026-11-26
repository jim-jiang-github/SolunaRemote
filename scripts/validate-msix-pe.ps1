param(
    [Parameter(Mandatory = $true)]
    [string]$PackageDirectory
)

$ErrorActionPreference = 'Stop'
$directory = (Get-Item -LiteralPath $PackageDirectory -ErrorAction Stop).FullName
$count = 0
foreach ($file in Get-ChildItem -LiteralPath $directory -Recurse -File |
    Where-Object { $_.Extension -in @('.exe', '.dll') }) {
    $stream = [IO.File]::OpenRead($file.FullName)
    $reader = [IO.BinaryReader]::new($stream)
    try {
        if ($stream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) {
            throw "Invalid DOS header: $($file.FullName)"
        }
        $stream.Position = 0x3C
        $pe = $reader.ReadUInt32()
        if ([long]$pe + 24 -gt $stream.Length) { throw "Invalid PE offset: $($file.FullName)" }
        $stream.Position = $pe
        if ($reader.ReadUInt32() -ne 0x4550) { throw "Invalid PE header: $($file.FullName)" }
        if ($reader.ReadUInt16() -ne 0x8664) { throw "MSIX requires x64 PE files: $($file.FullName)" }
        $stream.Position = $pe + 20
        $optionalSize = $reader.ReadUInt16()
        $optional = [long]$pe + 24
        if ($optionalSize -lt 152 -or $optional + $optionalSize -gt $stream.Length) {
            throw "Invalid optional header: $($file.FullName)"
        }
        $stream.Position = $optional
        if ($reader.ReadUInt16() -ne 0x20B) { throw "Expected PE32+ header: $($file.FullName)" }
        $stream.Position = $optional + 108
        if ($reader.ReadUInt32() -lt 5) { throw "Missing PE data directories: $($file.FullName)" }
        $securityOffset = $optional + 144
        $stream.Position = $securityOffset
        $certificateOffset = $reader.ReadUInt32()
        $certificateSize = $reader.ReadUInt32()
        $invalid = ($certificateOffset -eq 0) -ne ($certificateSize -eq 0)
        if ($certificateOffset -ne 0) {
            $invalid = $invalid -or $certificateSize -lt 8 -or ($certificateOffset % 8) -ne 0 -or
                ([long]$certificateOffset + $certificateSize) -gt $stream.Length -or
                $certificateOffset -lt ($optional + $optionalSize)
        }
    } finally {
        $reader.Dispose()
    }
    if ($invalid) {
        throw "Invalid PE certificate directory: $($file.FullName)"
    }
    $count++
}
Write-Output "Validated $count x64 PE certificate directory ranges."
