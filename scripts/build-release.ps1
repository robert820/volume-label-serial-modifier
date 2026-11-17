# One-click release build: ONE universal 32-bit (x86 / i686) exe that runs on both 32-bit and 64-bit Windows.
# Output goes to ONE place only: .\dist\   (dist\ is emptied first, so whatever is in it is the latest build)
#   dist\volume_label_serial_modifier_x86.exe
#   dist\BUILD-INFO.txt   (UTC build time, git commit, rustc, PE machine type, SHA-256, size)
# Usage:  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-release.ps1
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$exeName   = 'volume_label_serial_modifier'                      # binary name produced by cargo
$target    = 'i686-pc-windows-msvc'       # 32-bit: runs natively on x86, and on x64 through WOW64
$cargoArgs = @('build', '--release', '--target', $target)

$dist = Join-Path (Get-Location) 'dist'
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory $dist | Out-Null

Write-Host "== cargo $($cargoArgs -join ' ')"
& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) {
    Write-Host 'Build failed (file lock?) - retrying once in 3s...'
    Start-Sleep -Seconds 3
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
}

$src = "target\$target\release\$exeName.exe"
if (-not (Test-Path $src)) { throw "Build output not found: $src" }
$dest = Join-Path $dist "${exeName}_x86.exe"
Copy-Item $src $dest

# Confirm it really is a 32-bit PE
$b = [System.IO.File]::ReadAllBytes($dest)
$pe = [BitConverter]::ToInt32($b, 0x3C)
$machine = '0x{0:X4}' -f [BitConverter]::ToUInt16($b, $pe + 4)
if ($machine -ne '0x014C') { throw "Not an x86 executable (machine $machine)" }

$ErrorActionPreference = 'Continue'   # git writes warnings to stderr
$commit = 'unknown'; $dirty = ''
try {
    $top = (Get-Location).Path.Replace([string][char]92, '/')
    $commit = (git -c "safe.directory=$top" rev-parse --short HEAD 2>$null)
    if (-not $commit) { $commit = 'no git commit' }
    if (git -c "safe.directory=$top" status --porcelain 2>$null) { $dirty = ' (uncommitted changes included)' }
} catch { }
$f = Get-Item $dest
$info = @(
    "Built (UTC): $((Get-Date).ToUniversalTime().ToString('yyyy-MM-dd HH:mm:ss'))",
    "Git commit : $commit$dirty",
    "Rust       : $(rustc --version)",
    "Profile    : release  (target $target)",
    "PE machine : $machine (x86, runs on 32-bit and 64-bit Windows)",
    '',
    ('SHA-256: {0}' -f (Get-FileHash $dest -Algorithm SHA256).Hash),
    ('File   : {0}  {1:N2} MB' -f $f.Name, ($f.Length / 1MB))
)
$info | Set-Content (Join-Path $dist 'BUILD-INFO.txt') -Encoding utf8
Write-Host ''
$info | ForEach-Object { Write-Host $_ }
Write-Host ''
Write-Host "Done. Latest build is in: $dist"
