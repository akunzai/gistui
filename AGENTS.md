# AGENTS.md

`gistui` is a Rust 2021 TUI for browsing, comparing, and managing GitHub Gists through `gh`.

## Pointers

- Product design — voice, product language, row/column layout, the mark vocabulary, README scope: `docs/agents/design.md`
- Architecture, state-machine, jobs, IO boundaries, safety seams, truncation, and GistFile constructors: `docs/agents/architecture.md`
- Agent-only contribution and release conventions: `docs/agents/conventions.md`
- Pull request shape, tests-land-with-behaviour paths, review readiness: `docs/agents/pull-request.md`
- Verification gate, commands, evidence, and known gaps: `docs/agents/verification.md`
- Human contribution flow: `CONTRIBUTING.md`
- Release runbook: `RELEASING.md`
- Configuration schema (metadata only): `config.example.toml`
- Issue tracker workflow: `docs/agents/issue-tracker.md`
- Triage labels: `docs/agents/triage-labels.md`
- Domain and ADR discovery: `docs/agents/domain.md`
- Terminal demo recording: use the `tcut` skill (declared in `.agents/skills.json`)
