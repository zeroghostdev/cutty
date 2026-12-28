# Cutty

<p align="center"><img src="logo.png" alt="Cutty logo" width="120"></p>

**One long recording in. Tagged songs out.**

You only type artist and album. Cutty finds the song titles, places every cut, loads the cover and writes the tags.

Cutty splits a single long audio file (a vinyl or CD rip, a tape, or a full album bounce from your DAW)
into songs and writes the tags for you.

<p align="center"><img src="docs/demo.gif" alt="Cutty in action: it finds the album, places every cut, names the songs, loads the cover and exports" width="760"></p>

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

<p align="center">
  <img src="docs/screenshots/waveform.png" alt="Waveform with colored songs and draggable cut handles" width="760">
</p>
<p align="center">
  <img src="docs/screenshots/search.png" alt="Searching for the album" width="370">
  <img src="docs/screenshots/songs.png" alt="Song list and finished export" width="370">
</p>

## Download

Get the app for Windows and Linux from the [Releases page](https://github.com/zeroghostdev/cutty/releases).
Install it and start it. ffmpeg is already inside, you do not need to install anything else.

| System | File |
|---|---|
| Windows | `Cutty_x64-setup.exe` or the `.msi` |
| Linux | `.AppImage`, `.deb` or `.rpm` |

The apps are not code-signed yet, so your system warns once:

- **Windows:** SmartScreen says "Windows protected your PC". Click *More info*, then *Run anyway*.
- **Linux (AppImage):** make the file executable first (`chmod +x Cutty_*.AppImage`).

macOS is not available yet. You can build it yourself (see below).

## Build it yourself

You need Rust, `pnpm` and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/)
(on Linux also `alsa-lib`, for the sound preview).

```sh
pnpm install
scripts/fetch-ffmpeg.sh          # downloads the ffmpeg that gets bundled
cd src-tauri
cargo build --release
./target/release/cutty "path/to/recording.wav"
```

## Notes

- The song list comes from MusicBrainz. Cutty asks at most one question per second, as their rules require.
  A search can take up to a minute.
- Cutty is made for your own recordings. It does not remove copy protection.
- Third-party software and licenses (FFmpeg, MusicBrainz, ...): see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- The animation uses a made-up recording with the song lengths of *The Slip* by Nine Inch Nails, which the band released
  under Creative Commons (CC BY-NC-SA). Titles and cover were found by Cutty itself. The screenshots show another made-up recording.

## License

MIT. See [LICENSE](LICENSE).

Made by Zero Ghost Development.
