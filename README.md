# Death By Media

A Windows desktop app for converting video, audio and images, and for downloading videos from links. Everything goes through one queue that runs a job at a time, keeps its place across restarts, and never touches your source files.

It is written in Rust with egui and uses FFmpeg, ffprobe, yt-dlp and Deno as separate tools. No .NET, Electron or web server is involved. Local conversions work offline and nothing is uploaded.

![The Convert page with four files staged and the output panel set to MP4](docs/screenshot-convert.png)

## Features

- **Convert.** Add files with the file picker, by dragging them onto the window, or from the command line. The app reads each file's size, length and resolution and makes a thumbnail. Duplicates are skipped. Tick the files you want, pick Video, Audio or Image output and adjust the settings.
- **Formats.** Video: MP4, MKV, MOV, WebM, AVI, FLV and animated GIF. Audio: MP3, M4A, FLAC, WAV, AAC and OGG. Image: PNG, JPG, WebP, BMP, TIFF, GIF and ICO. Audio output can pull the soundtrack out of a video, and Image output exports one frame.
- **Queue.** *Add to queue* saves the jobs with their settings and leaves a stopped queue stopped. *Convert files* also starts it. You can pause after the current job or cancel a single job. Canceling stops the whole process tree and removes partial output.
- **History.** Finished, failed and canceled jobs, with the full tool output for failures. You can retry with a fresh file name, open the output folder, or clear the list without deleting any converted files.
- **Download.** Queue one HTTP(S) link at a time as MP4, WebM, MKV or MP3, capped at best available, 4K, 1080p or 720p. Whether a site works, and any sign-in it needs, is reported by yt-dlp.
- **Safe output.** Each file is written to a temporary folder on the destination drive and moved into place only when it's finished. Existing files are never overwritten. Tool arguments are passed directly, never through a shell.

Hardware acceleration is used for decoding only. Encoding always uses the codec you pick.

## Install

Run `DeathByMedia-Setup-<version>-win-x64.exe` from the releases page. It installs for the current user into `%LOCALAPPDATA%\Programs\DeathByMedia`, with FFmpeg, ffprobe, yt-dlp and Deno included. Close the app before upgrading. Your saved queue, history and converted files are kept.

## Build from source

You need Windows x64 and an internet connection for the first build.

```powershell
./scripts/Setup-Rust.ps1          # optional: a toolchain inside the project, PATH untouched
. ./scripts/Use-Rust.ps1          # use that toolchain in this shell
./scripts/Get-Dependencies.ps1    # downloads FFmpeg, yt-dlp and Deno into tools/media
cargo run --locked
```

To package the app and build the installer:

```powershell
./scripts/Build.ps1               # add -SkipDependencies to reuse downloaded tools
```

The app ends up in `artifacts/publish/win-x64`. Keep the executable and its `Tools` folder together. The installer and its SHA-256 checksum are written to `outputs/`.

## Tests

```powershell
cargo test --locked

# Include real conversions with the downloaded tools (Build.ps1 requires this)
$env:DEATHBYMEDIA_TEST_TOOLS = "$PWD/tools/media"
cargo test --locked

cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
./scripts/Test-Installer.ps1      # install, upgrade and uninstall under isolated app IDs
```

A smoke test opens the window, renders all five pages, saves a screenshot of each and closes:

```powershell
$env:DEATHBYMEDIA_DATA_DIR = "$PWD/work/gui-smoke"
cargo run --locked -- --smoke-test
```

## Saved data

The queue, history and settings live in `%LOCALAPPDATA%\DeathByMediaRust`. To keep them somewhere else, set `DEATHBYMEDIA_DATA_DIR`, or create a `portable-data` folder next to the executable. Only one running copy can use a data folder at a time. If the saved state is ever corrupt, the file is kept as it is and the app tells you at startup.

Records from the earlier C# version can be brought over from **Settings**, under **Import from the C# app**. Close that app first, then pick its `state.json`. The file is only read, and the queue and history here must be empty. Imported waiting jobs stay paused, and jobs that were running are marked as interrupted.

## Interface

The interface is dense and editor-like, modeled on GPUI and Zed. It uses graphite surfaces, hairline borders, a single blue accent and a status bar that shows the queue state. Text is Segoe UI, with Consolas for sizes, lengths and paths. Monochrome mode in Settings turns every accent gray and leaves thumbnails in color.

## License

The application code is MIT licensed. FFmpeg (GPL), yt-dlp, Deno and the Rust dependencies keep their own licenses. See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for versions, sources and what redistribution requires.

Earlier versions of Death By Media, built with Electron, are in the archived [DeathByMedia-Electron](https://github.com/EmreSonal/DeathByMedia-Electron) repository.
