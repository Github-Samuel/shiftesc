<div align="center">

# ShiftEsc

<img width="960" alt="ShiftEsc: the Processes tab with live processor, memory, graphics, disk and network graphs over a process list, and the mini monitor strip" src="docs/previews/banner.webp">

![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-F0B44C?style=for-the-badge&labelColor=1B1E23)
![Built with](https://img.shields.io/badge/Rust%20%2B%20Tauri%202-SolidJS-7FA6D9?style=for-the-badge&labelColor=1B1E23)
![Licence](https://img.shields.io/badge/Licence-MIT-9FD47F?style=for-the-badge&labelColor=1B1E23)

[**Benchmarks**](#benchmarks) · [**What it does**](#what-it-does) · [**Every feature**](#everything-it-does) · [**Install**](#install) · [**Safety**](#safety) · [**Status**](#status) · [**Build**](#build)

</div>

---

ShiftEsc is a task manager for Windows. It shows what is running and what it costs, like the built-in one, and it also frees memory, cleans junk files and browser data, finds what fills a disk, freezes background apps while you play, and controls what starts with Windows.

It is one 9.2 MB exe, or a 3 MB installer. With its window open it uses about a fifth of the processor time Windows Task Manager does. Closed to the tray it has no window and no WebView, and uses almost nothing.

## Benchmarks

<p align="center"><a href="docs/previews/benchmark.webp"><img src="docs/previews/benchmark.webp" alt="ShiftEsc against Windows Task Manager: 4.8% against 23.3% of one core with the window open, 0.3% against 20.8% out of the way, 151 MB against 128 MB of memory open, 6 MB against 127 MB out of the way" width="960" /></a></p>

| | ShiftEsc | Windows Task Manager | |
|---|---|---|---|
| **Processor time, window open** (% of one core) | **4.8%** | 23.3% | 4.8 times less |
| **Processor time, out of the way** (% of one core) | **0.3%** in the tray | 20.8% minimised | about 60 times less |
| **Memory, window open** | 151 MB | **128 MB** | Task Manager uses 15% less |
| **Memory, out of the way** | **6 MB** in the tray | 127 MB minimised | about 20 times less |

Task Manager wins on memory with the window open: ShiftEsc's window is a WebView2 page, and that costs about 150 MB while it is showing.

### How it was measured

- **Machine:** Ryzen 9 9950X (16 cores, 32 threads), 32 GB, RTX 5070 Ti, Windows 11, about 500 processes, with a game running. Measured on 14 December 2026. Task Manager version 10.0.26100.10248.
- **Both apps** on their Processes tab, updating once a second, not minimised, mostly covered by other windows. ShiftEsc normally stops drawing when it is fully covered; that was switched off for these runs, so its figure is for a window that keeps drawing.
- **Processor time** is kernel plus user time, summed over every process the app starts (for ShiftEsc, the exe and its WebView2 children), over a 60-second run (40 seconds for the tray). 100% is one whole core. On this machine 23% of one core is 0.7% of the whole processor.
- **Memory** is the private working set of the same processes, averaged over samples taken every 10 seconds.
- **Runs:** ShiftEsc open 4.85% and 4.83%; its first minute after launch was 9.5%. Task Manager open 23.3% (an earlier run whose window state was not checked gave 25.2%), minimised 20.8%.
- One machine and a handful of runs. Treat the ratios as rough.

The script is [`tools/bench.ps1`](tools/bench.ps1): `.\tools\bench.ps1 -Name Taskmgr.exe -Seconds 60`.

### Why it is cheaper

- All processes are read with one `NtQuerySystemInformation` call per sample. No handle is opened per process.
- Names and paths are sent to the window once per process, not every second.
- The sampler stops sending to a window that is hidden or fully covered.
- Graphics card sensors are read in-process through `nvml.dll`, with no `nvidia-smi` spawns.
- Closing to the tray destroys the window. Opening it again takes about 0.4 seconds.

## What it does

### Processes

<p align="center"><a href="docs/previews/01-processes.webp"><img src="docs/previews/01-processes.webp" alt="The Processes tab: live graphs on top, processes folded by app underneath with processor, memory, graphics and disk columns" width="960" /></a></p>

Processes folded by app or shown as a tree, with processor, memory, graphics, disk and thread columns. Select several to end, suspend or resume them. Set priority or efficiency mode per process. The details panel shows the command line, working folder, what started it and its open connections.

### Performance

<p align="center"><a href="docs/previews/02-performance.webp"><img src="docs/previews/02-performance.webp" alt="The Performance tab on the graphics card: use, memory, temperature, fan, power draw and the processes using it most" width="960" /></a></p>

Live graphs for processor, memory, graphics, disk and network, each with the apps using it most. History for the last 1, 6 and 24 hours is kept between runs. Temperature, fan speed and power draw are shown for NVIDIA cards.

### Cleaner

<p align="center"><a href="docs/previews/03-cleaner.webp"><img src="docs/previews/03-cleaner.webp" alt="The Cleaner: the Memory page with what to free, and the Junk files page listing temporary files, caches and crash dumps with their sizes" width="960" /></a></p>

| | |
|---|---|
| **Memory** | Frees memory apps hold but are not using, by hand or when use passes a limit you set. You choose which apps are left alone. |
| **Junk files** | Windows and app leftovers by kind, each with an explanation and a list of folders never to delete. Can run weekly or when the system drive runs low. |
| **Browsers** | Cache, cookies, history and download lists per browser. Cookies for the sites you list are kept, so you stay signed in. Bookmarks and passwords are never touched. |
| **Disk space** | Folder sizes, the largest files, and a duplicate finder. Deletes go to the Recycle Bin. |
| **Programs** | Installed programs with their sizes, and uninstall. |

There is no registry cleaner, on purpose.

### Automation

<p align="center"><a href="docs/previews/04-automation.webp"><img src="docs/previews/04-automation.webp" alt="The Automation tab: game mode with apps to freeze and games that start it, and alerts for processor, memory, one app and graphics card temperature" width="960" /></a></p>

Game mode suspends the apps you pick, frees memory and can switch to the High performance power plan, then puts everything back when it ends. It can start by itself when one of your games does. Alerts fire when the processor, memory, a single app or the graphics card temperature stays over a limit. Priority and efficiency rules apply every time an app starts.

### Startup and Services

<p align="center"><a href="docs/previews/05-startup-services.webp"><img src="docs/previews/05-startup-services.webp" alt="The Startup tab with a switch per app, and the Services tab with each service's state and start type" width="960" /></a></p>

Startup apps from the registry and the Startup folders, with a switch each; turning one off keeps it installed. Scheduled-task entries and startup impact show when ShiftEsc runs as administrator. Services are listed with their state and start type.

### Everything it does

<p align="center"><a href="docs/previews/features.webp"><img src="docs/previews/features.webp" alt="Every ShiftEsc feature, grouped: Processes, Startup, Performance, Automation, Services, Cleaner and the tray, mini monitor and settings" width="960" /></a></p>

| | |
|---|---|
| **Processes** | Folded by app or as a tree of what started what · processor, memory, graphics, disk, threads and PID columns you choose · sort by any column, filter by name or PID · end a process, a group or a whole tree · suspend and resume · priority · efficiency mode · details panel (command line, working folder, started by, graphics memory, open TCP connections) · show file location, properties, copy path or PID, search online · multi-select with Ctrl and Shift |
| **Performance** | Processor with a graph per core · memory with page file · graphics card use, memory, temperature, fan and power draw · disk read and write · network down and up · the apps using each one most · live, 1 hour, 6 hour and 24 hour graphs · history recorded from the tray too · heaviest apps over the recorded time |
| **Cleaner: memory** | Five kinds to free: memory apps hold but are not using, Windows' file cache, changes waiting to be saved, the least useful standby memory, all standby memory · free by itself when use passes a limit, with a minimum gap · apps the Cleaner leaves alone |
| **Cleaner: junk files** | Temporary files, Windows temporary files, thumbnail cache, crash dumps and error reports, shader caches, old Windows logs, Windows Update downloads, update sharing cache, Recycle Bin · app caches for Discord, Steam, Spotify, Teams, Epic Games Launcher, Visual Studio Code and Slack · "What is it" on every kind · folders never to delete · clean weekly or when the drive runs low |
| **Cleaner: browsers** | Chrome, Edge, Brave, Vivaldi, Opera, Opera GX and Firefox · cache, cookies, history and download list per browser · stay signed in to the sites you list · bookmarks and saved passwords never touched |
| **Cleaner: disk space** | Folders by size for a drive or one folder · largest files · duplicate finder with a minimum size · deletes go to the Recycle Bin |
| **Cleaner: programs** | Installed programs with sizes · search by name or publisher · uninstall |
| **Automation** | Game mode: freeze chosen apps, free memory, switch to the High performance power plan, all undone when it ends · starts and ends with the games you list · alerts for processor, memory, one app and graphics card temperature, as Windows notifications · always run an app at a set priority · always keep an app in efficiency mode |
| **Startup** | Entries from the registry, the Startup folders and scheduled tasks · a switch per app · startup impact (as administrator) · copy the command, show the file |
| **Services** | Every service with state and start type · start, stop and restart · change how a service starts · filter, running only or all |
| **Tray and mini monitor** | Tray icon with live figures in its tooltip · tray menu: open, mini monitor, free memory, game mode on or off, quit · mini monitor strip that stays on top |
| **Settings** | Dark, light or system theme · fast, normal and slow updates, and pause · keep on top · close to the tray · start with Windows · open where you left off · ask before ending a task · open instead of Task Manager · restart as administrator |
| **Keys** | Ctrl+1 to Ctrl+7 switch tab · Ctrl+F filter · Ctrl+M free memory · Space pause · Enter details · Delete end what is selected · arrows, Home and End move through the list |

## Install

Download from [Releases](https://github.com/Github-Samuel/shiftesc/releases):

- **`ShiftEsc_x.y.z_x64-setup.exe`**: the installer. It installs for all users, into Program Files, and asks for administrator rights to do so.
- **`ShiftEsc_x.y.z_x64-portable.exe`**: the same app as one file. Run it from anywhere. "Open instead of Task Manager" is only offered by the installed copy.

`SHA256SUMS.txt` lists the checksum of each file. The files are not code-signed yet, so Windows SmartScreen will warn the first time you run one.

Needs Windows 10 or 11 with WebView2, which Windows 11 includes.

## Safety

ShiftEsc ends processes, deletes files and can run as administrator, so the parts that can do damage are built to refuse first:

- **Windows' own processes are off limits.** Ending or freezing a process Windows marks as critical is refused, as are the kernel's and ShiftEsc itself.
- **Game mode cannot leave apps frozen.** What it froze and the power plan it changed are written to disk while it is on. If ShiftEsc crashes or is killed, the next start, or the crash handler itself, puts everything back.
- **Deletes stay in known folders.** The junk cleaner deletes only from a fixed list of kinds, never follows links or junctions, and skips anything under a folder you marked "never delete". The disk-space page moves files to the Recycle Bin.
- **Browser cleans never touch bookmarks or saved passwords.**
- **Settings are saved in one step.** A crash or power cut mid-save leaves the old file, not half of a new one. A damaged file is set aside, not overwritten.
- **The window can only show ShiftEsc's own pages** and runs under a content security policy with no remote or inline script. Every command it can send is checked again on the Rust side.
- **Nothing is started through a shell.** Uninstallers are started directly. As administrator, ShiftEsc refuses to run an uninstall command that only your own account registered, or one whose path is ambiguous.
- **Replacing Task Manager is only offered from Program Files**, where other programs cannot swap the file. If the app has moved, it corrects the entry at the next start, and the uninstaller gives Task Manager back before removing anything.
- **No network use.** ShiftEsc makes no connections. "Search online" hands a web search to your default browser.
- **A log** of what failed while no window was open is kept at `%LOCALAPPDATA%\io.github.github-samuel.shiftesc\logs\shiftesc.log`.

Running any program as administrator from a folder other programs can write to is a risk ShiftEsc cannot remove. Use the installer if you plan to use the administrator features. To report a problem, see [SECURITY.md](SECURITY.md).

## Status

Version 0.1.0. The first release.

- **Tested on one machine.** Windows 11, one PC. The automated tests cover the cleaners, the process actions, settings and the installer hooks on temporary folders, not on real profiles.
- **Not yet run on real data:** the standby and file-cache memory cleans, starting and stopping services, replacing Task Manager, scheduled-task startup entries, the junk delete, the browser clean, uninstall, the scheduled junk clean and Windows notifications from alerts.
- **No per-app network use.** The details panel lists a process's connections instead.
- **Not code-signed.**

## Build

Needs Rust, Node with pnpm, and WebView2 (part of Windows 11).

```powershell
pnpm install
.\build.ps1 monitor          # release build -> target\release\shiftesc.exe
.\build.ps1 monitor -Dev     # run with hot reload
```

`build.ps1` targets the GNU Rust toolchain with WinLibs MinGW on PATH, and caps cargo at 8 jobs. Always build the release exe through it: a plain `cargo build --release` produces an exe that points at the dev server. `pnpm --dir apps/monitor tauri build` also makes the installer.

The checks CI runs on every push:

```powershell
cargo fmt --all -- --check
cargo clippy -p shiftesc --all-targets -- -D warnings
cargo test -p shiftesc
pnpm --dir apps/monitor exec tsc --noEmit
pnpm --dir apps/monitor test
pnpm format:check
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for how the code is laid out and what a change needs.

## Layout

| | |
|---|---|
| `apps/monitor/src-tauri/src` | ShiftEsc's Rust side. `sampler.rs` reads the machine each interval (`procs.rs`, `gpu.rs`, `net.rs`), `history.rs` keeps the day of graphs, `clean.rs`, `junk.rs`, `browsers.rs`, `finder.rs` and `programs.rs` are the Cleaner, `auto.rs` is game mode, alerts and rules, `startup.rs` and `services.rs` are those tabs, `actions.rs` and `system.rs` are what is done to processes and to Windows, `windows.rs` is the window, mini monitor and tray, `store.rs` and `log.rs` are settings files and the log. |
| `apps/monitor/src` | The SolidJS window: one file per tab in `tabs`, styles in `styles`, pure sorting and formatting in `rows.ts` and `format.ts` with their tests. |
| `apps/files` | A file manager built on the same base. Earlier work, not covered by this README. |
| `crates/common` | Rust shared by both apps. |
| `shared` | Design tokens and base CSS shared by both apps. |
| `tools/bench.ps1` | The benchmark script. |

## Licence

[MIT](LICENSE).
