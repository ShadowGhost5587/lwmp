# lwmp

A lightweight, GPU-accelerated Linux desktop media player written in Rust (`egui` + OpenGL/EGL) and powered by `libmpv`.

Designed for minimal RAM/CPU overhead, clean Liquid Glass controls, reliable local playback recovery, and strict privacy with zero network activity.

---

## Key Features

- **Zero-copy GL/EGL `libmpv` video pipeline**: Plays local video and audio with a direct render path when controls are hidden, and hardware-accelerated Kawase blur behind overlays when controls or panels are visible.
- **Tuned default playback settings**: Uses `spline36`/`bilinear`/`mitchell` scaling, `bt.2390` tone-mapping, bounded demuxer buffers (`64MiB` forward / `16MiB` back), and `hwdec=auto-safe` without extra quality-profile knobs.
- **Recoverable error handling & fallbacks**:
  - `libmpv` initialization failures, missing/unreadable files, and corrupt media errors surface recoverable in-app banners instead of crashing or leaving the player stuck.
  - Automatic one-shot **software-decoding fallback** (`hwdec=no`) if hardware decoding fails on a media stream.
  - Broken playlist entries automatically advance cleanly or return to the Welcome screen.
- **Diagnostics you can share locally**:
  - **Copy Diagnostics** button inside the Shortcuts (`?`) modal and error cards.
  - CLI self-check via `lwmp --diagnostics`.
  - Rolling local log file at `$XDG_STATE_HOME/lwmp/lwmp.log` (or `~/.local/state/lwmp/lwmp.log`, capped/rotated around 512 KB).
- **Focused Liquid Glass controls**:
  - Top capsule: Back (`<`) button, active title, Quick Settings (`Video`, `Audio`, `Subtitles`), and Media Info HUD (`Video`, `Audio`, `Sync`, `Size`). Click anywhere outside open panels to dismiss them.
  - Bottom controls: Play/Pause, `-10s` / `+10s`, Previous / Next, Aspect Ratio (`Auto`, `16:9`, `4:3`, `21:9`, `16:10`, `2.35:1`), Playback Speed, Volume slider + Mute, Float on Top, Subtitles toggle, and Fullscreen.
  - Drag-and-drop for video/audio files, folders, and external subtitle files (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sub`, `.idx`).
  - OSD track cycling reports the newly selected track name or `Muted (Off)` / `Off`.
- **Daily playback continuity**: Restores the last queue, selected item, playback position, volume, mute, speed, pause state, and loop mode from a local session file. The Queue tab lets you add files or folders, play an item, reorder or remove entries, and clear the queue.
- **Honest playback feedback**: A file is reported as playing after libmpv confirms it loaded. External subtitle actions report queue acceptance and surface immediate file or command errors.

---

## Privacy & Scope

`lwmp` stays focused on local media playback:
- **No network access or telemetry**: The Flatpak manifest grants no network permission (`--share=network` is omitted), and the binary makes no update checks or analytics requests.
- **No embedded scripting**: `libmpv` is initialized with `load-scripts=no`, `ytdl=no`, and built-in Lua/console/select/context scripts disabled.
- **Local session data**: The last queue and playback state are stored under `$XDG_STATE_HOME/lwmp/session` (or `~/.local/state/lwmp/session`). This file contains media paths and playback settings and is never sent over the network.

---

## Supported Platforms & Known Limits

- **OS & Desktop**: Linux (`x86_64` and other architectures supported by Rust + `libmpv`), Wayland or X11/XWayland, OpenGL 3.3+ / EGL drivers (`Mesa` or proprietary drivers), PipeWire/PulseAudio, and `libmpv`.
- **Wayland vs. `--x11`**: `lwmp` defaults to Wayland/EGL when running in a Wayland session (allowing zero-copy VA-API DMA-BUF hardware decode). Pass `--x11` (or set `LWMP_X11=1`) to run via X11/XWayland—for example on desktops where X11 `_NET_WM_STATE_ABOVE` is required for **Float on Top** (`Ctrl+T` / `T`).
- **Hardware decoding & 4K limits**:
  - Hardware acceleration (`hwdec=auto-safe`) depends on your GPU, kernel/Mesa VA-API or VDPAU/NVDEC drivers, and codec profile (for example, older AMD/Intel GPUs often decode H.264/MPEG-2 in hardware while falling back to CPU decoding for HEVC/VP9/AV1 or 10-bit streams).
  - Universal 4K playback or universal hardware decoding is **not** guaranteed; high-bitrate 4K streams without matching hardware decode fall back to CPU decoding (`hwdec=no`) and may drop frames on lower-power CPUs.
- **Local & mounted files**: Intended for local files and mounted filesystems (GVFS/FUSE mounts such as SMB/MTP depend on file-manager/VFS read latency).

---

## Keyboard Shortcuts

### Playback & Seeking
| Shortcut | Action |
|---|---|
| `Space` / `K` | Play / Pause |
| `Left` / `Right` | Seek ±5s (`Shift` ±1s, `Ctrl` ±30s) |
| `J` / `L` | Seek -10s / +10s |
| `0` – `9` / `Home` | Jump to 0% – 90% / Start |
| `,` / `.` | Step frame backward / forward |
| `[` / `]` | Speed ±0.25x (`Shift` ±0.1x) |
| `Backspace` / `\` | Reset speed to `1.0x` |
| `N` / `P` | Next / Previous in playlist |
| `R` | Cycle Loop (`Off` / `All` / `One`) |

### Audio & Subtitles
| Shortcut | Action |
|---|---|
| `Up` / `Down` | Volume ±5% (or mouse wheel) |
| `M` | Mute / Unmute |
| `A` / `S` | Cycle Audio / Subtitle track |
| `V` | Toggle Subtitle visibility |
| `Z` / `X` | Subtitle delay ±0.1s (`Shift+Z` reset) |
| `-` / `=` | Audio delay ±0.1s (`Shift+-` reset) |
| `Ctrl+Shift+S` | Load external subtitle |

### Video, Window & Files
| Shortcut | Action |
|---|---|
| `F` / `Enter` / `F11` | Toggle Fullscreen |
| `T` / `Ctrl+T` | Float on Top (Always on Top) |
| `C` | Cycle Aspect Ratio |
| `B` | Toggle Hardware Decoding (`auto-safe` / `no`) |
| `Ctrl+R` | Reset Video Eq, Aspect, Speed & Rotate |
| `U` | Toggle Remaining Time (`-MM:SS`) |
| `D` / `Tab` | Toggle Quick Settings |
| `I` | Toggle Media Info HUD |
| `O` / `Ctrl+O` | Open File |
| `Ctrl+Shift+O` | Open Folder |
| `?` / `H` | Toggle Shortcuts Help |
| `Ctrl+Q` / `Ctrl+W` | Quit Window |

---

## Installing from GitHub Releases

Once a release tag (such as `v0.1.0`) is published on GitHub Releases, prebuilt Linux packages are attached automatically:

- **Flatpak bundle (recommended across distros):**
  ```bash
  flatpak install --user -y lwmp.flatpak
  flatpak run io.github.lwmp.Player
  ```
- **Linux x86_64 tarball (requires system `libmpv`):**
  ```bash
  tar -xzf lwmp-*-linux-x86_64.tar.gz
  cd lwmp-*-linux-x86_64
  ./install.sh
  ```

---

## Packaging & Installation (Flatpak)

Flatpak is the primary packaged release target ([packaging/flatpak/io.github.lwmp.Player.yml](packaging/flatpak/io.github.lwmp.Player.yml)). It uses `org.freedesktop.Platform` `26.08` (with Flathub's `org.freedesktop.Platform.codecs-extra//26.08-extra` runtime codecs) and builds `libass`, `libplacebo`, `mpv` (`libmpv`), and `lwmp` cleanly inside the Flatpak sandbox without network permission at runtime.

### Prerequisites
Install `flatpak`, `flatpak-builder`, `elfutils` (`eu-strip`), and the Freedesktop 26.08 runtime/SDK + Rust extension from Flathub:

```bash
flatpak remote-add --if-not-exists --user flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak install --user -y flathub \
  org.freedesktop.Platform//26.08 \
  org.freedesktop.Sdk//26.08 \
  org.freedesktop.Sdk.Extension.rust-stable//26.08 \
  org.freedesktop.Platform.codecs-extra//26.08-extra
```

### Build & Install the Flatpak Bundle
```bash
./packaging/flatpak/build-flatpak.sh
flatpak install --user -y lwmp.flatpak
flatpak run io.github.lwmp.Player
```

---

## Building from Source & Running Checks

### System Build Dependencies
- Rust toolchain (`rustfmt` and `clippy` components recommended)
- `libmpv` development headers (`libmpv-dev` on Debian/Ubuntu, `mpv` on Arch/Fedora)
- `pkg-config`, Mesa OpenGL headers, Wayland/X11/xkbcommon development libraries
- Optional metadata validators: `desktop-file-validate`, `appstreamcli`

### Build & Install Natively
```bash
cargo build --release --locked
install -Dm755 target/release/lwmp ~/.local/bin/lwmp
```

### Smoke Checks & Diagnostics
```bash
./target/release/lwmp --version
./target/release/lwmp --diagnostics
```

### Quality & Test Suite
```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
desktop-file-validate packaging/flatpak/io.github.lwmp.Player.desktop
appstreamcli validate --no-net packaging/flatpak/io.github.lwmp.Player.metainfo.xml
```

Unit tests include synthetic audio container generation and corrupt-file recovery tests using `libmpv` directly with `ao=null` (no copyrighted media fixtures).

---

## License

Licensed under the [MIT License](LICENSE).
