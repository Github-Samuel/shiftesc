# Security

ShiftEsc can run as administrator. It ends processes, deletes files, changes startup entries and services, and reads browser profiles. A bug in any of those can do real damage, so security reports are taken seriously.

## Supported versions

Only the latest release gets fixes. If you are on an older version, update first and check the problem is still there.

## Reporting a problem

Report it privately through GitHub:

1. Open the [Security tab](https://github.com/Github-Samuel/shiftesc/security) of the repository.
2. Click **Report a vulnerability**.
3. Say what the problem is, how to reproduce it, the ShiftEsc version, the Windows version, and whether ShiftEsc was running as administrator.

Do not open a public issue for a security problem, and do not post the details anywhere public until a fix is out.

ShiftEsc is maintained by one person (Samuel, [@Github-Samuel](https://github.com/Github-Samuel)). You will get an answer as soon as possible, but there is no guaranteed response time.

## What is in scope

Anything that lets ShiftEsc do more than the person using it asked for. For example:

- **Running as administrator.** Any way for a program without administrator rights to make an elevated ShiftEsc run code, write a file, change the registry or change a service on its behalf. This includes the "restart as administrator" and "open instead of Task Manager" settings.
- **Deleting files.** The junk cleaner, the browser cleaner, the disk space tools and the duplicate finder deleting something outside the folders they are meant to touch. For example by following a link or junction placed in a temp folder, or through a crafted file name.
- **Ending, suspending or changing processes.** ShiftEsc acting on a process the user did not pick.
- **Startup entries, scheduled tasks and services.** A crafted entry name, command or path that makes ShiftEsc run or change something other than what it shows.
- **Programs.** The uninstall command of an installed program is read from the registry and run when the user asks to uninstall. Ways to make ShiftEsc run a command the user did not choose are in scope.
- **Browser profiles.** ShiftEsc reads and deletes cache, cookies, history and download lists in browser profile folders. Removing bookmarks or saved passwords, or data leaving the profile in any way, is in scope.
- **Its own files.** Tampering with ShiftEsc's settings or history files to make it do any of the above.
- **The window.** Text from the system (process names, command lines, paths, service names) being run as script or markup in the window instead of shown as text.
- **The installer and release files.** A release file that does not match its entry in `SHA256SUMS.txt`, or a problem in how the installer is built.

## What is out of scope

- Things an administrator can already do without ShiftEsc. ShiftEsc running as administrator is expected to end protected processes and change services when asked.
- Problems that need the attacker to already be an administrator on the machine.
- Bugs in Windows, WebView2, Tauri or another dependency that ShiftEsc does not make worse. Report those to their own projects.
- Antivirus warnings on the exe. The releases are not code signed yet, so SmartScreen and some antivirus tools warn about them.

## Known limits

These are understood and not yet closed. Reports that go beyond them are welcome.

- **The portable exe, run as administrator from a folder other programs can write to.** Another program running as you could replace the exe, or put a library beside it, and gain administrator rights the next time you elevate it. This is true of any portable program. The installer puts ShiftEsc in Program Files, where that is not possible. "Open instead of Task Manager" is refused outside Program Files for the same reason.
- **ShiftEsc's own settings files are yours to write, so other programs running as you can write them too.** Game mode's list of apps to freeze, the priority rules and the cleaning schedule are read from them. When ShiftEsc runs as administrator, a program that edited those files could have it freeze or slow processes it could not touch itself. Processes Windows marks as critical are refused, and the junk cleaner only deletes from its fixed list of folders.
- **The WebView2 profile is shared** between a normal and an elevated run of ShiftEsc.

## What ShiftEsc does not do

- **It does not use the network.** The Rust code contains no HTTP client and opens no sockets. There is no telemetry, no update check, no account and no crash upload.
- **One exception, and it is your browser, not ShiftEsc.** "Search online" on a process opens a Google search for the process name in your default browser. It only happens when you click it. ShiftEsc only hands `https://` links to the browser.
- The connections shown in the details panel and the network graphs are read from Windows. ShiftEsc does not open connections to measure them.
- The window is a WebView2 page that loads only files built into the exe. WebView2 is a Microsoft component and is not controlled by ShiftEsc.
- The installer may download the WebView2 runtime from Microsoft if the PC does not have it. Windows 11 already includes it.
- It does not clean or "fix" the registry. It writes to the registry only to turn startup entries on or off, and for two settings you switch on yourself: start with Windows, and open instead of Task Manager.
- It does not touch bookmarks or saved passwords.

If you find ShiftEsc doing any of these, that is a security bug. Please report it.
