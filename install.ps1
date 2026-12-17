# Installs a prebuilt refract binary on Windows.
#
#   irm https://raw.githubusercontent.com/kirananto/refract/main/install.ps1 | iex
#
# Environment:
#   REFRACT_VERSION      release tag to install, e.g. v0.1.0 (default: the latest release)
#   REFRACT_INSTALL_DIR  where the binary goes (default: %LOCALAPPDATA%\refract\bin)
#   REFRACT_BASE_URL     download from this URL instead of GitHub releases (mirrors, tests)
#
# The download is checked against the release's SHA256SUMS before anything is installed.
$ErrorActionPreference = 'Stop'

$repo = 'kirananto/refract'
$version = if ($env:REFRACT_VERSION) { $env:REFRACT_VERSION } else { 'latest' }
$dir = if ($env:REFRACT_INSTALL_DIR) { $env:REFRACT_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'refract\bin' }
$asset = 'refract-x86_64-pc-windows-msvc.zip'

if ($env:REFRACT_BASE_URL) {
    $base = $env:REFRACT_BASE_URL
} elseif ($version -eq 'latest') {
    $base = "https://github.com/$repo/releases/latest/download"
} else {
    $base = "https://github.com/$repo/releases/download/$version"
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("refract-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
try {
    try {
        Invoke-WebRequest -Uri "$base/$asset" -OutFile (Join-Path $work $asset) -UseBasicParsing
    } catch {
        throw "refract install: could not download $base/$asset`n  The release may not have a build for Windows: see https://github.com/$repo/releases`n  To build it instead: cargo install --locked --git https://github.com/$repo"
    }
    Invoke-WebRequest -Uri "$base/SHA256SUMS" -OutFile (Join-Path $work 'SHA256SUMS') -UseBasicParsing

    $want = $null
    foreach ($line in Get-Content (Join-Path $work 'SHA256SUMS')) {
        $parts = $line -split '\s+', 2
        if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $asset) { $want = $parts[0].ToLower() }
    }
    if (-not $want) { throw "refract install: $asset is not listed in SHA256SUMS" }
    $got = (Get-FileHash -Algorithm SHA256 (Join-Path $work $asset)).Hash.ToLower()
    if ($want -ne $got) { throw "refract install: checksum mismatch for $asset (expected $want, got $got)" }

    Expand-Archive -Path (Join-Path $work $asset) -DestinationPath $work
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    Copy-Item (Join-Path $work 'refract.exe') (Join-Path $dir 'refract.exe') -Force
} finally {
    Remove-Item -Recurse -Force $work
}

$installed = & (Join-Path $dir 'refract.exe') --version
Write-Output "installed $installed to $dir\refract.exe"
if (-not (($env:PATH -split ';') -contains $dir)) {
    Write-Output "add $dir to your PATH to run it as ``refract``"
}
