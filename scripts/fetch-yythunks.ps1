# Downloads the pinned official YY-Thunks release, verifies its SHA-256 and extracts the x86 object used by build.rs.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-yythunks.ps1
$ErrorActionPreference = 'Stop'
$tag    = 'v1.2.3'
$sha256 = '4dc68ec8784e0afed7284e4393aec672873608161c3a5ae52faf618875d95b81'
$url    = "https://github.com/Chuyu-Team/YY-Thunks/releases/download/$tag/YY-Thunks-Objs.zip"
$root   = Split-Path $PSScriptRoot -Parent
$dest   = Join-Path $root 'third_party\yy-thunks\x86'
$obj    = Join-Path $dest 'YY_Thunks_for_Win7.obj'
$tmp    = Join-Path ([IO.Path]::GetTempPath()) ("yythunks-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $tmp | Out-Null
try {
    $zip = Join-Path $tmp 'YY-Thunks-Objs.zip'
    Write-Host "Downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
    $actual = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    if ($actual -ne $sha256) { throw "SHA-256 mismatch for YY-Thunks-Objs.zip: expected $sha256, got $actual" }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $z = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $entry = $z.Entries | Where-Object { $_.FullName -eq 'objs/x86/YY_Thunks_for_Win7.obj' }
        if (-not $entry) { throw 'objs/x86/YY_Thunks_for_Win7.obj not found in the archive' }
        New-Item -ItemType Directory -Force $dest | Out-Null
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $obj, $true)
    } finally { $z.Dispose() }
    Write-Host ("OK: {0}  SHA-256 {1}" -f $obj, (Get-FileHash $obj -Algorithm SHA256).Hash.ToLower())
} finally { Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
