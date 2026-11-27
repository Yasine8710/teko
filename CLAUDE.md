# Teko agent rules
- Start with AGENTS.md (state, layout, commands, traps). Another agent may be working in this repo: stage exact paths only.
- Code questions: `graphify query "<q>"` first (graph in graphify-out/, gitignored). Refresh after changes: `graphify update .`.
- Spec: knowledge/spec.md. Plans: knowledge/plans/. Read the relevant section, not the whole file.
- Cargo commands run in src/. Gate: scripts/check.ps1 must pass before each commit.
- Commits: one line, past tense, `<Action>: <What> (<Metrics>). <Details>.` No co-author trailer.
- Never send input to the owner's live desktop. UI tests use a dedicated test window.
- Edit Rust/JS with the Edit tool or Python, never PowerShell Set-Content (BOM, UTF-8 damage).
- Orbit lessons (spec section 4) are hard requirements.
