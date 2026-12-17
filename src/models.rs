use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MediaKind {
    #[default]
    Video,
    Audio,
    Image,
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Canceled,
    Interrupted,
}

impl JobStatus {
    pub fn terminal(self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }
}

#[derive(Debug, Clone)]
pub struct MediaFile {
    pub path: PathBuf,
    pub name: String,
    pub kind: MediaKind,
    pub size: u64,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub has_video: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ConversionOptions {
    pub kind: MediaKind,
    pub format: String,
    pub codec: String,
    pub width: i32,
    pub height: i32,
    pub crf: i32,
    pub preset: String,
    pub fps: i32,
    pub audio_bitrate: i32,
    pub sample_rate: i32,
    pub image_quality: i32,
    pub hardware_acceleration: bool,
}

impl Default for ConversionOptions {
    fn default() -> Self {
        Self {
            kind: MediaKind::Video,
            format: "mp4".into(),
            codec: "libx264".into(),
            width: 0,
            height: 0,
            crf: 20,
            preset: "medium".into(),
            fps: 0,
            audio_bitrate: 192,
            sample_rate: 0,
            image_quality: 90,
            hardware_acceleration: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ConversionJob {
    pub id: Uuid,
    pub input: String,
    pub name: String,
    pub output: PathBuf,
    pub options: ConversionOptions,
    pub duration: f64,
    pub status: JobStatus,
    pub progress: f64,
    pub error: Option<String>,
    pub added_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

impl ConversionJob {
    pub fn new(
        input: String,
        name: String,
        output: PathBuf,
        options: ConversionOptions,
        duration: f64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            input,
            name,
            output,
            options,
            duration,
            status: JobStatus::Queued,
            progress: 0.0,
            error: None,
            added_at: Utc::now(),
            finished_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub monochrome: bool,
    pub output_folder: String,
    pub tools_folder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SavedState {
    pub schema_version: u32,
    pub jobs: Vec<ConversionJob>,
    pub settings: AppSettings,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            schema_version: 1,
            jobs: vec![],
            settings: AppSettings::default(),
        }
    }
}
