# Installing Paperwright

Download from the [releases page](https://github.com/fabwaseem/paperwright/releases) only. The files are not signed, because signing certificates cost money every year and this project has no income. Your system therefore warns you. Check the file first, then decide.

## Check your download

`SHA256SUMS.txt` on the release page lists a checksum for each file. Yours must be the same.

Windows, in PowerShell:

```powershell
Get-FileHash .\Paperwright_0.1.0_x64-setup.exe
```

Linux:

```sh
sha256sum --check --ignore-missing SHA256SUMS.txt
```

macOS:

```sh
shasum -a 256 Paperwright_0.1.0_aarch64.dmg
```

## Windows

1. Run `Paperwright_0.1.0_x64-setup.exe`.
2. Windows says **Windows protected your PC**. Press **More info**, then **Run anyway**.
3. It installs for your account only and needs no administrator rights.

If the WebView2 runtime is missing, the installer downloads it from Microsoft. Windows 11 always has it.

Recognising text in scans uses the languages installed in Windows. Add one in Settings, Time & language, Language & region.

To remove Paperwright, open Settings, Apps, Installed apps.

## Linux

64-bit Intel or AMD only. Debian and Ubuntu:

```sh
sudo apt install ./Paperwright_0.1.0_amd64.deb
```

Fedora:

```sh
sudo dnf install ./Paperwright-0.1.0-1.x86_64.rpm
```

Any other, with the AppImage:

```sh
chmod +x Paperwright_0.1.0_amd64.AppImage
./Paperwright_0.1.0_amd64.AppImage
```

Some systems need FUSE 2 for AppImages (`libfuse2t64` on Ubuntu 24.04). Without it, add `--appimage-extract-and-run`.

If the window stays empty, start Paperwright with `WEBKIT_DISABLE_DMABUF_RENDERER=1`. This is a known problem of WebKitGTK with some graphics drivers.

## macOS

macOS 13.3 or newer. Take the `aarch64` file for a Mac with Apple silicon and the `x64` file for one with an Intel processor.

1. Open the `.dmg` and drag Paperwright to Applications.
2. Open it. macOS says that it cannot check the app, or that the app is damaged. Press **Done**, not **Move to Trash**.
3. Open System Settings, Privacy & Security, scroll down and press **Open Anyway**.

If macOS still calls it damaged, that is its message for apps without a signature from Apple. After checking the checksum you can remove the download mark:

```sh
xattr -d com.apple.quarantine /Applications/Paperwright.app
```

## Where your data is

See [PRIVACY.md](PRIVACY.md). Uninstalling does not remove it.
