# <img src="src/icon.svg" alt="" height="42" align="top"> LiveSplit One

LiveSplit One is a desktop timer for speedrunners on Windows, macOS, and Linux
(X11 and Wayland). Time each segment of a run, see where you gain or lose time
against your personal best, and choose what appears on your timer. LiveSplit One
is written in Rust and uses [livesplit-core] for timing and layouts.

## Timing your first run

1. [Launch LiveSplit One](#building-from-source), then right-click the timer.
   Choose **Splits → Open…** to load a LiveSplit splits file (`.lss`). To set
   up your own, choose **Splits → Edit…**, enter the game and category, and
   name the first segment. Use **Insert Below** to add the rest of your segments
   in run order.
2. If you edited your splits, click **OK**, then choose **Splits → Save** from
   the timer menu.
3. Press **Numpad 1** to start. Press it again at the end of each segment to
   record a split. The last split finishes the run. If you split by mistake, press
   **Numpad 8** to undo it.

To change these keys, right-click the timer and open **Settings → Hotkeys**.
You can swap two actions' shortcuts in either order. If two actions still
share a shortcut when you press **OK**, Settings stays open so you can fix it.

Global hotkeys let you split while your game has focus. If LiveSplit reports
that global hotkeys are unavailable, focus the timer to use your saved keys.
You can also start, split, pause, or reset from the timer menu. On macOS,
choose **Enable Global Hotkeys…** in **Settings** if you need to grant Input
Monitoring access.

## Features

- **Comparisons.** Switch between Real Time and Game Time, race your personal
  best, or enter a goal time and let the splits editor calculate targets for
  each segment from your run history.
- **Layouts.** Open **Layout → Edit…** to arrange components such as the timer,
  splits, a pace graph, and Sum of Best. You can import a LiveSplit layout
  (`.lsl`) and save your changes as a LiveSplit One layout (`.ls1l`).
- **Auto splitters.** Open **Splits → Auto Splitter…** to set up a supported
  game's auto splitter or load a local WebAssembly (`.wasm`) module. Once a
  module is active, the same menu opens its settings during an attempt. Select
  **Apply** to test a change and keep timing. Closing the window discards edits
  made since the last Apply. Edit Splits is available while the timer is idle.
- **Online integrations.** The splits editor can look up game categories,
  variables, and rules on [Speedrun.com]. Enter your [therun.gg] upload key in
  **Settings** to share live splits or upload run statistics. Turning either
  feature off cancels its pending transfers. If the service falls behind,
  LiveSplit keeps the latest live update and up to four waiting splits files.
  It sends accepted files in order and logs any upload skipped at that limit.

## Building from source

Install [Rust] 1.100 or newer and the native build tools for your platform.

- On **Windows**, use the MSVC Rust toolchain with the Visual Studio C++ build
  tools and Windows SDK.
- On **macOS**, install the Xcode Command Line Tools.
- On **Linux**, install a C/C++ toolchain, `pkg-config`, and the Fontconfig and
  FreeType development packages. On Debian or Ubuntu these are
  `build-essential`, `pkg-config`, `libfontconfig-dev`, and `libfreetype-dev`.

Clone the repository and run the timer with Cargo.

```sh
git clone https://github.com/LiveSplit/LiveSplitOneDesktop.git
cd LiveSplitOneDesktop
cargo run --release
```

To build the executable without launching it, use `cargo build --release`.
Cargo writes `LiveSplitOne` (`LiveSplitOne.exe` on Windows) to `target/release/`.

Cargo fetches contributor credits for the About window from the public
LiveSplitOne and livesplit-core GitHub repositories. To build offline with
cached dependencies, set `LIVESPLIT_SKIP_CONTRIBUTORS=1` and run
`cargo build --locked --offline`. This omits the contributor section.
Avatar images are fetched when the About window opens.

The About window also includes the ten most recent desktop commits marked
with a line beginning with `Changelog:` in their message. The rest of the
line and subsequent paragraphs are Markdown. Start a translation with
`Changelog (de):`, for example. Builds from a Git checkout link to the
corresponding commits. Source archives omit Git history. To fix the UTC build
time for reproducible builds, set `SOURCE_DATE_EPOCH` to a Unix timestamp.

On macOS, run `python3 tools/macos/bundle.py` with Python 3.9 or newer to
build an app you can open in Finder at `target/bundle/release/LiveSplit One.app`.

## Related projects

| Project | Get started | Source code |
| --- | --- | --- |
| LiveSplit, the original Windows timer | [Visit the LiveSplit website][LiveSplit website] | [LiveSplit/LiveSplit][LiveSplit source] |
| LiveSplit One Web | [Open the browser timer][LiveSplit One Web] | [LiveSplit/LiveSplitOne][Web source] |
| LiveSplit One timer source for OBS Studio | [Download the OBS plugin][OBS releases] | [LiveSplit/obs-livesplit-one][OBS source] |

[livesplit-core]: https://github.com/LiveSplit/livesplit-core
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
