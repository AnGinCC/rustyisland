# rustyisland

A notch / pill / island for Windows, as a [rustyfiles](https://github.com/gelenmedya/rustyfiles) add-on.

It sits at the top of the screen and opens when you hover it. Three things, done well:

- **Notifications**: Windows toasts appear in the island instead of as pop-ups.
- **Music**: what is playing, with play/pause, previous, next and a progress bar (any app that shows up in Windows' media controls).
- **Clipboard**: a history of what you copied, with pins. Click an entry to copy it again.

## Look

| Setting | Options |
| --- | --- |
| Style | Notch (flush with the top edge) or Pill (floating, with a gap to the top edge) |
| Backdrop | HyperGlass and Acrylic use the system blur with a dark tint (not rustyfiles' own glass engine), Mica and Mica Alt use the system material, Solid is plain dark |
| Size | 60 % to 160 % |
| Opening | on hover (with a delay you set) or on click |
| Full screen | hides while a video or game is full screen |
| Maximized | optionally hides while a window is maximized (off by default) |

## Notifications: turn Windows' pop-ups off

rustyisland reads the toasts Windows receives. It cannot stop Windows from also showing them, so you get each one twice
unless you switch Windows' pop-ups off: **Settings › System › Notifications › Notification banners** (per app, or turn the
banners off for all). Notifications still reach the Action Center and rustyisland.

## Privacy

- The clipboard history lives in memory. It is written to disk only if you turn on **Keep clipboard history after a restart**.
- Copies that password managers mark as sensitive (Windows' "exclude from history" formats) are never recorded.
- Nothing leaves your PC; rustyisland makes no network requests.

## Settings

`%APPDATA%\rustyisland\settings.toml`, created on first run; every field is optional. Changes are picked up while the
island runs.

## Building

```
cargo test -p island-core          # the logic, runs anywhere
cargo build --release -p rustyisland   # Windows 10/11, needs the MSVC build tools
```

`crates/island-core` has the logic with no Windows or GPUI in it (settings, layout, springs, hover rules, clipboard
history, notification feed); `crates/rustyisland` is the Windows program.

MIT licensed.

## Status

0.2.1 is experimental: it builds in CI and its logic is unit-tested, but it has had little time on real PCs.
New in 0.2: Settings tab in the island, clipboard search, several monitors (follows the pointer), cover art + player
icon + seek + volume, a mini bar while a song plays, backdrops, hides for maximized windows (optional), single instance
(starting it again opens Settings), `rustyisland.exe --quit`, log at `%APPDATA%\rustyisland\log.txt`.

0.2.1: moved to the same GPUI stack as rustyfiles and HyperTask. HyperGlass is the real glass engine now, Mica, Mica Alt
and Acrylic are the system materials (they were all grey before), the window is transparent outside the island (no white box),
the seek bar no longer steps back, and the cover background is a smooth blur.
