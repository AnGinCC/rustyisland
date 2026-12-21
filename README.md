# rustyisland

A notch / pill / island for Windows, as a [rustyfiles](https://github.com/gelenmedya/rustyfiles) add-on.

It sits at the top of the screen and opens when you hover it. Three things, done well:

- **Notifications**: Windows toasts appear in the island instead of as pop-ups.
- **Music**: what is playing, with cover art (click it to open the player app), play/pause, previous, next, seek bar with hover time, and volume slider (any app that shows up in Windows' media controls). A player filter in Settings whitelists or blacklists apps.
- **Clipboard**: a searchable history of copied text and images, with thumbnails and pins. Click an entry to copy it again.

## Screenshots

Closed, flush with the top edge:

<img width="435" height="59" alt="image" src="https://github.com/user-attachments/assets/ab251926-5905-476f-88ec-67935e9ded43" />

Open on hover:

<img width="680" height="281" alt="image" src="https://github.com/user-attachments/assets/50745671-f95f-43cf-b38c-b646fe2c8b56" />

## Look

| Setting | Options |
| --- | --- |
| Style | Notch (flush with the top edge) or Pill (floating, with a gap to the top edge) |
| Backdrop | HyperGlass, Acrylic, Mica, and Mica Alt run through rustyfiles' live `rf-glass` engine with distinct frost/tint looks; Solid is plain opaque dark or light |
| Size | 60 % to 160 % |
| Opening | on hover (with a delay you set) or on click |
| Full screen | hides while a video or game is full screen; hovering the thin top strip reveals it smoothly |
| Maximized | optionally hides while a window is maximized (off by default); top-strip hover reveals it smoothly |

## Notifications: turn Windows' pop-ups off

rustyisland reads the toasts Windows receives. It cannot stop Windows from also showing them, so you get each one twice
unless you switch Windows' pop-ups off: **Settings › System › Notifications › Notification banners** (per app, or turn the
banners off for all). Notifications still reach the Action Center and rustyisland.

## Privacy

- The clipboard history (text and images) lives in memory. It is written to disk (`clipboard.json` and `clips/`) only if you turn on **Keep clipboard history**.
- Copies that password managers mark as sensitive (Windows' "exclude from history" formats) are never recorded.
- Nothing leaves your PC; rustyisland makes no network requests.

## Settings

`%APPDATA%\rustyisland\settings.toml`, created on first run; every field is optional. You can also change settings from
the gear tab inside the island. Launching `rustyisland.exe` again opens Settings, and `rustyisland.exe --quit` exits it.

## Building

```
cargo test -p island-core              # the logic, runs anywhere
cargo build --release -p rustyisland   # Windows 10/11, needs the MSVC build tools
```

`crates/island-core` has the logic with no Windows or GPUI in it (settings, layout, springs, hover rules, clipboard
history, notification feed); `crates/rustyisland` is the Windows program.

MIT licensed.

## Status

0.3.5 is experimental: it builds in CI and its logic is unit-tested, but it has not been tested on a live Windows desktop
in this release.

New in 0.3.x (0.3.5 brings back the music player filter as a dedicated Settings page — whitelist or blacklist apps — and tidies the Settings rows; 0.3.4 made long titles scroll like Spotify's — a hover starts one round trip that carries on without the pointer, rests at the end, comes back at the same speed, and holds still when the pointer returns — and cut the window to exactly the island's shape so no dark line shows under the rim; 0.3.3 fixed startup horizontal alignment, lower corner edge halo/gap, Show Desktop / 3-finger swipe down interference, and volume slider centering; 0.3.2 moved Notch/Pill buttons between Size and Quit and added "Mini player on new song"):
- Fixed the opaque white background across all themes by opening the overlay window directly without `gpui_component`'s `Root` wrapper.
- Subclassed the overlay window to be truly frameless (`WM_NCCALCSIZE`), removed DWM border/rounding/shadow artifacts, applied exact rounded region clipping with `client_origin_in_window` offset, and added explicit corner radii on all images/veils.
- Drove `HyperGlass`, `Acrylic`, `Mica`, and `Mica Alt` through `rf-glass` with distinct optical looks and light/dark theme support (`Solid` detaches glass).
- Compacted island height and cover art to match the reference layout.
- Fixed top-edge wake-strip hover in fullscreen and maximized modes so the notch reveals and hides smoothly.
- Fixed Pill mode top-edge hover flicker by bridging the top gap during hover hit-testing.
- Clicking the album cover art focuses or opens the music player app (with improved app icon lookup via `AppInfo`, `shell:AppsFolder`, and normalized exe names).
- Added clipboard image support (PNG, `CF_DIBV5`, `CF_DIB` capture, thumbnails, search by dimensions, delete button, optional disk persistence, and dual `PNG` + `CF_DIB` copy-back).
- Reduced frame drops while typing in other apps (async `SetWindowRgn` with `bRedraw = false`, empty `rf-glass` shape when hidden, smart z-order check, background cover-watch thread, diffed media/volume events, adaptive 8 ms / 32 ms polling).
- Added `Close with rustyfiles` (`--quit-with`) and brief mini bar flash on song change.
- Log file: `%APPDATA%\rustyisland\log.txt`.

0.3.4: long titles scroll like Spotify's (a hover starts one round trip that carries on without the pointer, rests at the end,
comes back at the same speed, and holds still when the pointer returns); the window is cut to exactly the island's shape, so
no dark line shows under the rim.
