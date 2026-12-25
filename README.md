# gistui

[![CI](https://github.com/akunzai/gistui/actions/workflows/ci.yml/badge.svg)](https://github.com/akunzai/gistui/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/akunzai/gistui/graph/badge.svg)](https://codecov.io/gh/akunzai/gistui)
[![crates.io](https://badgen.net/crates/v/gistui)](https://crates.io/crates/gistui)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

Browse, compare, and manage your GitHub Gists in the terminal.

`gistui` puts your gists next to the files in your working directory and ranks
one list against the other, so you can resolve the difference in place — read
the diff, upload, download, or sync a pinned pair. No existing file is
overwritten without its diff and a `y`/`n` first.

`gh gist` is non-interactive, and a browser tab cannot see the file you are
editing. gistui runs on the GitHub CLI (`gh`), stores no token of its own, and
works against what is actually on disk where you launch it.

![gistui demo](https://raw.githubusercontent.com/akunzai/gistui/main/website/demo.gif)

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/akunzai/gistui/main/install.sh | bash
```

Homebrew, Scoop, crates.io, mise, the Windows PowerShell installer, building
from source, and self-upgrade (`gistui --upgrade`) are in
[docs/INSTALL.md](docs/INSTALL.md).

You also need [`gh`](https://cli.github.com) on your `PATH` and signed in with
`gh auth login` — gistui shells out to it at runtime, wherever you run it.

## Quick start

```bash
cd ~/dotfiles
gistui
```

`Tab` switches panes, `j`/`k` move, `Enter` opens the diff, `u` uploads and `d`
downloads, `p` pins the pair, and `q` quits. Press `?` on any screen for its
full keymap, `;` for a menu of what is valid right now, and `Ctrl+p` for the
command palette. The mouse works by default, key hints included: click one to press it. `gistui --help` lists the flags.

When each side has changes to keep, the diff shows Local on the left and Gist
on the right. Copy individual hunks in either direction, undo staged copies,
then preview and save the changed sides. Unselected differences stay in place;
changes made outside gistui stop the save. When either file changes while the
diff is open, `R` reloads both sides in place. See `?` in the diff for the keys.

`g` opens the gist manager. `R` there re-reads your gists after a change on
github.com. In a gist's detail, `V` opens a secret gist's edit page, where
GitHub makes it public. GitHub offers no API for that change and cannot make a
public gist secret again.

## Docs

- [Releases](https://github.com/akunzai/gistui/releases) — version history and release notes.
- [Keys and screens](https://akunzai.github.io/gistui/) — the keymap, and what each screen shows.
- [Install](docs/INSTALL.md) — every install path, and self-upgrade.
- [Safety](docs/SAFETY.md) — what confirms, and what is never overwritten silently.
- [Configuration](config.example.toml) — every config field, with its default.
- [Design](docs/agents/design.md) — the principles the UI and these docs follow.
- [Contributing](CONTRIBUTING.md) — setup and the verification gate.
