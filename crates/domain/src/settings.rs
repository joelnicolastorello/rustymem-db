//! User settings with their defaults.

use crate::autosave::{AutosaveMode, AutosavePolicy, ReminderLimit, ReminderThreshold};
use crate::backup::{BackupDir, BackupKeep, BackupPolicy};
use crate::error::{DomainError, Field, Reason, parse_in_range};
use crate::secret_access::RevealConfirm;

/// Name of a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKey {
    Autosave,
    AutosaveThreshold,
    AutosaveLimit,
    IndexBudget,
    BackupDir,
    BackupKeep,
    RevealConfirm,
    Mcp,
    Exec,
    ApprovalWindow,
}

impl SettingKey {
    /// Every setting, in display order.
    pub const ALL: [Self; 10] = [
        Self::Autosave,
        Self::AutosaveThreshold,
        Self::AutosaveLimit,
        Self::IndexBudget,
        Self::BackupDir,
        Self::BackupKeep,
        Self::RevealConfirm,
        Self::Mcp,
        Self::Exec,
        Self::ApprovalWindow,
    ];

    /// Parses a setting name.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|key| key.as_str() == value.trim())
            .ok_or(DomainError::new(Field::SettingKey, Reason::Unknown))
    }

    /// A setting name as stored: only the exact name counts, so the reader never applies a row
    /// the writer would not update (a name with spaces around it is no setting).
    #[must_use]
    pub fn from_stored(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.as_str() == value)
    }

    /// Whether a stored name only looks like a setting (spaces around a real name): such a row
    /// is ambiguous and an image that holds one is refused.
    #[must_use]
    pub fn is_variant(value: &str) -> bool {
        Self::from_stored(value).is_none() && Self::parse(value).is_ok()
    }

    /// The setting name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Autosave => "autosave",
            Self::AutosaveThreshold => "autosave-threshold",
            Self::AutosaveLimit => "autosave-limit",
            Self::IndexBudget => "index-budget",
            Self::BackupDir => "backup-dir",
            Self::BackupKeep => "backup-keep",
            Self::RevealConfirm => "reveal-confirm",
            Self::Mcp => "mcp",
            Self::Exec => "exec",
            Self::ApprovalWindow => "approval-window",
        }
    }
}

/// Most characters printed at session start, from 500 to 9000; pinned memories always show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexBudget(u32);

impl IndexBudget {
    /// Parses and checks the budget.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        parse_in_range(raw, Field::SettingValue, 500, 9000).map(Self)
    }

    /// The number of characters.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// Whether an index of `used` characters takes 90 % or more of the budget.
    #[must_use]
    pub fn is_nearly_full(self, used: usize) -> bool {
        let budget = usize::try_from(self.0).unwrap_or(usize::MAX);
        used.saturating_mul(100) >= budget.saturating_mul(90)
    }
}

/// Minutes one approval covers later uses of the same credential by the same action (`cred
/// exec`, `rustymem ssh`, `rustymem http`): 0, the default, asks every time; at most 480.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct ApprovalWindow(u32);

impl ApprovalWindow {
    /// Parses and checks the minutes.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        parse_in_range(raw, Field::SettingValue, 0, 480).map(Self)
    }

    /// The number of minutes.
    #[must_use]
    pub const fn minutes(self) -> u32 {
        self.0
    }
}

// Parses `on` or `off`.
fn parse_switch(raw: &str) -> Result<bool, DomainError> {
    match raw.trim() {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(DomainError::new(Field::SettingValue, Reason::Unknown)),
    }
}

/// Every setting with its current value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub autosave: AutosavePolicy,
    pub index_budget: IndexBudget,
    pub backup: BackupPolicy,
    pub reveal_confirm: RevealConfirm,
    /// Whether `rustymem mcp` may serve memories.
    pub mcp: bool,
    /// Whether `cred exec` may hand secrets to programs; off is the strict mode, where secrets
    /// reach only `rustymem ssh` and `rustymem http`.
    pub exec: bool,
    pub approval_window: ApprovalWindow,
}

impl Default for Settings {
    // Autosave on, a 3000-character index (about 800 tokens), no automatic backups and an
    // approval before each secret is handed out.
    fn default() -> Self {
        Self {
            autosave: AutosavePolicy::default(),
            index_budget: IndexBudget(3000),
            backup: BackupPolicy::default(),
            reveal_confirm: RevealConfirm::On,
            mcp: true,
            exec: true,
            approval_window: ApprovalWindow::default(),
        }
    }
}

impl Settings {
    /// Returns a copy with one setting changed from its text form.
    pub fn with(&self, key: SettingKey, raw: &str) -> Result<Self, DomainError> {
        let mut changed = self.clone();
        match key {
            SettingKey::Autosave => changed.autosave.mode = AutosaveMode::parse(raw)?,
            SettingKey::AutosaveThreshold => {
                changed.autosave.threshold = ReminderThreshold::parse(raw)?;
            }
            SettingKey::AutosaveLimit => changed.autosave.limit = ReminderLimit::parse(raw)?,
            SettingKey::IndexBudget => changed.index_budget = IndexBudget::parse(raw)?,
            SettingKey::BackupDir => changed.backup.dir = BackupDir::parse(raw)?,
            SettingKey::BackupKeep => changed.backup.keep = BackupKeep::parse(raw)?,
            SettingKey::RevealConfirm => changed.reveal_confirm = RevealConfirm::parse(raw)?,
            SettingKey::Mcp => changed.mcp = parse_switch(raw)?,
            SettingKey::Exec => changed.exec = parse_switch(raw)?,
            SettingKey::ApprovalWindow => changed.approval_window = ApprovalWindow::parse(raw)?,
        }
        Ok(changed)
    }

    /// These settings, restored from elsewhere, with every protection of `local` kept: approvals
    /// stay on if either has them on, `cred exec` and the MCP server stay off if either has them
    /// off, the shorter approval window wins, and the backup folder and how many copies it keeps
    /// are always the local ones (another machine's folder is not trusted here, and its
    /// retention would prune this machine's backups).
    #[must_use]
    pub fn keeping_protections(&self, local: &Self) -> Self {
        let mut kept = self.clone();
        if local.reveal_confirm == RevealConfirm::On {
            kept.reveal_confirm = RevealConfirm::On;
        }
        kept.exec = self.exec && local.exec;
        kept.mcp = self.mcp && local.mcp;
        kept.approval_window = self.approval_window.min(local.approval_window);
        kept.backup = local.backup.clone();
        kept
    }

    /// The text form of one setting.
    #[must_use]
    pub fn value_of(&self, key: SettingKey) -> String {
        match key {
            SettingKey::Autosave => self.autosave.mode.as_str().to_owned(),
            SettingKey::AutosaveThreshold => self.autosave.threshold.get().to_string(),
            SettingKey::AutosaveLimit => self.autosave.limit.get().to_string(),
            SettingKey::IndexBudget => self.index_budget.get().to_string(),
            SettingKey::BackupDir => self.backup.dir.as_str().to_owned(),
            SettingKey::BackupKeep => self.backup.keep.get().to_string(),
            SettingKey::RevealConfirm => self.reveal_confirm.as_str().to_owned(),
            SettingKey::Mcp => if self.mcp { "on" } else { "off" }.to_owned(),
            SettingKey::Exec => if self.exec { "on" } else { "off" }.to_owned(),
            SettingKey::ApprovalWindow => self.approval_window.minutes().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_is_nearly_full_from_ninety_percent() {
        let budget = IndexBudget::parse("1000").unwrap();
        assert!(!budget.is_nearly_full(899));
        assert!(budget.is_nearly_full(900));
        assert!(budget.is_nearly_full(1500));
    }

    #[test]
    fn settings_change_by_name_and_round_trip() {
        let settings = Settings::default();
        let changed = settings
            .with(SettingKey::parse("autosave").unwrap(), "off")
            .unwrap();
        assert_eq!(changed.value_of(SettingKey::Autosave), "off");
        for key in SettingKey::ALL {
            let value = settings.value_of(key);
            assert_eq!(settings.with(key, &value).unwrap(), settings);
        }
        assert!(settings.with(SettingKey::IndexBudget, "10").is_err());
        assert!(
            settings
                .with(SettingKey::BackupDir, "relative/dir")
                .is_err()
        );
        assert!(SettingKey::parse("colour").is_err());
    }

    #[test]
    fn restored_settings_never_weaken_the_local_protections() {
        let local = Settings::default()
            .with(SettingKey::Exec, "off")
            .unwrap()
            .with(SettingKey::ApprovalWindow, "5")
            .unwrap();
        // An absolute folder on every platform.
        let elsewhere = if cfg!(windows) {
            r"C:\elsewhere"
        } else {
            "/elsewhere"
        };
        let restored = Settings::default()
            .with(SettingKey::RevealConfirm, "off")
            .unwrap()
            .with(SettingKey::ApprovalWindow, "60")
            .unwrap()
            .with(SettingKey::BackupDir, elsewhere)
            .unwrap()
            .with(SettingKey::IndexBudget, "5000")
            .unwrap();
        let kept = restored.keeping_protections(&local);
        assert_eq!(kept.reveal_confirm, RevealConfirm::On);
        assert!(!kept.exec);
        assert_eq!(kept.approval_window.minutes(), 5);
        assert_eq!(kept.backup.dir, local.backup.dir);
        assert_eq!(kept.index_budget.get(), 5000);
        // A stricter bundle keeps its strictness.
        let strict = Settings::default().with(SettingKey::Exec, "off").unwrap();
        assert!(!strict.keeping_protections(&Settings::default()).exec);
        // MCP off here stays off, and the local retention stays with the local folder.
        let quiet = Settings::default()
            .with(SettingKey::Mcp, "off")
            .unwrap()
            .with(SettingKey::BackupKeep, "30")
            .unwrap();
        let loud = Settings::default()
            .with(SettingKey::BackupKeep, "1")
            .unwrap();
        let kept = loud.keeping_protections(&quiet);
        assert!(!kept.mcp);
        assert_eq!(kept.backup.keep.get(), 30);
    }

    #[test]
    fn mcp_is_on_by_default_and_switches_by_name() {
        let settings = Settings::default();
        assert!(settings.mcp);
        let off = settings.with(SettingKey::Mcp, "off").unwrap();
        assert!(!off.mcp);
        assert_eq!(off.value_of(SettingKey::Mcp), "off");
        assert!(settings.with(SettingKey::Mcp, "maybe").is_err());
    }
}
