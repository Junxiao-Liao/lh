//! The mode cycle order. The bundled release offers the sandbox-backed
//! more-auto before yolo; the slim release cycles four modes ending in yolo.

use lh_core::ApprovalMode;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_cycle_has_five_modes_and_the_slim_cycle_four() {
        let mut mode = ApprovalMode::Manual;
        let mut bundled = Vec::new();
        for _ in 0..5 {
            mode = next(mode, true);
            bundled.push(mode);
        }
        assert_eq!(
            bundled,
            vec![
                ApprovalMode::AllowEdits,
                ApprovalMode::Auto,
                ApprovalMode::MoreAuto,
                ApprovalMode::Yolo,
                ApprovalMode::Manual,
            ]
        );

        let mut mode = ApprovalMode::Manual;
        let mut slim = Vec::new();
        for _ in 0..4 {
            mode = next(mode, false);
            slim.push(mode);
        }
        assert_eq!(
            slim,
            vec![
                ApprovalMode::AllowEdits,
                ApprovalMode::Auto,
                ApprovalMode::Yolo,
                ApprovalMode::Manual,
            ]
        );
    }

    #[test]
    fn a_stored_more_auto_cycles_back_to_manual_in_the_slim_release() {
        assert_eq!(next(ApprovalMode::MoreAuto, false), ApprovalMode::Manual);
    }
}