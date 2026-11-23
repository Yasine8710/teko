$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..\src')
try {
  cargo fmt --all -- --check;              if ($LASTEXITCODE) { throw 'fmt' }
  cargo clippy --workspace --all-targets -- -D warnings; if ($LASTEXITCODE) { throw 'clippy' }
  cargo test --workspace;                  if ($LASTEXITCODE) { throw 'test' }
  Write-Host 'CHECK OK'
} finally { Pop-Location }
