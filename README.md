# lwmp

Lightweight, hardware-accelerated 4K media player built in Rust with `egui` (OpenGL) and `libmpv`, featuring an authentic macOS IINA-inspired interface.

## Features

- **macOS IINA-Inspired Glass UI**: Frameless window with macOS traffic lights, live OpenGL Dual-Kawase frosted-glass backdrop blur, specular rim lighting, `Inter` + `Fira Code` typography, crisp `resvg` SVG icons, smooth 60fps fade/slide transitions, floating two-row On-Screen Controller (OSC), and slide-over **Quick Settings** (`Video`, `Audio`, `Subtitles`) and **Playlist** sidebars.
- **High-Quality 4K Rendering by Default**: Configured out of the box with `ewa_lanczossharp` / `ewa_lanczos` scaling, debanding, sigmoid upscaling, and `bt.2446a` HDR tone-mapping, paired with `VA-API` / `auto-safe` hardware decoding and zero-copy OpenGL FBO rendering.
- **Video Equalizer & Subtitle Controls**: Live `Brightness`, `Contrast`, `Saturation`, `Gamma`, aspect ratio presets, subtitle delay & scale, and audio delay controls.
- **Playlist & Drag-and-Drop**: Drop media files, folders, or external subtitles anywhere on the window; supports `Loop: Off / All / One` and auto-next.

## Requirements (Linux)

- `libmpv` development/runtime library (`mpv` on Arch Linux)
- OpenGL 3.3+ / Mesa (`radeonsi`, `iris`, etc.)

## Build & Run

```bash
cargo run --release -- /path/to/video.mkv
```

Or launch without arguments to open the welcome window:

```bash
cargo run --release
```

## Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `Space` / `K` | Play / Pause |
| `Left` / `Right` | Seek `-5s` / `+5s` (`Shift`: `±1s`, `Ctrl`: `±30s`) |
| `J` / `L` | Seek `-10s` / `+10s` |
| `0` – `9` / `Home` | Jump to `0%` – `90%` / Start (`00:00`) |
| `,` / `.` | Step frame backward / forward |
| `[` / `]` | Speed `-0.25x` / `+0.25x` (`Shift`: `±0.1x`) |
| `Backspace` / `\` | Reset speed to `1.0x` |
| `Up` / `Down` | Volume `+5%` / `-5%` (or scroll wheel over video) |
| `M` | Mute / Unmute |
| `F` / `Enter` / `F11` | Toggle Fullscreen (`Esc` exits fullscreen / closes sidebar) |
| `T` / `Ctrl+T` | Toggle Float on Top (Always on Top) |
| `N` / `P` | Next / Previous in playlist |
| `R` | Cycle Loop Mode (`Off` / `All` / `One`) |
| `A` / `S` | Cycle Audio / Subtitle track |
| `V` | Toggle Subtitle visibility |
| `Z` / `X` | Subtitle delay `-0.1s` / `+0.1s` (`Shift+Z`: reset) |
| `-` / `=` | Audio delay `-0.1s` / `+0.1s` (`Shift+-`: reset) |
| `C` | Cycle Aspect Ratio |
| `B` | Toggle Hardware Decoding |
| `Ctrl+R` | Reset Video Equalizer, Aspect & Speed |
| `Ctrl+S` / `F12` | Save Screenshot (`~/Pictures/lwmp_*.png`) |
| `U` | Toggle Remaining Time (`-MM:SS`) |
| `D` / `Tab` | Toggle Quick Settings Sidebar |
| `G` | Toggle Playlist Sidebar |
| `I` | Toggle Media Info HUD |
| `O` / `Ctrl+O` | Open File (`Ctrl+Shift+O`: Open Folder, `Ctrl+Shift+S`: External Sub) |
| `?` / `H` | Toggle Keyboard Shortcuts Overlay |
| `Ctrl+Q` / `Ctrl+W` | Quit Window |
