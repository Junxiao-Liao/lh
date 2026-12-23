use lh_core::api::tools::ApprovalMode;

pub fn next(current: ApprovalMode, bundled: bool) -> ApprovalMode {
    match current {
        ApprovalMode::Manual => ApprovalMode::AllowEdits,
        ApprovalMode::AllowEdits => ApprovalMode::Auto,
        ApprovalMode::Auto if bundled => ApprovalMode::MoreAuto,
        ApprovalMode::Auto => ApprovalMode::Yolo,
        ApprovalMode::MoreAuto if bundled => ApprovalMode::Yolo,
        ApprovalMode::MoreAuto => ApprovalMode::Manual,
        ApprovalMode::Yolo => ApprovalMode::Manual,
    }
}
