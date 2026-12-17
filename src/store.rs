use crate::{arguments, models::*};
use anyhow::{Context, Result, ensure};
use fs2::FileExt;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub struct StateStore {
    pub folder: PathBuf,
    _lock: File,
}
impl StateStore {
    pub fn open(folder: impl AsRef<Path>) -> Result<Self> {
        let folder = std::path::absolute(folder)?;
        fs::create_dir_all(&folder)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(folder.join("instance.lock"))?;
        lock.try_lock_exclusive()
            .context("Another Death By Media instance is already using this data folder.")?;
        Ok(Self {
            folder,
            _lock: lock,
        })
    }
    pub fn state_path(&self) -> PathBuf {
        self.folder.join("state.json")
    }
    pub fn read(path: &Path) -> Result<SavedState> {
        let state: SavedState = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            state.schema_version == 1,
            "Unsupported saved state version."
        );
        let mut ids = HashSet::new();
        let mut outputs = HashSet::new();
        for job in &state.jobs {
            ensure!(
                !job.input.trim().is_empty()
                    && !job.name.trim().is_empty()
                    && job.output.is_absolute(),
                "Incomplete saved job."
            );
            ensure!(ids.insert(job.id), "Duplicate saved job identifier.");
            ensure!(
                job.duration.is_finite() && job.duration >= 0.0 && job.progress.is_finite(),
                "Invalid saved progress or duration."
            );
            arguments::validate(&job.options, None)?;
            if job.options.kind == MediaKind::Download {
                arguments::validate_url(&job.input)?;
            }
            if !job.status.terminal() {
                ensure!(
                    outputs.insert(arguments::path_key(&job.output)),
                    "Duplicate queued output."
                );
            }
        }
        Ok(state)
    }
    pub fn load(&self) -> Result<SavedState> {
        if !self.state_path().exists() {
            return Ok(SavedState::default());
        }
        Self::read(&self.state_path()).with_context(|| format!("Could not read saved queue/history. Original data is preserved at {}. Repair or rename state.json and restart.", self.state_path().display()))
    }
    pub fn save(&self, state: &SavedState) -> Result<()> {
        let mut temporary = tempfile::NamedTempFile::new_in(&self.folder)?;
        serde_json::to_writer_pretty(&mut temporary, state)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(self.state_path())
            .map_err(|e| e.error)
            .context("Could not save queue/history.")?;
        Ok(())
    }
    pub fn log(&self, message: &str) -> Result<()> {
        let path = self.folder.join("errors.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 2_000_000) {
            let previous = path.with_extension("log.previous");
            if previous.exists() {
                fs::remove_file(&previous)?;
            }
            fs::rename(&path, previous)?;
        }
        writeln!(
            OpenOptions::new().create(true).append(true).open(path)?,
            "[{}] {message}\n",
            chrono::Utc::now().to_rfc3339()
        )?;
        Ok(())
    }
}

pub fn data_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os("DEATHBYMEDIA_DATA_DIR") {
        return folder.into();
    }
    let executable = std::env::current_exe().unwrap_or_default();
    let portable = executable
        .parent()
        .unwrap_or(Path::new("."))
        .join("portable-data");
    if portable.is_dir() {
        return portable;
    }
    PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .unwrap_or_else(|| ".".into()),
    )
    .join("DeathByMediaRust")
}
