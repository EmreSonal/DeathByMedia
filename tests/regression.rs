use death_by_media::{
    arguments, engine,
    models::*,
    process::{self, Cancellation, ToolLocator},
    queue::Queue,
    store::StateStore,
};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn tools() -> Option<ToolLocator> {
    std::env::var_os("DEATHBYMEDIA_TEST_TOOLS").map(|folder| ToolLocator {
        bundled: folder.into(),
        override_folder: String::new(),
    })
}
fn job(input: &Path, output: &Path, options: ConversionOptions) -> ConversionJob {
    ConversionJob::new(
        input.to_string_lossy().into_owned(),
        "sample".into(),
        output.into(),
        options,
        1.0,
    )
}
fn wait(mut predicate: impl FnMut() -> bool) {
    let start = Instant::now();
    while !predicate() {
        assert!(start.elapsed() < Duration::from_secs(30), "Queue timed out");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn validation_and_persistent_state() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    for url in [
        "file:///C:/secret",
        "ftp://example.com/a",
        "https://user:pass@example.com",
        "--exec=cmd",
        "not a link",
    ] {
        assert!(arguments::validate_url(url).is_err());
    }
    arguments::validate_url("https://example.com/watch?v=test")?;
    for options in [
        ConversionOptions {
            width: -1,
            ..Default::default()
        },
        ConversionOptions {
            fps: 121,
            ..Default::default()
        },
        ConversionOptions {
            audio_bitrate: 0,
            ..Default::default()
        },
        ConversionOptions {
            format: "webm".into(),
            ..Default::default()
        },
    ] {
        assert!(arguments::validate(&options, None).is_err());
    }
    let source = root.path().join("a file ü ;.mp4");
    fs::write(&source, b"original")?;
    let first = arguments::output_path(&source, None, "mp4", &[])?;
    fs::write(&first, b"existing")?;
    let second = arguments::output_path(&source, None, "mp4", &[])?;
    let third = arguments::output_path(&source, None, "mp4", std::slice::from_ref(&second))?;
    assert_ne!(first, second);
    assert_ne!(second, third);
    assert_eq!(fs::read(&source)?, b"original");
    let state_dir = root.path().join("state");
    let store = StateStore::open(&state_dir)?;
    assert!(
        StateStore::open(&state_dir).is_err(),
        "Data folder must be exclusively locked"
    );
    let mut interrupted = job(&source, &second, ConversionOptions::default());
    interrupted.status = JobStatus::Running;
    store.save(&SavedState {
        jobs: vec![interrupted],
        ..Default::default()
    })?;
    let tools = ToolLocator {
        bundled: root.path().into(),
        override_folder: String::new(),
    };
    let mut queue = Queue::open(store, tools.clone())?;
    assert_eq!(
        queue.snapshot().state.jobs[0].status,
        JobStatus::Interrupted
    );
    assert!(queue.snapshot().paused);
    queue.clear_history()?;
    let waiting = job(&source, &second, ConversionOptions::default());
    assert!(
        queue
            .enqueue(vec![waiting.clone(), waiting.clone()])
            .is_err()
    );
    assert!(queue.snapshot().state.jobs.is_empty());
    queue.enqueue(vec![waiting.clone()])?;
    queue.close()?;
    drop(queue);
    let mut queue = Queue::open(StateStore::open(&state_dir)?, tools.clone())?;
    assert_eq!(queue.snapshot().state.jobs[0].status, JobStatus::Queued);
    assert!(queue.snapshot().paused);
    // A failed save must leave the queued record intact.
    let state_file = state_dir.join("state.json");
    let original = fs::read(&state_file)?;
    fs::remove_file(&state_file)?;
    fs::create_dir(&state_file)?;
    assert!(queue.cancel(waiting.id).is_err());
    assert_eq!(queue.snapshot().state.jobs[0].status, JobStatus::Queued);
    fs::remove_dir(&state_file)?;
    fs::write(&state_file, original)?;
    queue.cancel(waiting.id)?;
    queue.clear_history()?;
    // Import actual .NET-compatible PascalCase JSON and UTC offset timestamps.
    let legacy = root.path().join("legacy.json");
    let mut json = serde_json::to_value(SavedState {
        jobs: vec![waiting],
        ..Default::default()
    })?;
    json["Jobs"][0]["AddedAt"] = "2026-09-05T15:30:00+03:00".into();
    fs::write(&legacy, serde_json::to_vec_pretty(&json)?)?;
    let legacy_bytes = fs::read(&legacy)?;
    queue.import(&legacy)?;
    assert_eq!(queue.snapshot().state.jobs.len(), 1);
    assert!(queue.snapshot().paused);
    assert_eq!(fs::read(&legacy)?, legacy_bytes);
    assert!(queue.import(&legacy).is_err());
    queue.close()?;
    drop(queue);
    fs::write(&state_file, b"{broken")?;
    assert!(Queue::open(StateStore::open(&state_dir)?, tools).is_err());
    assert_eq!(fs::read(&state_file)?, b"{broken");
    Ok(())
}

#[test]
fn real_media_formats_and_output_safety() -> anyhow::Result<()> {
    let Some(tools) = tools() else {
        eprintln!("Set DEATHBYMEDIA_TEST_TOOLS to run real-media checks.");
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let source = root.path().join("sample ü ; video.mp4");
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=160x90:rate=15",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=44100",
        "-t",
        "1",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        &source.to_string_lossy(),
    ]
    .map(str::to_string)
    .to_vec();
    let result = process::run(
        &tools.find("ffmpeg")?,
        &args,
        &Cancellation::default(),
        None,
        |_| {},
    )?;
    assert_eq!(result.code, 0, "{}", result.error);
    let media = engine::probe(&source, &tools, &Cancellation::default())?;
    assert!(media.has_audio && media.has_video && media.duration > 0.0);
    let original = fs::read(&source)?;
    for kind in [MediaKind::Video, MediaKind::Audio, MediaKind::Image] {
        for format in arguments::formats(kind) {
            let output = root.path().join(format!("{kind:?}.{format}"));
            let options = ConversionOptions {
                kind,
                format: (*format).into(),
                codec: arguments::codecs(format)[0].into(),
                width: if kind == MediaKind::Video { 128 } else { 0 },
                ..Default::default()
            };
            if kind != MediaKind::Image {
                arguments::validate(&options, Some(&media))?;
            }
            let convert = job(&source, &output, options);
            engine::execute(&convert, &tools, &Cancellation::default(), &mut |_| {})?;
            assert!(fs::metadata(&output)?.len() > 0);
            let result = engine::probe(&output, &tools, &Cancellation::default())?;
            if kind == MediaKind::Audio {
                assert!(result.has_audio && !result.has_video);
            }
            if kind == MediaKind::Video && *format != "gif" {
                assert!(result.has_video);
            }
            if *format == "gif" && kind == MediaKind::Video {
                assert!(result.duration > 0.5 && !result.has_audio);
            }
            // Existing outputs must survive another conversion attempt byte-for-byte.
            let bytes = fs::read(&output)?;
            assert!(
                engine::execute(&convert, &tools, &Cancellation::default(), &mut |_| {}).is_err()
            );
            assert_eq!(fs::read(&output)?, bytes);
        }
    }
    let image = engine::probe(
        &root.path().join("Image.png"),
        &tools,
        &Cancellation::default(),
    )?;
    assert!(arguments::validate(&ConversionOptions::default(), Some(&image)).is_err());
    assert!(
        arguments::validate(
            &ConversionOptions {
                kind: MediaKind::Audio,
                format: "mp3".into(),
                ..Default::default()
            },
            Some(&image)
        )
        .is_err()
    );
    let output = root.path().join("racing.mp4");
    let racing = job(&source, &output, ConversionOptions::default());
    assert!(
        engine::execute(&racing, &tools, &Cancellation::default(), &mut |_| {
            if !output.exists() {
                fs::write(&output, b"another writer").unwrap();
            }
        })
        .is_err()
    );
    assert_eq!(fs::read(&output)?, b"another writer");
    assert_eq!(fs::read(&source)?, original);
    assert!(!fs::read_dir(root.path())?.any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".deathbymedia-")
    }));
    // Kill an active FFmpeg process, not just a token canceled before spawning.
    let cancel = Cancellation::default();
    let later = cancel.clone();
    let canceler = thread::spawn(move || {
        thread::sleep(Duration::from_millis(250));
        later.cancel();
    });
    let args = [
        "-re",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440",
        "-t",
        "60",
        "-f",
        "null",
        "-",
    ]
    .map(str::to_string)
    .to_vec();
    let started = Instant::now();
    let result = process::run(&tools.find("ffmpeg")?, &args, &cancel, None, |_| {});
    canceler.join().unwrap();
    assert!(result.err().unwrap().is::<process::Canceled>());
    assert!(started.elapsed() < Duration::from_secs(5));
    Ok(())
}

#[test]
fn queue_runs_pauses_cancels_and_retries() -> anyhow::Result<()> {
    let Some(tools) = tools() else {
        eprintln!("Set DEATHBYMEDIA_TEST_TOOLS to run queue/media checks.");
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let source = root.path().join("source.wav");
    let args = [
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440",
        "-t",
        "2",
        &source.to_string_lossy(),
    ]
    .map(str::to_string)
    .to_vec();
    let result = process::run(
        &tools.find("ffmpeg")?,
        &args,
        &Cancellation::default(),
        None,
        |_| {},
    )?;
    assert_eq!(result.code, 0, "{}", result.error);
    let options = ConversionOptions {
        kind: MediaKind::Audio,
        format: "mp3".into(),
        ..Default::default()
    };
    let first = job(&source, &root.path().join("first.mp3"), options.clone());
    let second = job(&source, &root.path().join("second.mp3"), options.clone());
    let mut queue = Queue::open(StateStore::open(root.path().join("data"))?, tools)?;
    queue.enqueue(vec![first.clone(), second.clone()])?;
    assert!(queue.snapshot().paused);
    queue.start();
    wait(|| queue.snapshot().active);
    queue.pause();
    wait(|| !queue.snapshot().active);
    assert_eq!(queue.snapshot().state.jobs[0].status, JobStatus::Completed);
    assert_eq!(queue.snapshot().state.jobs[1].status, JobStatus::Queued);
    queue.cancel(second.id)?;
    assert_eq!(queue.snapshot().state.jobs[1].status, JobStatus::Canceled);
    queue.retry(second.id)?;
    assert_ne!(queue.snapshot().state.jobs[2].output, second.output);
    queue.start();
    wait(|| queue.snapshot().state.jobs[2].status.terminal());
    assert_eq!(queue.snapshot().state.jobs[2].status, JobStatus::Completed);
    let bad = job(
        &root.path().join("missing.wav"),
        &root.path().join("bad.mp3"),
        options,
    );
    queue.enqueue(vec![bad])?;
    queue.start();
    wait(|| queue.snapshot().state.jobs[3].status.terminal());
    assert_eq!(queue.snapshot().state.jobs[3].status, JobStatus::Failed);
    assert!(queue.snapshot().error.is_some());
    queue.clear_history()?;
    assert!(queue.snapshot().state.jobs.is_empty());
    assert!(first.output.is_file());
    queue.close()?;
    Ok(())
}
