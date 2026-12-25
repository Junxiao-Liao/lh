use lh_core::api::config::WriteScope;
use lh_core::api::models::WireProtocol;

use super::grants::GrantEntry;
use crate::{
    composer::Editor,
    models::{ModelEffortPicker, ModelSlot},
    ui::tr,
};

#[derive(Clone, Debug)]
pub struct KeyRow {
    pub name: String,
    pub value: String,
    pub source: Option<WriteScope>,
    pub shadowed_global: Option<String>,
    pub options: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPane {
    Rail,
    Body,
}

#[derive(Clone, Debug)]
pub enum ConfigEdit {
    Value { key: String, editor: Editor },
    NewModelProtocol { editor: Editor },
    ModelEffort(Box<ModelEffortPicker>),
    ExtensionDrawer(Box<super::extension_drawer::ExtensionDrawerState>),
    ConfirmRevoke(GrantEntry),
}

#[derive(Clone, Debug)]
pub enum ConfigOutcome {
    None,
    Write {
        key: String,
        value: String,
        scope: WriteScope,
    },
    WriteMany {
        entries: Vec<(String, String)>,
        scope: WriteScope,
    },
    Reset {
        key: String,
        scope: WriteScope,
    },
    ResetSlot {
        slot: ModelSlot,
        scope: WriteScope,
    },
    SetModelProtocol {
        model_ref: String,
        protocol: WireProtocol,
        scope: WriteScope,
    },
    ClearModelProtocol {
        model_ref: String,
        scope: WriteScope,
    },
    Revoke(GrantEntry),
    OpenModelSlot {
        slot: ModelSlot,
        scope: WriteScope,
    },
    OpenExtensionSetup,
    ApplyExtensionConfig(super::extension_drawer::ExtensionConfigApply),
    Close,
}

#[derive(Clone, Debug)]
pub struct InlineChoice {
    pub target: InlineChoiceTarget,
    pub options: Vec<String>,
    pub position: usize,
    pub current: String,
}

#[derive(Clone, Debug)]
pub enum InlineChoiceTarget {
    Key(String),
    ModelProtocol(String),
}

impl InlineChoice {
    pub fn selected_value(&self) -> Option<&str> {
        self.options.get(self.position).map(String::as_str)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPageId {
    Models,
    Approvals,
    Editing,
    DeepResearch,
    Extensions,
    Appearance,
    Storage,
}

impl ConfigPageId {
    pub const ALL: &'static [ConfigPageId] = &[
        ConfigPageId::Models,
        ConfigPageId::Approvals,
        ConfigPageId::Editing,
        ConfigPageId::DeepResearch,
        ConfigPageId::Extensions,
        ConfigPageId::Appearance,
        ConfigPageId::Storage,
    ];

    pub fn title(self) -> String {
        match self {
            Self::Models => tr(super::strings::PAGE_MODELS),
            Self::Approvals => tr(super::strings::PAGE_APPROVALS),
            Self::Editing => tr(super::strings::PAGE_EDITING),
            Self::DeepResearch => tr(super::strings::PAGE_DEEP_RESEARCH),
            Self::Extensions => tr(super::strings::PAGE_EXTENSIONS),
            Self::Appearance => tr(super::strings::PAGE_APPEARANCE),
            Self::Storage => tr(super::strings::PAGE_STORAGE),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigRoute {
    Hub,
    Page(ConfigPageId),
}

#[derive(Clone, Debug)]
pub enum ConfigItemAction {
    SectionHeader,
    SelectOnly,
    ToggleBool {
        key: String,
        current: bool,
    },
    PickChoice {
        key: String,
        options: Vec<String>,
    },
    PickModelSlot(ModelSlot),
    PickModelProtocol {
        model_ref: String,
        current: WireProtocol,
    },
    AddModelProtocolOverride,
    EditText {
        key: String,
    },
    ToggleToolInList {
        key: String,
        tool_name: String,
        enabled: bool,
    },
    UseAllInstalled {
        key: String,
    },
    AddExtension,
    OpenExtensionConfig(String),
    ToggleExtensionEnabled {
        name: String,
        current: bool,
    },
    RevokeGrant(GrantEntry),
    InfoOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValueTone {
    #[default]
    Plain,
    On,
    Muted,
    Warning,
}

#[derive(Clone, Debug)]
pub struct ConfigItem {
    pub prefix: String,
    pub label: String,
    pub value: String,
    pub tone: ValueTone,
    pub meta: String,
    pub note: String,
    pub reset_key: Option<String>,
    pub action: ConfigItemAction,
    pub space_action: Option<ConfigItemAction>,
}

impl ConfigItem {
    pub fn new(label: impl Into<String>, action: ConfigItemAction) -> Self {
        Self {
            prefix: String::new(),
            label: label.into(),
            value: String::new(),
            tone: ValueTone::Plain,
            meta: String::new(),
            note: String::new(),
            reset_key: None,
            action,
            space_action: None,
        }
    }

    pub fn heading(title: impl Into<String>) -> Self {
        Self::new(title, ConfigItemAction::SectionHeader)
    }

    pub fn with_value(self, value: impl Into<String>, tone: ValueTone) -> Self {
        Self {
            value: value.into(),
            tone,
            ..self
        }
    }

    pub fn with_note(self, note: impl Into<String>) -> Self {
        Self {
            note: note.into(),
            ..self
        }
    }

    pub fn saved_in(self, scope: Option<WriteScope>) -> Self {
        Self {
            meta: scope.map_or_default(|scope| scope.as_str().to_owned()),
            ..self
        }
    }

    pub fn is_section_header(&self) -> bool {
        matches!(self.action, ConfigItemAction::SectionHeader)
    }

    pub fn is_selectable(&self) -> bool {
        !matches!(
            self.action,
            ConfigItemAction::SectionHeader | ConfigItemAction::InfoOnly
        )
    }

    pub fn is_edited_in_place(&self) -> bool {
        matches!(
            self.action,
            ConfigItemAction::EditText { .. } | ConfigItemAction::AddModelProtocolOverride
        )
    }
}
