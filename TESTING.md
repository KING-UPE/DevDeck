# Before a release

The automated tests cover the engine and the screens' logic. These are the things only a person can check. It takes about 20 minutes.

## On the computer

1. **Install over the version before.** Your folders and projects are still there.
2. **First run** (on a computer without DevDeck, or with `DEVDECK_DATA_DIR` set to an empty folder). Choose a folder. Every project in it appears, with the right kind.
3. **Start a project whose packages are not installed.** They are installed, then it runs, and **Open** shows its page.
4. **Start two projects that use the same port.** The second one names the first, and its button stops the first and starts the second.
5. **Remove a project's `.env`** (keep the `.env.example`) and start it. The button creates the file and starts.
6. **Quit from the tray while something runs.** Nothing is left on its port. Open DevDeck again: it offers to start the same projects.
7. **Close the window.** Projects keep running, and a crash shows a notification.
8. **Ports.** Start a server in a normal terminal. It shows up and can be stopped.
9. Try both appearances, and make the window as small as it goes.

## On a phone

Windows asks about the firewall the first time phone access is switched on. Allow **private networks**, or the phone cannot connect.

1. Scan the code with the camera. The projects appear without installing anything.
2. Start, stop and open one. Read its output, and answer a script that asks something.
3. Lock the phone for a minute, then unlock it. The list catches up by itself.
4. Edit a file in a plain HTML or PHP project. The page on the phone reloads.
5. Install the Android app and connect with the address and code. **Open** uses the phone's browser.
6. Switch on **Reach it from anywhere**, turn off Wi-Fi on the phone, and open a project.

## Sharing and the account

1. Share a project and open the link in a private window. Only that project shows.
2. Stop sharing, and reload the link. It must no longer open. If it does, do not release.
3. Sign in on the computer and in the Android app with the same account. The computer shows as online.

Emails for new accounts come from Supabase's built-in sender, which allows only a few each hour for everyone together. Set up an SMTP sender before inviting people. See [cloud/README.md](cloud/README.md).

## Release

1. Set the same version in `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `mobile/package.json`, `mobile/src-tauri/tauri.conf.json` and `mobile/src-tauri/Cargo.toml`.
2. Push a tag such as `v2.0.0`. The workflows build every installer and the Android app, and publish the release.
3. When the files are up, put their names and sizes in `site/src/release.json`, then run `node site/build.mjs` and `node site/check.mjs --online`.
4. Publish the website after the release, not before it.

The Android app is signed with a key made for that one build unless `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD` and `ANDROID_KEYSTORE_PASSWORD` are set as repository secrets. Without them, an update cannot install over the version before it.

Macs with an Intel processor have no build.
