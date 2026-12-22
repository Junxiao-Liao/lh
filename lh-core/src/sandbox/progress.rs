use rust_i18n::t;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use microsandbox::{CreationProgress, StartupPhase, sandbox::PullProgress};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

pub(super) struct ProgressTracker {
    layer_count: usize,
    total_download_bytes: Option<u64>,
    layer_downloaded: HashMap<usize, u64>,
    last_emit: Option<Instant>,
    last_message: String,
}

impl ProgressTracker {
    pub(super) fn new() -> Self {
        Self {
            layer_count: 0,
            total_download_bytes: None,
            layer_downloaded: HashMap::new(),
            last_emit: None,
            last_message: String::new(),
        }
    }

    pub(super) fn format_event(&mut self, event: CreationProgress) -> Option<String> {
        let (message, force) = match event {
            CreationProgress::Pull(pull) => match pull {
                PullProgress::Resolving { reference } => (
                    t!(
                        crate::sandbox::strings::PROGRESS_PULLING_IMAGE,
                        reference = reference
                    )
                    .to_string(),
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
                        t!(
                            crate::sandbox::strings::PROGRESS_PULLING_IMAGE_LAYERS,
                            reference = reference,
                            layer_count = layer_count.to_string(),
                            size = size.as_str()
                        )
                        .to_string(),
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
                    let label = match self.total_download_bytes {
                        Some(total) if total > 0 => {
                            let pct = ((downloaded.min(total) as f64 / total as f64) * 100.0)
                                .round() as u64;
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
                    };
                    (label, false)
                }
                PullProgress::LayerDownloadComplete {
                    layer_index,
                    downloaded_bytes,
                    ..
                } => {
                    self.layer_downloaded.insert(layer_index, downloaded_bytes);
                    return None;
                }
                PullProgress::LayerDownloadVerifying { .. } => return None,
                PullProgress::LayerMaterializeStarted { layer_index, .. } => {
                    let count = self.layer_count.max(layer_index + 1);
                    (
                        t!(
                            crate::sandbox::strings::PROGRESS_EXTRACTING_LAYER,
                            index = (layer_index + 1).to_string(),
                            count = count.to_string()
                        )
                        .to_string(),
                        false,
                    )
                }
                PullProgress::LayerMaterializeProgress { .. }
                | PullProgress::LayerMaterializeWriting { .. }
                | PullProgress::LayerMaterializeComplete { .. } => return None,
                PullProgress::StitchMergingTrees { .. }
                | PullProgress::StitchWritingFsmeta
                | PullProgress::StitchWritingVmdk => (
                    t!(crate::sandbox::strings::PROGRESS_ASSEMBLING).to_string(),
                    true,
                ),
                PullProgress::StitchComplete | PullProgress::Complete { .. } => (
                    t!(crate::sandbox::strings::PROGRESS_BOOTING).to_string(),
                    true,
                ),
            },
            CreationProgress::Startup(startup) => match startup.phase {
                StartupPhase::Activating => (
                    t!(crate::sandbox::strings::PROGRESS_BOOTING).to_string(),
                    true,
                ),
                _ => return None,
            },
        };

        if !force
            && self
                .last_emit
                .is_some_and(|previous| previous.elapsed() < PROGRESS_INTERVAL)
        {
            return None;
        }
        if message == self.last_message {
            return None;
        }
        self.last_emit = Some(Instant::now());
        self.last_message = message.clone();
        Some(message)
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
