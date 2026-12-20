use ratatui::layout::Rect;

use crate::terminal::Key;

use super::ScrollbarMetrics;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayInputMetrics {
    pub row: u16,
    pub start_col: u16,
    pub inner_width: usize,
    pub prefix_cols: usize,
    pub masked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitTarget {
    HeaderCopyMode,
    Tab(usize),
    TabClose(usize),
    Composer,
    StatusMode,
    StatusModel,
    StatusContext,
    StatusBrief,
    StatusScrollBottom,
    ScrollBottomButton,
    WelcomeCommand(&'static str),
    TaskFooterRow(usize),
    TasksFooterFocus,
    MainKey(Key),
    CompletionItem(usize),
    TranscriptToggleBlock(usize),
    ToastDismiss,
    ActionHint(usize),
    HelpShortcut,
    ChipOption { group: usize, index: usize },
    InlineInput(OverlayInputMetrics),
    ApprovalChoice(usize),
    QuestionTab(usize),
    QuestionOption(usize),
    QuestionNote,
    TrustChoice(usize),
    StudyOfferChoice(usize),
    ModelRow(usize),
    ModelEffortOption(usize),
    OnboardingStep(usize),
    OnboardingRow(usize),
    OnboardingQuitStay,
    OnboardingQuitExit,
    ExtensionSetupRow(usize),
    ConfigRailPage(usize),
    ConfigScope(usize),
    ConfigBodyRow(usize),
    ConfigChoiceRow(usize),
    SkillRow(usize),
    SkillPrefill,
    SkillRefresh,
    SkillClose,
    TreeRow(usize),
    TreeFoldToggle(usize),
    TreeFilter(usize),
    SessionRow(usize),
    PlanRow(usize),
    PlanStatusToggle(usize),
    LoginRow(usize),
    LoginChoiceRow(usize),
    SubtaskRow(usize),
    DynamicWorkflowRow(usize),
    DeepResearchRow(usize),
    HelpCommand(String),
    OverlayKey(Key),
    FormField(usize),
    FormChoiceOption { field: usize, option: usize },
    FormToggleOption { field: usize, option: usize },
    FormSubmit,
    FormCancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollZone {
    Transcript,
    CompletionMenu,
    TasksFooter,
    OverlayPrimary,
    OverlayList,
    ConfigRail,
    ConfigBody,
    ConfigModelList,
}

pub type ScrollbarZone = ScrollZone;

#[derive(Clone, Debug, Default)]
pub struct HitMap {
    targets: Vec<(Rect, HitTarget)>,
    scroll_zones: Vec<(Rect, ScrollZone)>,
    scrollbars: Vec<(ScrollbarZone, ScrollbarMetrics, usize)>,
    selection_regions: Vec<Rect>,
}

impl HitMap {
    pub fn push_target(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.targets.push((rect, target));
        }
    }

    pub fn push_scroll_zone(&mut self, rect: Rect, zone: ScrollZone) {
        if rect.width > 0 && rect.height > 0 {
            self.scroll_zones.push((rect, zone));
        }
    }

    pub fn push_selection_region(&mut self, rect: Rect) {
        if !rect.is_empty() {
            self.selection_regions.push(rect);
        }
    }

    pub fn selection_region_at(&self, col: u16, row: u16) -> Option<Rect> {
        self.selection_regions
            .iter()
            .rev()
            .copied()
            .find(|rect| contains(*rect, col, row))
    }

    pub fn push_scrollbar(
        &mut self,
        zone: ScrollbarZone,
        metrics: ScrollbarMetrics,
        viewport_items: usize,
    ) {
        if metrics.track_rect.width > 0 && metrics.track_rect.height > 0 {
            self.scrollbars.push((zone, metrics, viewport_items));
        }
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.targets
            .iter()
            .rev()
            .find(|(rect, _)| contains(*rect, col, row))
            .map(|(_, target)| target)
    }

    pub fn rect_for_target(&self, target: &HitTarget) -> Option<Rect> {
        self.targets
            .iter()
            .rev()
            .find(|(_, candidate)| candidate == target)
            .map(|(rect, _)| *rect)
    }

    pub fn scroll_zone_at(&self, col: u16, row: u16) -> Option<ScrollZone> {
        self.scroll_zones
            .iter()
            .rev()
            .find(|(rect, _)| contains(*rect, col, row))
            .map(|(_, zone)| *zone)
    }

    pub fn scrollbar_at(
        &self,
        col: u16,
        row: u16,
    ) -> Option<(ScrollbarZone, ScrollbarMetrics, usize)> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(_, metrics, _)| metrics.contains(col, row))
            .map(|(zone, metrics, viewport)| (*zone, *metrics, *viewport))
    }

    pub fn scrollbar_for_zone(&self, zone: ScrollbarZone) -> Option<(ScrollbarMetrics, usize)> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(candidate, _, _)| *candidate == zone)
            .map(|(_, metrics, viewport)| (*metrics, *viewport))
    }
}

fn contains(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x
        && col < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}
