# Contributing

Thanks for helping. ShiftEsc is a small project with one maintainer (Samuel, [@Github-Samuel](https://github.com/Github-Samuel)), so small, focused changes are the easiest to review.

For anything bigger than a bug fix, open an issue first and say what you plan to do. For security problems, see [SECURITY.md](SECURITY.md) and do not open a public issue.

ShiftEsc is released under the [MIT licence](LICENSE). Contributions are accepted under the same licence.

## What you need

- Windows 10 or 11. ShiftEsc is Windows only.
- [Rust](https://rustup.rs), stable, with the `rustfmt` and `clippy` components: `rustup component add rustfmt clippy`.
- [Node](https://nodejs.org) 22 or newer, and [pnpm](https://pnpm.io) 10.
- WebView2. It is part of Windows 11. On Windows 10, install the Evergreen runtime from Microsoft.
- A C toolchain for Rust. Either works:
  - **MSVC** (the Rust default): Visual Studio Build Tools with "Desktop development with C++". CI uses this.
  - **GNU**: the `stable-x86_64-pc-windows-gnu` toolchain with WinLibs MinGW. `build.ps1` puts MinGW on PATH if it was installed with winget.

## Build and run

```powershell
pnpm install
.\build.ps1 monitor -Dev     # run with hot reload
.\build.ps1 monitor          # release build -> target\release\shiftesc.exe
```

`build.ps1` caps cargo at 8 jobs. Set `CARGO_BUILD_JOBS` to change that.

Always make the release exe through `build.ps1` or `pnpm tauri build`. A plain `cargo build --release` produces an exe that points at the dev server.

To build the installer as well, run this from `apps\monitor`:

```powershell
pnpm tauri build             # -> target\release\bundle\nsis\
```

Some features only work when ShiftEsc runs as administrator: standby and file cache cleans, starting and stopping services, scheduled-task startup entries, and replacing Task Manager. If you change one of those, test it elevated and say so in the pull request.

## Layout

| | |
|---|---|
| `apps/monitor` | ShiftEsc. `src-tauri/src` is the Rust side, `src` is the SolidJS window. |
| `apps/monitor/src-tauri/tauri.conf.json` | App name, version and installer settings. |
| `apps/files` | A file manager built on the same base. It is not part of the ShiftEsc release. |
| `crates/common` | Rust shared by both apps. |
| `shared` | Design tokens and base CSS shared by both apps. |
| `tools/bench.ps1` | The benchmark script behind the figures in the README. |
| `.github/workflows` | `ci.yml` runs the checks below. `release.yml` builds a draft release when a `v*` tag is pushed. |

## Checks

CI runs these on every push to `main` and every pull request, on Windows. Run them before you open a pull request. All commands are from the repository root.

```powershell
pnpm install --frozen-lockfile
pnpm --dir apps/monitor build                             # the Rust checks need the built frontend

cargo fmt --all -- --check
cargo clippy -p shiftesc --all-targets -- -D warnings
cargo test -p shiftesc

pnpm --dir apps/monitor exec tsc --noEmit
pnpm --dir apps/monitor test
pnpm --dir apps/monitor format:check
```

The frontend build has to come first. Tauri reads `apps/monitor/dist` at compile time, and clippy and the tests fail without it.

To fix formatting instead of only checking it, run `cargo fmt --all` and `pnpm --dir apps/monitor exec prettier --write .`.

## Code style

**Rust**

- Formatted with rustfmt, using the `rustfmt.toml` in the root. Lines are long on purpose (160 columns). Do not reformat with other settings.
- Clippy clean, with warnings as errors. Fix the warning. If an `#[allow]` is really needed, put it on the smallest item and say why in a comment.
- Commands return `Result<_, String>`, and the error text is shown to the user. Write it as a plain sentence they can act on.
- Every `unsafe` block that calls Windows should be small. Say in a comment what layout or lifetime it relies on, when that is not obvious.
- ShiftEsc is meant to be cheap to run. Do not add work to the once-a-second sampler without measuring it with `tools/bench.ps1`.
- Think twice before adding a dependency. The exe is small and should stay small. ShiftEsc makes no network calls, so do not add a crate that does.

**TypeScript**

- Formatted with prettier.
- `strict` is on and stays on. No `any`, and no `@ts-ignore` without a comment that says why.
- SolidJS, not React: components run once, and signals do the updating.

**Text in the UI**

Write the way the existing UI does: plain English, short, and from the user's side.

- Say what a thing does, not what it is called inside Windows. "Memory apps hold but are not using", not "working set trim".
- No jargon where a common word exists: "processor" not "CPU", "graphics card" not "GPU", "start with Windows" not "autostart".
- Sentence case. No exclamation marks.
- Anything that removes or changes something says exactly what will happen, and what will not.

## Destructive actions

ShiftEsc can delete files, end processes and change services, sometimes as administrator. These rules apply to any code that does one of those.

1. **Ask first.** Anything that deletes, ends a process, or changes a service, a startup entry or a system setting must have a confirmation in the UI. The confirmation names what will be affected and how much. The only exceptions are actions the user set up to run by themselves, such as a scheduled clean, and the "ask before ending a task" setting the user can turn off.
2. **Test on a temp folder.** Code that deletes or moves files must have a test that builds its own folder under the system temp directory, runs on that, and checks both what was removed and what was left. Tests never touch real user data, real browser profiles or real services.
3. **Stay inside the lines.** Deleting code works from a fixed list of folders and checks every path against it. It does not follow links or junctions out of those folders. The folders on the "never delete" list stay protected.
4. **Prefer what can be undone.** Send user files to the Recycle Bin where that is possible. Turning a startup entry off keeps it installed.
5. **Fail safe.** If something cannot be read or checked, skip it and report it. Do not guess.

## Commits and pull requests

- One change per pull request. Keep refactors apart from behaviour changes.
- Commit messages use conventional commits: `type(scope): lowercase phrase`, for example `fix(cleaner): keep cookies for listed sites`.
- Fill in the pull request template: what changed, how it was tested, and the checks you ran.
- Add a line to `CHANGELOG.md` if a user would notice the change.

## Releases

Releases are made by the maintainer. The version lives in `apps/monitor/src-tauri/tauri.conf.json`. Pushing a tag `v<version>` that matches it runs `release.yml`, which builds the installer and the portable exe, writes `SHA256SUMS.txt`, and creates a draft release.
