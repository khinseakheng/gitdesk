$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$bundleDirectory = Join-Path $repoRoot "src-tauri\target\release\bundle\nsis"

foreach ($tool in @("node", "npm", "cargo", "rustc")) {
  if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
    throw "Required build tool '$tool' was not found. Install Node.js and the Rust MSVC toolchain, then reopen PowerShell."
  }
}

Push-Location $repoRoot
try {
  Write-Host "Installing locked npm dependencies..."
  npm ci
  if ($LASTEXITCODE -ne 0) { throw "npm ci failed with exit code $LASTEXITCODE." }

  Write-Host "Building the Windows NSIS installer..."
  npm run desktop:build -- --bundles nsis
  if ($LASTEXITCODE -ne 0) { throw "The Tauri Windows build failed with exit code $LASTEXITCODE." }

  $installer = Get-ChildItem -Path $bundleDirectory -Filter "*.exe" -File |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1
  if (-not $installer) {
    throw "The build completed without producing an NSIS installer in '$bundleDirectory'."
  }

  Write-Host "Windows installer ready: $($installer.FullName)"
}
finally {
  Pop-Location
}
