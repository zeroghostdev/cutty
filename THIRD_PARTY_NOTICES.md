# Third-party notices

## FFmpeg

Cutty ships an unmodified FFmpeg binary next to the app (`cutty-ffmpeg`). It reads, cuts, measures and writes the audio.
Cutty starts it as a separate program.

- FFmpeg is licensed under the GPL (this build) and LGPL. See <https://ffmpeg.org/legal.html>.
- The binaries come from [eugeneware/ffmpeg-static](https://github.com/eugeneware/ffmpeg-static), release `b6.1.1`.
  Their license files and the build information are in that release. The Linux build is the static build
  from <https://johnvansickle.com/ffmpeg/> (FFmpeg 7.0.2).
- Source code of FFmpeg: <https://ffmpeg.org/download.html>. The exact version is printed by `cutty-ffmpeg -version`.

## Data services

- [MusicBrainz](https://musicbrainz.org): song titles, lengths and dates (data is CC0).
- [Cover Art Archive](https://coverartarchive.org): cover images.

## Libraries

Cutty is built with [Tauri](https://tauri.app) (MIT / Apache-2.0), [rodio](https://github.com/RustAudio/rodio)
(MIT / Apache-2.0) and other open source crates. See `src-tauri/Cargo.lock` for the full list.
