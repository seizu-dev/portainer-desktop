# Portainer Desktop

English | [日本語](README.ja.md)

A small Windows desktop app that runs [Portainer CE](https://www.portainer.io/) on the Docker engine inside WSL **only while the app is open**, and signs you in automatically.

Open the app and Portainer starts. Close it and the Portainer container is stopped and removed. Your Portainer data stays in a Docker volume.

> [!NOTE]
> This is an unofficial project. It is not affiliated with or endorsed by Portainer.io. "Portainer" is a trademark of its respective owner.
>
> The app's UI (menus, splash screen, settings) is currently in Japanese only. The Portainer UI itself is unchanged.

## Features

- Starts Portainer CE in WSL's Docker when the app launches and stops it on exit
- Pulls the image automatically on first run, with progress on the splash screen
- Signs in to Portainer automatically. The admin password is generated on first run and kept in Windows Credential Manager
- Publishes Portainer only on `127.0.0.1`, on a free port chosen at each launch
- Cleans up a container left behind by a crash on the next launch
- Settings window for the WSL distribution, image, container name and data volume
- Single instance: launching it again brings the existing window to the front

## Requirements

- Windows 11 (tested). Windows 10 may work but has not been tested
- WSL 2 with a Linux distribution where the Docker Engine is running
  - Default distribution: `Ubuntu-24.04`
  - Tested with rootless Docker. Rootful Docker should work if your user can access the socket without `sudo`
  - Docker Desktop has not been tested
- Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)

You can check that Docker works in your distribution with:

```powershell
wsl -d Ubuntu-24.04 docker info
```

## Installation

1. Download the latest `Portainer Desktop_<version>_x64-setup.exe` from [Releases](https://github.com/seizu-dev/portainer-desktop/releases).
2. Run the installer.
3. Start **Portainer Desktop** from the Start menu.

To build from source instead, see [Building from source](#building-from-source).

## Usage

1. Start the app. The splash screen shows the progress (connecting to Docker, pulling the image, starting Portainer).
2. When Portainer is ready, the window switches to the Portainer UI and you are signed in as `admin`.
3. Close the window (or **File > Exit**) to stop Portainer. The app waits for the container to stop before it exits.

If startup fails, the splash screen shows the error with **Retry** and **Settings** buttons.

### Menu

| Menu | Action |
|---|---|
| File > Settings... (`Ctrl+,`) | Open the settings window |
| File > Exit | Stop Portainer and quit |
| Help > About... | Show the app version |

## Settings

Settings are stored in `%APPDATA%\local.portainer-desktop\config.json`. When you save in the settings window, the app stops Portainer and starts it again with the new settings.

| Key | Default | Description |
|---|---|---|
| `distro` | `Ubuntu-24.04` | WSL distribution where Docker runs |
| `image` | `portainer/portainer-ce:lts` | Portainer image |
| `container` | `portainer-desktop` | Container name |
| `volume` | `portainer_desktop_data` | Named volume for Portainer data (`/data`) |

## Where data is stored

| What | Where |
|---|---|
| App settings | `%APPDATA%\local.portainer-desktop\config.json` |
| WebView data (cookies, cache) | `%LOCALAPPDATA%\local.portainer-desktop\` |
| Portainer admin password | Windows Credential Manager → Windows Credentials → `portainer-desktop` (user `admin`) |
| Portainer data | Docker volume `portainer_desktop_data` in the WSL distribution |

The password is never written to a file or log. Portainer receives only its bcrypt hash.

> [!WARNING]
> Portainer sets the admin password only when the data volume is first initialized. If you delete the stored credential but keep the volume, the app generates a new password that Portainer does not know, and automatic sign-in fails. Delete the credential and the volume together.

## How it works

1. Runs `wsl.exe -d <distro> --exec docker ...` to talk to Docker in WSL. No shell is involved, so arguments are passed as-is. A dedicated empty Docker config is used, so your `~/.docker/config.json` (for example `credsStore`) does not affect it.
2. Finds the Docker socket from `docker context inspect`, falling back to `$XDG_RUNTIME_DIR/docker.sock`.
3. Pulls the image if it is missing.
4. Runs the container with `--rm`, `-p 127.0.0.1:<port>:9000`, the Docker socket and the data volume mounted, and `--admin-password <bcrypt hash>`.
5. Waits until `/api/system/status` returns 200, then loads Portainer in the window and signs in through `/api/auth`.
6. On exit, stops the container (which removes it because of `--rm`), then quits.

The Portainer page runs without access to the app's IPC; only the app's own local pages (splash and settings) can call it.

## Building from source

Prerequisites: [Rust](https://www.rust-lang.org/tools/install) (stable), [Node.js](https://nodejs.org/), and the [Tauri prerequisites for Windows](https://tauri.app/start/prerequisites/).

```powershell
git clone https://github.com/seizu-dev/portainer-desktop.git
cd portainer-desktop
npm install

npm run dev     # run in development mode
npm run build   # build the NSIS installer
```

The installer is written to `src-tauri/target/release/bundle/nsis/`.

## Uninstalling

1. Uninstall **Portainer Desktop** from **Settings > Apps**.
2. To remove all data as well:
   - Delete `%APPDATA%\local.portainer-desktop\` and `%LOCALAPPDATA%\local.portainer-desktop\`
   - Remove `portainer-desktop` from Windows Credential Manager
   - Remove the Docker volume and image:

     ```powershell
     wsl -d Ubuntu-24.04 docker volume rm portainer_desktop_data
     wsl -d Ubuntu-24.04 docker image rm portainer/portainer-ce:lts
     ```

## License

[MIT](LICENSE)

Portainer CE is a separate project with its own license. This app does not include Portainer; it pulls the image you configure from its registry.
