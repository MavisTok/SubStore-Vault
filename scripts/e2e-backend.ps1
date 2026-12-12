# Starts two independent official Sub-Store backends, runs the end-to-end
# checks against them, then shuts them down.
param([string]$Bundle = "$PSScriptRoot\..\.e2e\sub-store.bundle.js")
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\.."
$work = Join-Path $root '.e2e'
if (-not (Test-Path -LiteralPath $Bundle -PathType Leaf)) { throw 'Missing official Sub-Store test bundle' }
$Bundle = (Resolve-Path -LiteralPath $Bundle).Path
$work = Join-Path $work ([guid]::NewGuid().ToString('N'))
function Get-FreePort {
  $l = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
  $l.Start()
  $p = ([System.Net.IPEndPoint]$l.LocalEndpoint).Port
  $l.Stop()
  return $p
}
$p1 = Get-FreePort
$p2 = Get-FreePort
$backends = @(
  @{ Port = $p1; Path = '/' + [guid]::NewGuid().ToString('N'); Dir = 'data-a' },
  @{ Port = $p2; Path = '/' + [guid]::NewGuid().ToString('N'); Dir = 'data-b' }
)
$procs = @()
try {
  foreach ($b in $backends) {
    $data = Join-Path $work $b.Dir
    New-Item -ItemType Directory -Force $data | Out-Null
    $env:SUB_STORE_BACKEND_API_HOST = '127.0.0.1'
    $env:SUB_STORE_BACKEND_API_PORT = "$($b.Port)"
    $env:SUB_STORE_BACKEND_MERGE = 'true'
    $env:SUB_STORE_FRONTEND_BACKEND_PATH = $b.Path
    $env:SUB_STORE_DATA_BASE_PATH = $data
    $procs += Start-Process node -ArgumentList "`"$Bundle`"" -WorkingDirectory $data -PassThru -WindowStyle Hidden `
      -RedirectStandardOutput (Join-Path $work "$($b.Dir).log") -RedirectStandardError (Join-Path $work "$($b.Dir).err")
  }
  foreach ($b in $backends) {
    $ok = $false
    for ($i = 0; $i -lt 60 -and -not $ok; $i++) {
      try { Invoke-RestMethod -NoProxy "http://127.0.0.1:$($b.Port)$($b.Path)/api/utils/env" -TimeoutSec 2 | Out-Null; $ok = $true } catch { Start-Sleep -Milliseconds 300 }
    }
    if (-not $ok) { throw "backend on port $($b.Port) did not start" }
  }
  $env:SUBSTORE_E2E_A = "http://127.0.0.1:$($backends[0].Port)$($backends[0].Path)"
  $env:SUBSTORE_E2E_B = "http://127.0.0.1:$($backends[1].Port)$($backends[1].Path)"
  Push-Location $root
  cargo test -p substore-vault-core --offline --test e2e_backend -- --nocapture
  $code = $LASTEXITCODE
  if ($code -eq 0) { node --test packages/shell-bridge/axios-e2e.test.mjs; $code = $LASTEXITCODE }
  Pop-Location
  exit $code
} finally {
  $procs | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
}
