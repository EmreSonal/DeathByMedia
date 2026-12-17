use crate::models::*;
use anyhow::{Result, bail, ensure};
use std::path::{Path, PathBuf};

pub fn formats(kind: MediaKind) -> &'static [&'static str] {
    match kind {
        MediaKind::Video => &["mp4", "mkv", "mov", "webm", "avi", "flv", "gif"],
        MediaKind::Audio => &["mp3", "m4a", "flac", "wav", "aac", "ogg"],
        MediaKind::Image => &["png", "jpg", "webp", "bmp", "tiff", "gif", "ico"],
        MediaKind::Download => &["mp4", "webm", "mkv", "mp3"],
    }
}

pub fn codecs(format: &str) -> &'static [&'static str] {
    match format {
        "webm" => &["libvpx-vp9"],
        "avi" => &["mpeg4"],
        "flv" => &["libx264"],
        "gif" => &["gif"],
        _ => &["libx264", "libx265"],
    }
}

pub fn validate(o: &ConversionOptions, input: Option<&MediaFile>) -> Result<()> {
    ensure!(
        formats(o.kind).contains(&o.format.as_str()),
        "Choose a supported output format."
    );
    if o.kind == MediaKind::Video && o.format != "gif" {
        ensure!(
            codecs(&o.format).contains(&o.codec.as_str()),
            "The selected codec is incompatible with {}.",
            o.format
        );
    }
    ensure!(
        (0..=16384).contains(&o.width) && (0..=16384).contains(&o.height),
        "Dimensions must be between 0 and 16384."
    );
    ensure!(
        (0..=51).contains(&o.crf) && (1..=100).contains(&o.image_quality),
        "Quality is out of range."
    );
    ensure!(
        (32..=320).contains(&o.audio_bitrate)
            && (0..=120).contains(&o.fps)
            && (0..=192000).contains(&o.sample_rate),
        "Bitrate, frame rate or sample rate is out of range."
    );
    ensure!(
        ["fast", "medium", "slow"].contains(&o.preset.as_str()),
        "Choose a supported speed preset."
    );
    if let Some(file) = input {
        match o.kind {
            MediaKind::Video => ensure!(
                file.kind == MediaKind::Video,
                "{} is not a video.",
                file.name
            ),
            MediaKind::Audio => ensure!(file.has_audio, "{} has no audio track.", file.name),
            MediaKind::Image => ensure!(
                file.kind == MediaKind::Image,
                "{} is not an image.",
                file.name
            ),
            MediaKind::Download => bail!("Use the Download page for video links."),
        }
    }
    Ok(())
}

pub fn validate_url(input: &str) -> Result<()> {
    let url = url::Url::parse(input)?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none(),
        "Enter an HTTP(S) video link without credentials."
    );
    Ok(())
}

pub fn path_key(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let key = absolute.to_string_lossy().into_owned();
    if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    }
}

pub fn output_path(
    input: &Path,
    folder: Option<&Path>,
    format: &str,
    reserved: &[PathBuf],
) -> Result<PathBuf> {
    ensure!(
        format.chars().all(|c| c.is_ascii_alphanumeric()),
        "Invalid output extension."
    );
    let input = std::path::absolute(input)?;
    let root =
        std::path::absolute(folder.unwrap_or_else(|| input.parent().unwrap_or(Path::new("."))))?;
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    for index in 1..100000 {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!(" ({index})")
        };
        let path = root.join(format!("{stem}_converted{suffix}.{format}"));
        if !path.exists()
            && path_key(&path) != path_key(&input)
            && !reserved.iter().any(|p| path_key(p) == path_key(&path))
        {
            return Ok(path);
        }
    }
    bail!("Could not find an unused output filename.")
}

pub fn build(job: &ConversionJob, output: &Path) -> Result<Vec<String>> {
    let o = &job.options;
    validate(o, None)?;
    let mut args: Vec<String> = [
        "-hide_banner",
        "-nostdin",
        "-n",
        "-loglevel",
        "warning",
        "-progress",
        "pipe:1",
        "-stats_period",
        "0.3",
    ]
    .map(str::to_string)
    .to_vec();
    let mut add = |values: &[&str]| args.extend(values.iter().map(|s| s.to_string()));
    let gif = o.kind == MediaKind::Video && o.format == "gif";
    if o.kind == MediaKind::Video && !gif && o.hardware_acceleration {
        add(&["-hwaccel", "auto"]);
    }
    add(&["-i", &job.input]);
    match o.kind {
        MediaKind::Video if gif => {
            let resize = if o.width > 0 {
                format!(",scale={}:-1:flags=lanczos", o.width)
            } else {
                String::new()
            };
            let filter = format!(
                "[0:V:0]fps={}{resize},split[frames][colors];[colors]palettegen=stats_mode=single[palette];[frames][palette]paletteuse=new=1:dither=sierra2_4a[gif]",
                if o.fps > 0 { o.fps } else { 15 }
            );
            add(&[
                "-filter_complex",
                &filter,
                "-map",
                "[gif]",
                "-an",
                "-sn",
                "-dn",
                "-c:v",
                "gif",
                "-loop",
                "0",
                "-fps_mode",
                "passthrough",
            ]);
        }
        MediaKind::Video => {
            add(&["-map", "0:V:0", "-map", "0:a:0?", "-c:v", &o.codec]);
            match o.codec.as_str() {
                "libx264" | "libx265" => add(&["-preset", &o.preset, "-crf", &o.crf.to_string()]),
                "libvpx-vp9" => add(&["-crf", &(o.crf + 10).to_string(), "-b:v", "0"]),
                _ => add(&["-q:v", &(o.crf / 4).clamp(2, 12).to_string()]),
            }
            let scale = if o.width > 0 {
                format!("scale={}:-2", o.width)
            } else {
                "scale=trunc(iw/2)*2:trunc(ih/2)*2".into()
            };
            add(&["-vf", &scale, "-pix_fmt", "yuv420p"]);
            if o.fps > 0 {
                add(&["-r", &o.fps.to_string()]);
            }
            add(&[
                "-c:a",
                match o.format.as_str() {
                    "webm" => "libopus",
                    "avi" => "libmp3lame",
                    _ => "aac",
                },
                "-b:a",
                &format!("{}k", o.audio_bitrate),
            ]);
            if matches!(o.format.as_str(), "mp4" | "mov") {
                add(&["-movflags", "+faststart"]);
            }
        }
        MediaKind::Audio => {
            add(&[
                "-map",
                "0:a:0",
                "-vn",
                "-c:a",
                match o.format.as_str() {
                    "mp3" => "libmp3lame",
                    "flac" => "flac",
                    "wav" => "pcm_s16le",
                    "ogg" => "libvorbis",
                    _ => "aac",
                },
            ]);
            if !matches!(o.format.as_str(), "flac" | "wav") {
                add(&["-b:a", &format!("{}k", o.audio_bitrate)]);
            }
            if o.sample_rate > 0 {
                add(&["-ar", &o.sample_rate.to_string()]);
            }
        }
        MediaKind::Image => {
            add(&["-map", "0:V:0", "-frames:v", "1", "-update", "1"]);
            if o.format == "jpg" {
                add(&[
                    "-q:v",
                    &(31 - o.image_quality * 29 / 100).clamp(2, 31).to_string(),
                ]);
            }
            if o.format == "webp" {
                add(&["-quality", &o.image_quality.to_string()]);
            }
            if o.format == "ico" {
                add(&[
                    "-vf",
                    "scale=256:256:force_original_aspect_ratio=decrease,pad=256:256:(ow-iw)/2:(oh-ih)/2:color=black@0",
                    "-pix_fmt",
                    "bgra",
                ]);
            } else if o.width > 0 || o.height > 0 {
                add(&[
                    "-vf",
                    &format!(
                        "scale={}:{}",
                        if o.width > 0 { o.width } else { -1 },
                        if o.height > 0 { o.height } else { -1 }
                    ),
                ]);
            }
        }
        MediaKind::Download => bail!("Downloads use yt-dlp."),
    }
    args.push(output.to_string_lossy().into_owned());
    Ok(args)
}
