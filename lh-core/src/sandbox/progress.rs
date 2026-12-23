use rust_i18n::t;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use microsandbox::{CreationProgress, StartupPhase, sandbox::PullProgress};

pub(super) const TEXT_PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
pub(super) const STRUCTURED_PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxProgressStage {
    CheckingRuntime,
    DownloadingRuntime,
    RetryingRuntime,
    ResolvingImage,
    DownloadingImage,
    ExtractingLayer,
    AssemblingImage,
    BootingSandbox,
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxProgress {
    pub stage: SandboxProgressStage,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub message: String,
}

impl SandboxProgress {
    pub(super) fn status(stage: SandboxProgressStage, message: String) -> Self {
        Self {
            stage,
            downloaded_bytes: None,
            total_bytes: None,
            message,
        }
    }

    pub(super) fn download(
        stage: SandboxProgressStage,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        message: String,
    ) -> Self {
        Self {
            stage,
            downloaded_bytes: Some(downloaded_bytes),
            total_bytes,
            message,
        }
    }
}

pub(super) struct ProgressTracker {
    layer_count: usize,
    total_download_bytes: Option<u64>,
    layer_downloaded: HashMap<usize, u64>,
    last_emit: Option<Instant>,
    last_progress: Option<SandboxProgress>,
}

impl ProgressTracker {
    pub(super) fn new() -> Self {
        Self {
            layer_count: 0,
            total_download_bytes: None,
            layer_downloaded: HashMap::new(),
            last_emit: None,
            last_progress: None,
        }
    }

    pub(super) fn track_event(
        &mut self,
        event: CreationProgress,
        min_interval: Duration,
    ) -> Option<SandboxProgress> {
        let (progress, force) = match event {
            CreationProgress::Pull(pull) => match pull {
                PullProgress::Resolving { reference } => (
                    SandboxProgress::status(
                        SandboxProgressStage::ResolvingImage,
                        t!(
                            crate::sandbox::strings::PROGRESS_PULLING_IMAGE,
                            reference = reference
                        )
                        .to_string(),
                    ),
                    true,
                ),
                PullProgress::Resolved {
                    reference,
                    layer_count,
                    total_download_bytes,
                    ..
                } => {
                    self.layer_count = layer_count;
                    self.total_download_bytes = total_download_bytes;
                    let size = total_download_bytes
                        .map(|bytes| format!(", {}", format_bytes(bytes)))
                        .unwrap_or_default();
                    (
                        SandboxProgress {
                            stage: SandboxProgressStage::ResolvingImage,
                            downloaded_bytes: None,
                            total_bytes: total_download_bytes,
                            message: t!(
                                crate::sandbox::strings::PROGRESS_PULLING_IMAGE_LAYERS,
                                reference = reference,
                                layer_count = layer_count.to_string(),
                                size = size.as_str()
                            )
                            .to_string(),
                        },
                        true,
                    )
                }
                PullProgress::LayerDownloadProgress {
                    layer_index,
                    downloaded_bytes,
                    ..
                } => {
                    self.layer_downloaded.insert(layer_index, downloaded_bytes);
                    let downloaded: u64 = self.layer_downloaded.values().copied().sum();
                    let complete = self
                        .total_download_bytes
                        .is_some_and(|total| total > 0 && downloaded >= total);
                    (
                        SandboxProgress::download(
                            SandboxProgressStage::DownloadingImage,
                            downloaded,
                            self.total_download_bytes,
                            self.download_label(downloaded),
                        ),
                        complete,
                    )
                }
                PullProgress::LayerDownloadComplete {
                    layer_index,
                    downloaded_bytes,
                    ..
                } => {
                    self.layer_downloaded.insert(layer_index, downloaded_bytes);
                    let downloaded: u64 = self.layer_downloaded.values().copied().sum();
                    let complete = self
                        .total_download_bytes
                        .is_some_and(|total| total > 0 && downloaded >= total);
                    (
                        SandboxProgress::download(
                            SandboxProgressStage::DownloadingImage,
                            downloaded,
                            self.total_download_bytes,
                            self.download_label(downloaded),
                        ),
                        complete,
                    )
                }
                PullProgress::LayerDownloadVerifying { .. } => return None,
                PullProgress::LayerMaterializeStarted { layer_index, .. } => {
                    let count = self.layer_count.max(layer_index + 1);
                    (
                        SandboxProgress::status(
                            SandboxProgressStage::ExtractingLayer,
                            t!(
                                crate::sandbox::strings::PROGRESS_EXTRACTING_LAYER,
                                index = (layer_index + 1).to_string(),
                                count = count.to_string()
                            )
                            .to_string(),
                        ),
                        false,
                    )
                }
                PullProgress::LayerMaterializeProgress { .. }
                | PullProgress::LayerMaterializeWriting { .. }
                | PullProgress::LayerMaterializeComplete { .. } => return None,
                PullProgress::StitchMergingTrees { .. }
                | PullProgress::StitchWritingFsmeta
                | PullProgress::StitchWritingVmdk => (
                    SandboxProgress::status(
                        SandboxProgressStage::AssemblingImage,
                        t!(crate::sandbox::strings::PROGRESS_ASSEMBLING).to_string(),
                    ),
                    true,
                ),
                PullProgress::StitchComplete | PullProgress::Complete { .. } => (
                    SandboxProgress::status(
                        SandboxProgressStage::BootingSandbox,
                        t!(crate::sandbox::strings::PROGRESS_BOOTING).to_string(),
                    ),
                    true,
                ),
            },
            CreationProgress::Startup(startup) => match startup.phase {
                StartupPhase::Activating => (
                    SandboxProgress::status(
                        SandboxProgressStage::BootingSandbox,
                        t!(crate::sandbox::strings::PROGRESS_BOOTING).to_string(),
                    ),
                    true,
                ),
                _ => return None,
            },
        };

        if !force
            && self
                .last_emit
                .is_some_and(|previous| previous.elapsed() < min_interval)
        {
            return None;
        }
        if self.last_progress.as_ref() == Some(&progress) {
            return None;
        }
        self.last_emit = Some(Instant::now());
        self.last_progress = Some(progress.clone());
        Some(progress)
    }

    fn download_label(&self, downloaded: u64) -> String {
        match self.total_download_bytes {
            Some(total) if total > 0 => {
                let pct = ((downloaded.min(total) as f64 / total as f64) * 100.0).round() as u64;
                t!(
                    crate::sandbox::strings::PROGRESS_DOWNLOADING_DETAIL,
                    downloaded = format_bytes(downloaded.min(total)),
                    total = format_bytes(total),
                    pct = pct.to_string()
                )
                .to_string()
            }
            _ => t!(
                crate::sandbox::strings::PROGRESS_DOWNLOADING,
                downloaded = format_bytes(downloaded)
            )
            .to_string(),
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    let value = bytes as f64;
    if value >= MIB {
        format!("{:.1} MiB", value / MIB)
    } else if value >= KIB {
        format!("{:.0} KiB", value / KIB)
    } else {
        format!("{bytes} B")
    }
}
