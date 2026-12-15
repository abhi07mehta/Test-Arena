# Test-Arena installer for Windows (PowerShell 5.1+).
#
#   irm https://raw.githubusercontent.com/abhi07mehta/Test-Arena/main/scripts/install.ps1 | iex
#
# Environment variables: TEST_ARENA_VERSION (default: latest release),
# TEST_ARENA_HOME (default: %LOCALAPPDATA%\test-arena),
# TEST_ARENA_BROWSERS (chromium,firefox,webkit by default, or none).
# Downloads the release zip, checks it against SHA256SUMS, unpacks it, installs
# the driver and browsers, and adds the install folder to the user PATH.
$ErrorActionPreference = 'Stop'

$Repo = 'abhi07mehta/Test-Arena'
$BaseUrl = if ($env:TEST_ARENA_BASE_URL) { $env:TEST_ARENA_BASE_URL } else { "https://github.com/$Repo/releases" }
$Version = $env:TEST_ARENA_VERSION
$HomeDir = if ($env:TEST_ARENA_HOME) { $env:TEST_ARENA_HOME } else { Join-Path $env:LOCALAPPDATA 'test-arena' }
$Browsers = if ($env:TEST_ARENA_BROWSERS) { $env:TEST_ARENA_BROWSERS } else { 'chromium,firefox,webkit' }

if ([Environment]::Is64BitOperatingSystem -eq $false) { throw 'Test-Arena needs 64-bit Windows.' }
$Target = 'x86_64-pc-windows-msvc'

if (-not $Version) {
  $resp = Invoke-WebRequest -Uri "$BaseUrl/latest" -MaximumRedirection 5 -UseBasicParsing
  $final = $resp.BaseResponse.ResponseUri.AbsoluteUri
  if (-not $final) { $final = $resp.BaseResponse.RequestMessage.RequestUri.AbsoluteUri }
  $Version = ($final -split '/tag/v')[-1]
  if (-not $Version) { throw 'Could not find the latest release; set TEST_ARENA_VERSION.' }
}
$Version = $Version.TrimStart('v')

$Archive = "test-arena-$Version-$Target.zip"
$Url = "$BaseUrl/download/v$Version"
$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("test-arena-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
  Write-Host "Installing Test-Arena $Version for $Target"
  Invoke-WebRequest -Uri "$Url/$Archive" -OutFile (Join-Path $Tmp $Archive) -UseBasicParsing
  Invoke-WebRequest -Uri "$Url/SHA256SUMS" -OutFile (Join-Path $Tmp 'SHA256SUMS') -UseBasicParsing

  $line = Get-Content (Join-Path $Tmp 'SHA256SUMS') | Where-Object { ($_ -split '\s+')[1].TrimStart('*') -eq $Archive }
  if (-not $line) { throw "$Archive is not listed in SHA256SUMS" }
  $expected = ($line -split '\s+')[0].ToLower()
  $actual = (Get-FileHash -Algorithm SHA256 (Join-Path $Tmp $Archive)).Hash.ToLower()
  if ($expected -ne $actual) { throw "Checksum mismatch for $Archive (expected $expected, got $actual)" }
  Write-Host 'Checksum verified'

  Expand-Archive -Path (Join-Path $Tmp $Archive) -DestinationPath $Tmp -Force
  $Dest = Join-Path $HomeDir $Version
  if (Test-Path $Dest) { Remove-Item -Recurse -Force $Dest }
  New-Item -ItemType Directory -Path $HomeDir -Force | Out-Null
  Move-Item (Join-Path $Tmp "test-arena-$Version-$Target") $Dest
} finally {
  Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}

if (Get-Command node -ErrorAction SilentlyContinue) {
  Push-Location (Join-Path $Dest 'driver')
  try {
    Write-Host 'Installing the browser driver'
    npm ci --omit=dev --no-audit --no-fund --loglevel=error
    if ($Browsers -ne 'none') {
      Write-Host "Installing browsers: $Browsers"
      npx --no-install playwright install ($Browsers -split ',')
    }
  } finally { Pop-Location }
} else {
  Write-Warning "Node.js 20+ is not installed. Install it (https://nodejs.org), then run: cd `"$Dest\driver`"; npm ci --omit=dev; npx playwright install chromium firefox webkit"
}

$UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$Parts = @($UserPath -split ';' | Where-Object { $_ -and ($_ -notlike "$HomeDir\*") })
[Environment]::SetEnvironmentVariable('Path', (($Parts + $Dest) -join ';'), 'User')

Write-Host ''
Write-Host "Installed: $Dest\test-arena.exe (added to your user PATH; open a new terminal)"
Write-Host 'Next: test-arena doctor; test-arena init my-plan.yaml'
