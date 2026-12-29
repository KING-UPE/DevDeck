<div align="center">
  <img src="src/assets/logo.png" alt="DevDeck logo" width="96" />
  <h1>DevDeck</h1>
  <p><strong>Press Start. It runs, or it tells you why.</strong></p>
  <p>
    <a href="https://king-upe.github.io/DevDeck/">Website</a> ·
    <a href="https://king-upe.github.io/DevDeck/download.html">Download</a> ·
    <a href="https://king-upe.github.io/DevDeck/help.html">Help</a>
  </p>
</div>

![DevDeck with two projects running](docs/assets/img/home-light.webp)

DevDeck is a free desktop app for Windows, macOS and Linux. It finds the projects on your computer, works out how each one starts, and gives them all the same button. When one does not start, it reads the output, says what is wrong in a sentence and offers the fix.

## What it does

- **One Start for everything.** Node.js, PHP, Python, Ruby, Go, Rust, Java, .NET, Flutter, Docker and plain HTML. Packages that are missing are installed first.
- **Says why it failed.** A taken port, a missing tool, a missing `.env`, an old Node.js. Where there is a fix, it is a button.
- **Picks up where you left off.** After a restart, one button starts what was running.
- **Shows every port.** Including the servers a closed terminal or an AI agent left behind, and stops them.
- **Points out work at risk.** Commits and files that exist only on this computer.
- **Works from your phone.** Scan a code, then start, stop and open the same projects. There is an Android app, and a page for every other phone.
- **Shares a running project.** A link for a client, for as long as you want it.
- **Keyboard first.** `Ctrl K` finds, starts and opens anything.

No account is needed, and nothing is tracked.

## Install

Get it from the [download page](https://king-upe.github.io/DevDeck/download.html) or from [Releases](https://github.com/KING-UPE/DevDeck/releases/latest).

The installers are not signed with a paid certificate, so your computer warns you the first time:

- **Windows:** choose **More info**, then **Run anyway**.
- **macOS:** open **System Settings**, **Privacy & Security**, and choose **Open Anyway**.
- **Linux:** allow the AppImage to run as a program (`chmod +x`), then open it.

## Work on DevDeck

You need [Node.js](https://nodejs.org) 22 or newer and [Rust](https://rustup.rs), plus [Tauri's requirements](https://tauri.app/start/prerequisites/) for your system.

```bash
npm install
npm run dev      # the app
npm run ui       # only the screens, in a browser, with sample projects
npm run build    # installers for this computer
```

A development copy can run beside the installed one, with its own data and port:

```bash
DEVDECK_DATA_DIR=/tmp/devdeck DEVDECK_PORT=7431 DEVDECK_HOST=127.0.0.1 npm run dev
```

### Where things are

| Folder | What it is |
| --- | --- |
| `src/` | The screens. Plain HTML, CSS and JavaScript modules, with no build step |
| `src-tauri/src/` | The engine, in Rust: finding projects, running them, reading failures, ports, phone access |
| `mobile/` | The phone app. The same files are served to phones that use the browser |
| `site/` | The website's source. `node site/build.mjs` writes `docs/`, which GitHub Pages serves |
| `cloud/` | Database setup for the optional account |

The engine starts at [`engine.rs`](src-tauri/src/engine.rs). What it can recognise in a failure is in [`diagnose.rs`](src-tauri/src/diagnose.rs), and each rule there has a test beside it: that is the best place for a first contribution.

### Tests

```bash
npm test                              # the screens
cd src-tauri && cargo test --lib      # the engine
node site/build.mjs && node site/check.mjs
```

[TESTING.md](TESTING.md) lists what has to be tried by hand before a release.

### The Android app

```powershell
cd mobile
.\build-apk.ps1
```

It needs the Android SDK with an NDK, and Java 17 or newer.

## Licence

[MIT](LICENSE)
