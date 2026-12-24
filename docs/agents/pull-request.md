# Pull requests

Write pull request titles, descriptions, and comments in **English**. Commit messages are
English too — Conventional Commits, imperative, subject under 72 characters.

[`.github/PULL_REQUEST_TEMPLATE.md`](../../.github/PULL_REQUEST_TEMPLATE.md) is authoritative
on structure; what follows adds what it does not say. Release-note labels and milestones
live in [`conventions.md`](conventions.md).

## Preparing

- Work from a feature branch, `feat/<topic>` or `fix/issue-<n>`.
- Title carries **no** Conventional Commit prefix. Commit subjects do; the title reads as a
  plain sentence naming the change, because release notes group by label, not by prefix.
- Link the issue in the template's Related Issues section (`Closes #<n>`). If there is no
  tracked issue, drop the section — never leave an unlinked `Closes #` or empty issue marker.
- **Open a pull request, draft included, only when asked.**
- A request built on another one that has not merged yet targets that
  request's branch, says in its opening which request merges first, and is
  retargeted to the default branch once that one merges.

## Description shape

In this order, so a reviewer finds each part in the same place:

1. A plain-language opening, without a heading: what changed and why, as a reviewer who did
   not write it would need it.
2. A visual GitHub renders inline, chosen by what changed:

   | Change | Visual |
   | --- | --- |
   | Screen, row/column layout, or mark vocabulary | Before/after stills |
   | Multi-step key or mouse interaction | Short recording |
   | State transition or background job lifecycle | Mermaid `flowchart` / `stateDiagram` |
   | `gh` call sequence | Mermaid `sequenceDiagram` |
   | Pure module or config only | None — test output instead |
   | Build, packaging or dependencies | None; a before/after inventory of the built output instead |

   Pair before with after. At most one diagram unless it is such a pair.

   In a Mermaid label, write a path parameter as `:id`, not `{id}` — `{}`
   opens a rhombus node and fails the parse — and break lines with `<br/>`,
   not `\n`, which is not a line break inside a quoted label.

   `--attach '<file>#<alt text>'` works on `gh pr create`, `edit`, and `comment`, and on the
   `gh issue` equivalents, so a visual can land after the request is open. `gh` is unpinned
   here, so `--help` carries the current limits. Stills come from `mise run demo`
   (`website/*.png`) or a one-off `tcut` recording. After opening the request,
   read the description back and check that no local path is left. Where capture is impossible,
   `<!-- screenshot pending: after -->` keeps the gap visible. What an attachment may hold is
   in [`verification.md`](verification.md).
3. The template's `## Risk`: the risk tier and its reason, and for some changes what covers
   the risk (Risk section, below).
4. The template's `## Verification`: what was verified and the result, in a few lines or one
   table, then what was not verified and why. The commands go in the trailer.
5. After the checklist, a collapsed technical trailer holding implementation
   notes, the commands behind the verification, and lessons learned. A
   recording or screenshot stays in the visual above, even when it is the
   verification evidence. Skip affected paths — the forge's own diff view
   already shows those.

**No personally identifiable information in any attachment**, whatever ends up attached. Gist
titles, filenames, and usernames from a real account count; the capture rules in
[`verification.md`](verification.md) say what to do instead.

## Risk section

### Risk tier

Every request has a `## Risk` section. Its first line is the tier and the
reason, set by what the change touches, not by who wrote it, such as
`**Low** — fixes a typo in
docs/agents/verification.md`. For most requests that line is
the whole section. With one
maintainer there is no second reviewer to give a higher tier a meaning.

| Tier | The change touches |
| --- | --- |
| Low | Documentation or tests only |
| Medium | Any other behaviour, any always-human path, or what a plain `git revert` would not undo, which also states what covers the risk |

**Always-human paths**: `.github/workflows/`, `.github/release.yml`, `install.sh`, `install.ps1` (users run them), `RELEASING.md`, and dependency versions (`Cargo.lock`). A change touching one is
never Low.

**Enforced by the forge**: nothing yet. There is no `CODEOWNERS`, and the
default branch's rules block only deletion and non-fast-forward pushes. The
tier names the risk; it does not add a required approval.

An agent's or bot's approval never counts as a person's. On a request an
agent wrote, the person who directed the agent is its accountable author.

### What covers the risk

Only when a plain `git revert` would not undo the change or an external
consumer is affected, add these three points under the tier line, not in a
section of their own. A known risk is mergeable when evidence and a
mitigation cover it:

- **Impact**: what could go wrong and who notices — which users, consumers, or
  downstream systems — and how soon.
- **Evidence**: the tests, CI jobs, smoke output, or staging check that
  exercise the risky path. Confirm a CI job actually ran on this change; a
  job skipped by a path filter is no evidence.
- **Mitigation**: what limits the damage — a backup and restore path, a
  feature flag, a staged rollout, or written confirmation from whoever runs
  an external dependency.

With neither evidence nor mitigation, say so and keep the request a draft.

## Tests land with the behaviour

- **Product logic** — everything under `src/`. A change here lands with its tests in the same
  request. Which module owns which test is in [`conventions.md`](conventions.md).
- **Exempt** — `docs/`, `*.md`, `.github/`, `mise.toml`, `scripts/`, and dependency bumps
  with no behaviour change.
- **The two seams** — `src/tui/run_loop.rs` and `src/gh/mod.rs` are not unit-tested by design.
  A change there says so in the description and names what covers it instead.

No coverage threshold — the CI `Coverage` job reports to Codecov for reference only and never gates. The reviewer judges whether the new behaviour is actually exercised.

## Review readiness

Nothing unverified enters review: `mise run check` passes, and a change touching `gh`
behaviour passes `cargo run -- --check` too. [`verification.md`](verification.md) holds both,
the paths that must be exercised rather than only tested, and the gaps worth declaring.

Verification is local, so a request opens ready rather than as a draft awaiting a pipeline.
The description's `## Verification` section states which paths were verified
and which were not, with the reason.
