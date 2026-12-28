# Cutty

![Cutty logo](logo.png)

**One long recording in. Tagged songs out.**

Cutty splits a single long audio file (for example a vinyl rip or a full album bounce from your DAW)
into songs and writes the tags for you.

## What it does

- Drop in a WAV, FLAC, MP3, M4A or OGG file. Silence at the start and end is detected and trimmed.
- Type artist and album. Cutty looks up track titles, lengths, year and cover on [MusicBrainz](https://musicbrainz.org)
  and the [Cover Art Archive](https://coverartarchive.org).
- Cuts are placed at the quietest spot near each expected song end. Songs that run into each other
  (no gaps) have their own switch.
- Drag the handles on the waveform to fix any cut. Click a handle, or let go of it, to hear 4 seconds before and after.
  Arrow keys nudge a cut, Space plays or stops.
- Optional loudness match to streaming level (-14 LUFS, EBU R128) with a peak limiter.
- Export as FLAC with title, artist, album, track number, year and embedded cover.

## Requirements

- Linux (tested on Arch / GNOME, Wayland). The code is plain Tauri 2 and should also build on other systems.
- [`ffmpeg`](https://ffmpeg.org) and `ffplay` on your `PATH`.
- WebKitGTK 4.1 (Linux).

## Build

```sh
pnpm install
cd src-tauri
cargo build --release
./target/release/cutty "path/to/recording.wav"
```

You need Rust, `pnpm` and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/).

## Notes

- The song list comes from MusicBrainz. Cutty asks at most one question per second, as their rules require.
  A search can take up to a minute.
- Cutty is made for your own recordings. It does not remove copy protection.

## License

MIT. See [LICENSE](LICENSE).

Made by Zero Ghost Development.
