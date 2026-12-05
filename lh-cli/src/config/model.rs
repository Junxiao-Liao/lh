use lh_core::{WireProtocol, WriteScope};

use super::grants::GrantEntry;
use crate::{
    composer::Editor,
    models::{ModelEffortPicker, ModelSlot},
    selection::Selection,
    ui::tr,
};

#[derive(Clone, Debug)]
pub struct KeyRow {
    pub name: String,
    pub value: String,
    pub source: Option<WriteScope>,
    pub options: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPane {
    Rail,
    Body,
}

#[derive(Clone, Debug)]
pub enum ConfigEdit {
    NewKey {
        editor: Editor,
    },
    Value {
        key: String,
        label: String,
        editor: Editor,
    },
    Choice {
        key: String,
        label: String,
        selection: Selection,
        filter_editor: Editor,
    },
    NewModelProtocol {
        editor: Editor,
    },
    ModelProtocolChoice {
        model_ref: String,
        selection: Selection,
        filter_editor: Editor,
    },
    ModelEffort(Box<ModelEffortPicker>),
    ConfirmRevoke(GrantEntry),
    ConfirmRemoveExternal {
        name: String,
    },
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
    ResetMany {
        keys: Vec<String>,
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
    ReloadExtensions,
    OpenLogin,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPageGroup {
    Core,
    Automation,
    Workspace,
}

impl ConfigPageGroup {
    pub const ALL: &'static [ConfigPageGroup] =
        &[Self::Core, Self::Automation, Self::Workspace];

    pub fn title(self) -> String {
        match self {
            Self::Core => tr(super::strings::GROUP_CORE),
            Self::Automation => tr(super::strings::GROUP_AUTOMATION),
            Self::Workspace => tr(super::strings::GROUP_WORKSPACE),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPageId {
    Models,
    Approvals,
    Editing,
    Subagents,
    DynamicWorkflows,
    Research,
    Extensions,
    Appearance,
    Diagnostics,
}

impl ConfigPageId {
    pub const ALL: &'static [ConfigPageId] = &[
        ConfigPageId::Models,
        ConfigPageId::Approvals,
        ConfigPageId::Editing,
        ConfigPageId::Subagents,
        ConfigPageId::DynamicWorkflows,
        ConfigPageId::Research,
        ConfigPageId::Extensions,
        ConfigPageId::Appearance,
        ConfigPageId::Diagnostics,
    ];

    pub fn group(self) -> ConfigPageGroup {
        match self {
            Self::Models | Self::Approvals | Self::Editing => ConfigPageGroup::Core,
            Self::Subagents | Self::DynamicWorkflows | Self::Research => {
                ConfigPageGroup::Automation
            }
            Self::Extensions | Self::Appearance | Self::Diagnostics => ConfigPageGroup::Workspace,
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Models => tr(super::strings::PAGE_MODELS),
            Self::Approvals => tr(super::strings::PAGE_APPROVALS),
            Self::Editing => tr(super::strings::PAGE_EDITING),
            Self::Subagents => tr(super::strings::PAGE_SUBAGENTS),
            Self::DynamicWorkflows => tr(super::strings::PAGE_WORKFLOWS),
            Self::Research => tr(super::strings::PAGE_RESEARCH),
            Self::Extensions => tr(super::strings::PAGE_EXTENSIONS),
            Self::Appearance => tr(super::strings::PAGE_APPEARANCE),
            Self::Diagnostics => tr(super::strings::PAGE_DIAGNOSTICS),
        }
    }

    pub fn summary(self) -> String {
        match self {
            Self::Models => tr(super::strings::SUMMARY_MODELS),
            Self::Approvals => tr(super::strings::SUMMARY_APPROVALS),
            Self::Editing => tr(super::strings::SUMMARY_EDITING),
            Self::Subagents => tr(super::strings::SUMMARY_SUBAGENTS),
            Self::DynamicWorkflows => tr(super::strings::SUMMARY_WORKFLOWS),
            Self::Research => tr(super::strings::SUMMARY_RESEARCH),
            Self::Extensions => tr(super::strings::SUMMARY_EXTENSIONS),
            Self::Appearance => tr(super::strings::SUMMARY_APPEARANCE),
            Self::Diagnostics => tr(super::strings::SUMMARY_DIAGNOSTICS),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigRoute {
    Hub,
    Page(ConfigPageId),
    Extension(String),
}

#[derive(Clone, Debug)]
pub enum ConfigItemAction {
    SectionHeader,
    OpenPage(ConfigPageId),
    OpenExtension(String),
    ConnectProvider,
    ToggleBool {
        key: String,
        current: bool,
    },
    ToggleAcpAgent {
        name: String,
        enabled: bool,
    },
    PickChoice {
        key: String,
        label: String,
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
        label: String,
    },
    ToggleToolInList {
        key: String,
        tool_name: String,
        enabled: bool,
    },
    AddExtension,
    ReloadExtensions,
    RemoveExternalAgent {
        name: String,
    },
    RevokeGrant(GrantEntry),
    AddCustomKey,
    InfoOnly,
}

#[derive(Clone, Debug)]
pub struct ConfigItem {
    pub label: String,
    pub value: String,
    pub source: Option<WriteScope>,
    pub inherited: bool,
    pub prefix: Option<String>,
    pub meta: Option<String>,
    pub warning: bool,
    pub description: String,
    pub reset_key: Option<String>,
    pub action: ConfigItemAction,
    pub space_action: Option<ConfigItemAction>,
}

impl ConfigItem {
    pub fn is_section_header(&self) -> bool {
        matches!(self.action, ConfigItemAction::SectionHeader)
    }

    pub fn is_selectable(&self) -> bool {
        !matches!(
            self.action,
            ConfigItemAction::SectionHeader | ConfigItemAction::InfoOnly
        )
    }

    pub fn display_row(&self) -> String {
        let prefix = self.prefix.as_deref().unwrap_or("");
        let scope = self
            .meta
            .as_deref()
            .or_else(|| self.source.map(WriteScope::as_str))
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        if self.value.is_empty() {
            format!("{prefix}{}{scope}", self.label)
        } else {
            format!("{prefix}{}: {}{scope}", self.label, self.value)
        }
    }
}
