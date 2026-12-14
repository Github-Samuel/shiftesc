# Changelog

All notable changes to ShiftEsc are listed here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - Unreleased

First version.

### Added

**Processes**

- Processes folded by app, or as a tree of what started what.
- Columns for processor, memory, graphics, disk, threads and PID. Sort by any column, filter by name or PID.
- End a process, a group or a whole tree. Suspend and resume. Set priority and efficiency mode.
- Details panel with the command line, working folder, what started it, graphics memory and open TCP connections.
- Show file location, properties, copy path or PID, search online.
- Select several with Ctrl and Shift.

**Performance**

- Live graphs for processor (with a graph per core), memory and page file, graphics card, disk and network.
- Graphics card temperature, fan speed and power draw on NVIDIA cards.
- The apps using each one most.
- History for the last 1, 6 and 24 hours, recorded from the tray too, with the heaviest apps over that time.

**Cleaner**

- Memory: five kinds of memory to free, by hand or when use passes a limit. A list of apps to leave alone.
- Junk files: Windows leftovers and app caches by kind, each with an explanation. Folders never to delete. Can run weekly or when the drive runs low.
- Browsers: cache, cookies, history and download list for Chrome, Edge, Brave, Vivaldi, Opera, Opera GX and Firefox. Cookies for the sites you list are kept. Bookmarks and saved passwords are never touched.
- Disk space: folders by size, largest files, and a duplicate finder. Deletes go to the Recycle Bin.
- Programs: installed programs with sizes, search and uninstall.

**Automation**

- Game mode: freezes the apps you pick, frees memory and can switch to the High performance power plan. Everything is undone when it ends. It can start and end with the games you list.
- Alerts for processor, memory, one app and graphics card temperature, as Windows notifications.
- Rules to always run an app at a set priority or in efficiency mode.

**Startup and Services**

- Startup entries from the registry, the Startup folders and scheduled tasks, with a switch each. Startup impact when run as administrator.
- Every service with its state and start type. Start, stop, restart, and change how a service starts.

**Tray, mini monitor and settings**

- Tray icon with live figures in its tooltip, and a menu to open, show the mini monitor, free memory, switch game mode and quit.
- Mini monitor strip that stays on top.
- Dark, light or system theme. Fast, normal or slow updates, and pause.
- Keep on top, close to the tray, start with Windows, open where you left off, ask before ending a task, open instead of Task Manager, restart as administrator.
- Keyboard shortcuts for tabs, filter, free memory, pause, details and ending what is selected.

**Safety**

- Processes Windows depends on cannot be ended or frozen.
- Game mode writes down what it froze, so a crash cannot leave apps frozen or the power plan changed.
- Cleaners only delete inside real folders of this user, Windows or ProgramData, and never through a link or junction.
- Settings are saved in one step, and a damaged settings file is set aside instead of overwritten.
- The window runs under a content security policy and can only show ShiftEsc's own pages.
- A log file for what fails while no window is open.
- The uninstaller gives Task Manager back and removes the start-with-Windows entry.

[0.1.0]: https://github.com/Github-Samuel/shiftesc/releases/tag/v0.1.0
