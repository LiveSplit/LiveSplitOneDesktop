# <img src="src/icon.svg" alt="" height="42" align="top"> LiveSplit One

LiveSplit One is a cross-platform desktop timer for speedrunners on Windows,
macOS, and Linux (X11 and Wayland). It is written in Rust and uses
[livesplit-core] for timing, customizable layouts, and auto splitters, with
support for global hotkeys and integrations like [Speedrun.com] and [therun.gg].

## Downloads

- [Windows][Windows Direct2D] ([Skia build][Windows Skia])
- [macOS (Apple Silicon)][macOS Apple Silicon]
- [macOS (Intel)][macOS Intel]
- [Linux (x86_64)][Linux download]

## Building from source

### Prerequisites

Install [Rust] 1.100 or newer along with the native build tools for your
platform:

- **Windows:** MSVC Rust toolchain with Visual Studio C++ build tools and the
  Windows SDK.
- **macOS:** Xcode Command Line Tools.
- **Linux:** A C/C++ toolchain, `pkg-config`, and Fontconfig/FreeType
  development packages (on Debian/Ubuntu: `build-essential`, `pkg-config`,
  `libfontconfig-dev`, `libfreetype-dev`).

### Build and run

```sh
git clone https://github.com/LiveSplit/LiveSplitOneDesktop.git
cd LiveSplitOneDesktop
cargo run --release
```

To build the binary without launching it, run `cargo build --release` (output
is written to `target/release/`).

On macOS, you can also package an app bundle at
`target/bundle/release/LiveSplit One.app` using Python 3.9 or newer:

```sh
python3 tools/macos/bundle.py
```

To reuse a local Keychain identity across rebuilds, pass its certificate
fingerprint with `--sign`. The macOS downloads in the `latest` release use
the project's self-signed identity so macOS can recognize successive builds
when checking Input Monitoring permission. The first switch from an ad-hoc
build may require granting access again. These downloads are not notarized.

## Related projects

| Project                                   | Get started                                      | Source code                               |
| ----------------------------------------- | ------------------------------------------------ | ----------------------------------------- |
| LiveSplit, the original Windows timer     | [Visit the LiveSplit website][LiveSplit website] | [LiveSplit/LiveSplit][LiveSplit source]   |
| LiveSplit One Web                         | [Open the browser timer][LiveSplit One Web]      | [LiveSplit/LiveSplitOne][Web source]      |
| LiveSplit One timer source for OBS Studio | [Download the OBS plugin][OBS releases]          | [LiveSplit/obs-livesplit-one][OBS source] |

[livesplit-core]: https://github.com/LiveSplit/livesplit-core
[Windows Direct2D]: https://github.com/LiveSplit/LiveSplitOneDesktop/releases/download/latest/LiveSplitOne-windows-direct2d-release.zip
[Windows Skia]: https://github.com/LiveSplit/LiveSplitOneDesktop/releases/download/latest/LiveSplitOne-windows-skia-release.zip
[macOS Apple Silicon]: https://github.com/LiveSplit/LiveSplitOneDesktop/releases/download/latest/LiveSplitOne-macos-release.zip
[macOS Intel]: https://github.com/LiveSplit/LiveSplitOneDesktop/releases/download/latest/LiveSplitOne-macos-x86_64-release.zip
[Linux download]: https://github.com/LiveSplit/LiveSplitOneDesktop/releases/download/latest/LiveSplitOne-linux-release.tar.gz
[LiveSplit website]: https://livesplit.org/
[LiveSplit source]: https://github.com/LiveSplit/LiveSplit
[LiveSplit One Web]: https://one.livesplit.org/
[Web source]: https://github.com/LiveSplit/LiveSplitOne
[OBS releases]: https://github.com/LiveSplit/obs-livesplit-one/releases/latest
[OBS source]: https://github.com/LiveSplit/obs-livesplit-one
[Speedrun.com]: https://www.speedrun.com/
[therun.gg]: https://therun.gg/
[Rust]: https://rustup.rs/

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  http://www.apache.org/licenses/LICENSE-2.0)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)
  at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you shall be dual licensed as above, without any
additional terms or conditions.
