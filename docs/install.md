# Install Building Simulator

There is an installer for Windows (x64) and a disk image for macOS on Apple Silicon. A release is signed by FrostLogic AB.

## Get the file

1. Open [the releases](https://github.com/frostlogic-ab/building-simulator/releases) and choose the newest one.
2. Under **Assets**, download the file that ends in `windows-x64.exe` or `macos-arm64.dmg`.

`SHA256SUMS.txt` beside them has the checksum of each file, if you want to compare it.

## Windows

1. Open `Building-Simulator-<version>-windows-x64.exe`.
2. The app installs for you only, without an administrator, and then starts. Later you find it in the Start menu.

**Windows may still say "Windows protected your PC" for a new version.** The file is signed, but Microsoft SmartScreen also wants to have seen it on many computers before it is silent, which [can take several weeks](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation). No signature removes that at once. Choose **More info**, check that the publisher is **FrostLogic AB**, and choose **Run anyway**. If another publisher or none is there, do not go on.

**To remove it:** open **Settings** > **Apps** > **Installed apps**, find Building Simulator and choose **Uninstall**.

## macOS

1. Open `Building-Simulator-<version>-macos-arm64.dmg` and drag **Building Simulator** to **Applications**.
2. Open the app. The first time, macOS says that it was downloaded from the internet and asks whether to open it. It asks this for every app that is not from the App Store. Choose **Open**.

**To remove it:** quit the app and drag it from **Applications** to the Bin.

## When the system asks about the network

The app uses the network only inside your computer until you turn on **Allow connections from the local network**, so that other computers can connect to the simulated devices. See [connect.md](connect.md#from-another-computer). Your system may then ask:

| System | What it asks | Why | If you say no |
|---|---|---|---|
| Windows | The firewall asks whether to allow `bsim-core` | That is the part of the app that runs the devices, and other computers are to connect to it | They cannot connect. Change it in **Windows Security** > **Firewall & network protection** > **Allow an app through firewall** |
| macOS | Whether Building Simulator may find devices on your local network | The devices answer other computers there | Those computers get no answer over BACnet. Change it in **System Settings** > **Privacy & Security** > **Local Network** |

Everything on this computer works either way.

## A package that is not signed

Packages from the workflow **Package**, and those that you [make yourself](../CONTRIBUTING.md#make-a-package), are for tests and usually not signed. Both systems warn about them, so only open one if you know where it comes from.

- **Windows:** choose **More info**, then **Run anyway**. If there is no **Run anyway**, your organisation or Smart App Control blocks unsigned apps.
- **macOS:** choose **Done**, not **Move to Bin**. Open **System Settings** > **Privacy & Security**, scroll down to **Security** and choose **Open Anyway**. If macOS says that the app is damaged, run this in Terminal and open the app again:

  ```
  xattr -dr com.apple.quarantine "/Applications/Building Simulator.app"
  ```

## Your own files

The app never changes the templates that come with it. Each building that you start from one is a copy of your own, in the folder `Building Simulator` in your documents. A new version of the app does not change your copies. To begin again, start another one from the template.

Templates and equipment of your own, and how each building was when you left it, are in another folder:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\Building Simulator` |
| macOS | `~/Library/Application Support/Building Simulator` |

Removing the app leaves both folders. Delete them if you do not want to keep anything.

## Version and licences

**Help** > **What's New** shows your version and what is new in each one.

**Help** > **Third-Party Licences** lists the software in the app, with the licence of each. Chromium and the Rust standard library have lists of their own in the same menu.
