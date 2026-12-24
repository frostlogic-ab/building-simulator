# Install Building Simulator

There is an installer for Windows (x64) and a disk image for macOS on Apple Silicon. They are not signed by a known developer yet, so both systems warn you the first time. Only go on if you got the file from this project.

## Get the file

1. On GitHub, open **Actions**, then **Package**, and choose the newest run with a green mark. You must be signed in.
2. Under **Artifacts**, download `building-simulator-windows-x64` or `building-simulator-macos-arm64`.
3. Unzip it.

You can also [make the package yourself](../CONTRIBUTING.md#make-a-package).

## Windows

1. Open `Building-Simulator-<version>-windows-x64.exe`.
2. Windows may say **Windows protected your PC**. Choose **More info**, then **Run anyway**.
3. The app installs for you only, without an administrator, and then starts. Later you find it in the Start menu.

If there is no **Run anyway**, your organisation or Smart App Control blocks unsigned apps. Then only a signed version can be installed.

**To remove it:** open **Settings** > **Apps** > **Installed apps**, find Building Simulator and choose **Uninstall**.

## macOS

1. Open `Building-Simulator-<version>-macos-arm64.dmg` and drag **Building Simulator** to **Applications**.
2. Open the app. macOS says that it cannot check it. Choose **Done**, not **Move to Bin**.
3. Open **System Settings** > **Privacy & Security**, scroll down to **Security** and choose **Open Anyway** beside the name of the app.
4. Confirm with your password, and choose **Open Anyway** once more.

From then on it opens as usual. If macOS says that the app is damaged, or there is no **Open Anyway**, run this in Terminal and open the app again:

```
xattr -dr com.apple.quarantine "/Applications/Building Simulator.app"
```

**To remove it:** quit the app and drag it from **Applications** to the Bin.

## Your own files

The app never changes the templates that come with it. Each building that you start from one is a copy of your own, in the folder `Building Simulator` in your documents. A new version of the app does not change your copies. To begin again, start another one from the template.

Templates and equipment of your own, and how each building was when you left it, are in another folder:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\Building Simulator` |
| macOS | `~/Library/Application Support/Building Simulator` |

Removing the app leaves both folders. Delete them if you do not want to keep anything.

## Licences

**Help** > **Third-Party Licences** lists the software in the app, with the licence of each. Chromium and the Rust standard library have lists of their own in the same menu.
