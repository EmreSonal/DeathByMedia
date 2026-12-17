# Third-party components

Death By Media's application code is MIT licensed. Bundled components retain their own licenses.

* **FFmpeg and ffprobe 9.0.1**: Gyan.dev Windows essentials build, GPL version 3 or later. Full license and build documentation are included in `Tools/FFmpeg-LICENSE.txt` and `Tools/FFmpeg-README.txt`. Binaries: https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.0.1-essentials_build.zip. FFmpeg source: https://ffmpeg.org/releases/ffmpeg-9.0.1.tar.xz. The build README documents configuration and linked libraries. For redistribution, provide corresponding source for the exact FFmpeg build and its linked GPL components under their licenses; the application license does not replace these obligations.
* **yt-dlp 2026.08.19**: https://github.com/yt-dlp/yt-dlp/tree/2026.08.19. Project license included in `Tools/yt-dlp-LICENSE.txt`. Its standalone Windows executable also contains Python and other third-party code; see https://github.com/yt-dlp/yt-dlp#license for the executable's licensing and dependencies.
* **Rust application dependencies**: exact versions are in `Cargo.lock`. egui/eframe and rfd are MIT licensed; other crates retain their upstream licenses. `RUST-DEPENDENCY-LICENSES.txt` in the packaged app includes the dependency license texts collected during packaging.
* **Deno 2.9.6**: MIT and third-party notices, used only by yt-dlp for JavaScript challenges on video sites. License is in `Tools/Deno-LICENSE.txt`; source: https://github.com/denoland/deno/tree/v2.9.6. Deno is not used to render the application interface.
* **Inno Setup 7.1**: installer technology by Jordan Russell and Martijn Laan. https://jrsoftware.org/isinfo.php. Compiler is used at build time.

Exact downloaded executable hashes are recorded in `Tools/versions.json`. Media tools are separate child processes; no media is uploaded for local conversions.
