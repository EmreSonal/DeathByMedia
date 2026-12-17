use crate::{
    arguments,
    models::*,
    process::{self, Cancellation, ToolLocator},
};
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path, time::Duration};

pub fn probe(path: &Path, tools: &ToolLocator, cancel: &Cancellation) -> Result<MediaFile> {
    let path = path
        .canonicalize()
        .context("The source file does not exist.")?;
    let metadata = fs::metadata(&path)?;
    ensure!(
        metadata.is_file() && metadata.len() > 0,
        "Select a nonempty media file."
    );
    let args = vec![
        "-v".into(),
        "error".into(),
        "-print_format".into(),
        "json".into(),
        "-show_format".into(),
        "-show_streams".into(),
        path.to_string_lossy().into_owned(),
    ];
    let result = process::run(
        &tools.find("ffprobe")?,
        &args,
        cancel,
        Some(Duration::from_secs(30)),
        |_| {},
    )?;
    ensure!(
        result.code == 0,
        "Cannot read {}.\n{}",
        path.display(),
        result.error
    );
    let json: serde_json::Value = serde_json::from_str(&result.output)?;
    let streams = json["streams"]
        .as_array()
        .context("No media streams found.")?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let audio = streams.iter().any(|s| s["codec_type"] == "audio");
    ensure!(
        video.is_some() || audio,
        "No supported audio, video or image stream found."
    );
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let image = [
        "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "ico", "avif",
    ]
    .contains(&extension.as_str());
    let duration = json["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or_default();
    Ok(MediaFile {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        path,
        kind: if image {
            MediaKind::Image
        } else if video.is_some() {
            MediaKind::Video
        } else {
            MediaKind::Audio
        },
        size: metadata.len(),
        duration,
        width: video.and_then(|s| s["width"].as_u64()).unwrap_or_default() as u32,
        height: video.and_then(|s| s["height"].as_u64()).unwrap_or_default() as u32,
        has_audio: audio,
        has_video: video.is_some(),
    })
}

pub fn execute(
    job: &ConversionJob,
    tools: &ToolLocator,
    cancel: &Cancellation,
    progress: &mut dyn FnMut(f64),
) -> Result<()> {
    arguments::validate(&job.options, None)?;
    let folder = job.output.parent().context("Invalid output folder.")?;
    fs::create_dir_all(folder)?;
    ensure!(
        !job.output.exists(),
        "Output already exists. Retry to choose an unused filename."
    );
    let directory = tempfile::Builder::new()
        .prefix(".deathbymedia-")
        .tempdir_in(folder)?;
    let o = &job.options;
    let output = directory.path().join(format!(
        "{}.{}",
        if o.kind == MediaKind::Download {
            "download"
        } else {
            "output"
        },
        o.format
    ));
    let result = (|| {
        if o.kind == MediaKind::Download {
            arguments::validate_url(&job.input)?;
            let ffmpeg = tools.find("ffmpeg")?;
            let mut args: Vec<String> = [
                "--ignore-config",
                "--no-playlist",
                "--no-colors",
                "--newline",
                "--no-overwrites",
                "--js-runtimes",
                &format!("deno:{}", tools.find("deno")?.display()),
                "--progress-template",
                "download:progress:%(progress._percent_str)s",
                "--ffmpeg-location",
                &ffmpeg.parent().unwrap().to_string_lossy(),
                "-o",
                &directory.path().join("download.%(ext)s").to_string_lossy(),
            ]
            .map(str::to_string)
            .to_vec();
            if o.format == "mp3" {
                args.extend([
                    "-x".into(),
                    "--audio-format".into(),
                    "mp3".into(),
                    "--audio-quality".into(),
                    format!("{}K", o.audio_bitrate),
                ]);
            } else {
                let limit = if o.height > 0 {
                    format!("[height<={}]", o.height)
                } else {
                    String::new()
                };
                let selection = match o.format.as_str() {
                    "mp4" => format!("bv*[ext=mp4]{limit}+ba[ext=m4a]/b[ext=mp4]{limit}"),
                    "webm" => format!("bv*[ext=webm]{limit}+ba[ext=webm]/b[ext=webm]{limit}"),
                    _ => format!("bv*{limit}+ba/b{limit}"),
                };
                args.extend([
                    "-f".into(),
                    selection,
                    "--merge-output-format".into(),
                    o.format.clone(),
                    "--remux-video".into(),
                    o.format.clone(),
                ]);
            }
            args.extend(["--".into(), job.input.clone()]);
            let result = process::run(&tools.find("yt-dlp")?, &args, cancel, None, |line| {
                if let Some(value) = line
                    .strip_prefix("progress:")
                    .and_then(|s| s.trim().trim_end_matches('%').parse::<f64>().ok())
                {
                    progress(value.clamp(0.0, 99.0));
                }
            })?;
            ensure!(
                result.code == 0,
                "Download failed (exit {}).\n{}",
                result.code,
                result.error
            );
        } else {
            ensure!(
                Path::new(&job.input).is_file(),
                "The source file was moved or deleted."
            );
            ensure!(
                arguments::path_key(Path::new(&job.input)) != arguments::path_key(&job.output),
                "Output cannot replace the source."
            );
            let result = process::run(
                &tools.find("ffmpeg")?,
                &arguments::build(job, &output)?,
                cancel,
                None,
                |line| {
                    if job.duration > 0.0
                        && let Some(value) = line
                            .strip_prefix("out_time_us=")
                            .and_then(|s| s.parse::<f64>().ok())
                    {
                        progress((value / 1_000_000.0 / job.duration * 100.0).clamp(0.0, 99.0));
                    }
                },
            )?;
            ensure!(
                result.code == 0,
                "FFmpeg failed (exit {}).\n{}",
                result.code,
                result.error
            );
        }
        cancel.check()?;
        ensure!(
            fs::metadata(&output).is_ok_and(|m| m.len() > 0),
            "The media tool did not produce the requested output."
        );
        tempfile::TempPath::try_from_path(&output)?
            .persist_noclobber(&job.output)
            .map_err(|e| e.error)
            .context("Could not commit output without overwriting an existing file.")?;
        progress(100.0);
        Ok(())
    })();
    let cleanup = directory.close();
    match (result, cleanup) {
        (Err(error), Err(cleanup)) => {
            Err(error.context(format!("Temporary cleanup also failed: {cleanup}")))
        }
        (Err(error), _) => Err(error),
        (Ok(()), Err(cleanup)) => {
            Err(cleanup).context("Output saved, but temporary cleanup failed.")
        }
        (Ok(()), Ok(())) => Ok(()),
    }
}
