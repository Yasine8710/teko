$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..\src')
try {
  cargo fmt --all -- --check;              if ($LASTEXITCODE) { throw 'fmt' }
  cargo clippy --workspace --all-targets -- -D warnings; if ($LASTEXITCODE) { throw 'clippy' }
  cargo test --workspace;                  if ($LASTEXITCODE) { throw 'test' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_bubble.py'); if ($LASTEXITCODE) { throw 'ui' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_menu.py'); if ($LASTEXITCODE) { throw 'ui menu' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_settings.py'); if ($LASTEXITCODE) { throw 'ui settings' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_onboarding.py'); if ($LASTEXITCODE) { throw 'ui onboarding' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_chat.py'); if ($LASTEXITCODE) { throw 'ui chat' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_crash.py'); if ($LASTEXITCODE) { throw 'ui crash' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_region.py'); if ($LASTEXITCODE) { throw 'ui region' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_brook.py'); if ($LASTEXITCODE) { throw 'ui brook' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_i18n.py'); if ($LASTEXITCODE) { throw 'ui i18n' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_theme.py'); if ($LASTEXITCODE) { throw 'ui theme' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_convo.py'); if ($LASTEXITCODE) { throw 'ui convo' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_convo_adapters.py'); if ($LASTEXITCODE) { throw 'ui convo adapters' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_meeting.py'); if ($LASTEXITCODE) { throw 'ui meeting' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_guide.py'); if ($LASTEXITCODE) { throw 'ui guide' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_drop.py'); if ($LASTEXITCODE) { throw 'ui drop' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_a11y.py'); if ($LASTEXITCODE) { throw 'ui a11y' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_agent.py'); if ($LASTEXITCODE) { throw 'ui agent' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_along.py'); if ($LASTEXITCODE) { throw 'ui along' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_finder.py'); if ($LASTEXITCODE) { throw 'ui finder' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_sheet.py'); if ($LASTEXITCODE) { throw 'ui sheet' }
  python (Join-Path $PSScriptRoot '..\tests\ui\test_whatsnew.py'); if ($LASTEXITCODE) { throw 'ui whatsnew' }
  Write-Host 'CHECK OK'
} finally { Pop-Location }
