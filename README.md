<p align="center">
  <img src="docs/assets/icon.svg" width="96" height="96" alt="devyat">
</p>
<h1 align="center">devyat</h1>
<p align="center">Record your screen. Get files ready to edit.<br>A quiet recorder that lives in your menu bar.</p>
<p align="center"><a href="README.es.md">Español</a> · <a href="docs/manual.md">Manual</a> · <a href="docs/estado.md">Status</a> · <a href="#download">Download</a> · <a href="docs/desarrollo.md">Build it</a> · Made by <a href="https://nu9ve.xyz">nu9ve</a></p>

Press a shortcut, do your thing, press it again. **devyat** leaves a folder with your screen, your voice and your computer's sound as separate files that all start at the same instant. Drop them in any editor and they line up.

Your recordings stay on your computer, and it works without an account.

## What you get

- **Your voice, apart.** `mic.wav` holds only your voice, at a steady level, and `screen.mov` holds the screen with the computer's sound. The original microphone recording is kept too.
- **The sound you choose.** Record everything that plays, only some apps, or everything except some. No virtual audio driver to install.
- **Screen, window or region,** with up to three more displays at once.
- **Keys and clicks, if you want them.** An optional log of shortcuts, clicks and copies, in time with the video, for zooms and captions later. Only the Tutorial preset starts with it on.
- **Voice notes.** A tap records a note, even while you are recording. On the Mac it turns into text as you speak, with macOS 26; on Windows, once it is saved, with a model that runs on your PC.
- **A live scene.** Your screen and camera composed in a window you can share in Zoom, Meet or OBS.
- **Your hands on it.** Start, stop, mark a moment or change scene from a MIDI controller, and set your Hue lights when you go on air.
- **Hard to lose.** Files are written in short pieces as you record. If something is cut off, devyat finds the session and a command recovers what can be read.

Each session is a plain folder. [Clipper](docs/clipper-contract.md), nu9ve's editor, reads it whole; any other editor opens its files.

## Before you start

> **Early development · 0.5.5.** Short recordings work on Apple Silicon. Recordings of an hour or more have not been checked yet, so do not make it the only copy of something you cannot repeat. [What is tested and what is not](docs/estado.md).

- *Devyat* is Russian for nine.
- The app and its documentation are in Spanish.
- The Mac and Windows versions have [a few differences](docs/windows-parity.md), and each has its own version number.

## Download

**[Download devyat for Mac](https://github.com/nu9ve/devyat/releases/tag/v0.5.5)**, for Apple Silicon (M1 or later) with macOS 15 or later. Signed and notarized by Apple. Open the disk, double-click devyat and choose **Instalar**: the installer is in Spanish.

**[Download devyat for Windows](https://github.com/nu9ve/devyat/releases/tag/v0.7.0.16)**, for Windows 11, 64-bit. It has no public signature yet: Windows warns (**More info → Run anyway**), and the first time the installer, in Spanish, asks you to trust nu9ve's certificate, which needs an administrator. The release explains each step and how to tell us what happened.

## Build it

On macOS 15 or later, with Xcode, Rust and Homebrew. First [what to install](docs/desarrollo.md#macos), then:

```sh
git clone https://github.com/nu9ve/devyat.git
cd devyat
zsh scripts/install.sh    # builds it, puts it in ~/Applications and opens it
```

Click the icon in the menu bar, choose a screen, a window or a region, and record. ⌘⇧9 also starts, and stops. macOS asks for each permission the first time it is needed, never when the app opens. Recordings go to `~/Movies/devyat`.

For Windows, see [its build steps](docs/desarrollo.md#windows).

## Your privacy

- Nothing is recorded when the app opens, and the menu bar icon turns red while it records.
- The keyboard log is off, except in the Tutorial preset. It skips password fields the system recognizes and the apps you exclude. **A terminal does not say when you type a password:** exclude it if you log the keyboard.
- An assistant sees the text of your notes only if you allow it, and you can undo what it writes. [How](docs/mcp.md).

## More

[Manual](docs/manual.md) · [Architecture](docs/architecture.md) · [Session format](docs/clipper-contract.md) · [Keyboard and mouse events](docs/input-events.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## License

Code and documents are **MIT or Apache-2.0, at your option** ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). The app carries the licenses of the third-party libraries in its agent, under About.

The names nu9ve, devyat and ScreenBender, and their logos and icons, are trademarks and are not covered by that license. If you fork it, give it your own name and icon.
