use anyhow::{Context, Result, bail};
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct Canceled;
impl std::fmt::Display for Canceled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Canceled")
    }
}
impl std::error::Error for Canceled {}

#[derive(Clone, Default)]
pub struct Cancellation(pub Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn check(&self) -> Result<()> {
        if self.0.load(Ordering::SeqCst) {
            Err(Canceled.into())
        } else {
            Ok(())
        }
    }
}

pub fn command(executable: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(executable);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd
}

pub struct ProcessResult {
    pub code: i32,
    pub output: String,
    pub error: String,
}

pub fn run(
    executable: &Path,
    args: &[String],
    cancel: &Cancellation,
    timeout: Option<Duration>,
    mut report: impl FnMut(&str),
) -> Result<ProcessResult> {
    cancel.check()?;
    let mut child = command(executable)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Could not start {}", executable.display()))?;
    let (tx, rx) = mpsc::channel();
    fn pump(
        reader: impl Read + Send + 'static,
        tx: mpsc::Sender<(bool, String)>,
        stdout: bool,
    ) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut buffer = Vec::new();
            loop {
                buffer.clear();
                match reader.read_until(b'\n', &mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if tx
                            .send((stdout, String::from_utf8_lossy(&buffer).into_owned()))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        })
    }
    let out = pump(child.stdout.take().unwrap(), tx.clone(), true);
    let err = pump(child.stderr.take().unwrap(), tx, false);
    let started = Instant::now();
    let mut output = String::new();
    let mut error = String::new();
    let mut interrupted = false;
    let mut timed_out = false;
    fn append(buffer: &mut String, line: &str) {
        buffer.push_str(line);
        if buffer.len() > 256_000 {
            let mut boundary = buffer.len() - 192_000;
            while !buffer.is_char_boundary(boundary) {
                boundary += 1;
            }
            buffer.drain(..boundary);
        }
    }
    let status = loop {
        for (stdout, line) in rx.try_iter() {
            if stdout {
                append(&mut output, &line);
                report(line.trim());
            } else {
                append(&mut error, &line);
            }
        }
        if !interrupted
            && (cancel.check().is_err() || timeout.is_some_and(|limit| started.elapsed() >= limit))
        {
            interrupted = true;
            timed_out = cancel.check().is_ok();
            #[cfg(windows)]
            {
                let _ = command("taskkill.exe")
                    .args(["/PID", &child.id().to_string(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            let _ = child.kill();
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(15));
    };
    let _ = out.join();
    let _ = err.join();
    for (stdout, line) in rx {
        if stdout {
            append(&mut output, &line);
            report(line.trim());
        } else {
            append(&mut error, &line);
        }
    }
    cancel.check()?;
    if timed_out {
        bail!("Reading this file timed out.");
    }
    Ok(ProcessResult {
        code: status.code().unwrap_or(-1),
        output,
        error,
    })
}

#[derive(Clone)]
pub struct ToolLocator {
    pub bundled: PathBuf,
    pub override_folder: String,
}
impl ToolLocator {
    pub fn find(&self, name: &str) -> Result<PathBuf> {
        let executable = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.into()
        };
        let mut folders = vec![];
        if !self.override_folder.trim().is_empty() {
            folders.push(PathBuf::from(&self.override_folder));
        }
        folders.push(self.bundled.clone());
        folders.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/media"));
        folders.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        for folder in folders {
            let path = folder.join(&executable);
            if path.is_file() {
                return Ok(std::path::absolute(path)?);
            }
        }
        bail!(
            "{executable} is missing. Choose a tools folder in Settings or run scripts/Get-Dependencies.ps1."
        )
    }
}
