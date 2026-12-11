//! 应用偏好持久化，与命盘草稿格式分离。
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

use crate::chart::{InwardLabelPosition, SealAppearance};
use crate::color::Palette;
pub(crate) use crate::i18n::ChineseVariant;
use crate::session::Display;

pub(crate) const DEFAULT_WINDOW_SIZE: (f32, f32) = (1300.0, 800.0);
const MAX_SETTINGS_BYTES: u64 = 64 * 1024;

/// 缺失表示首次启动；其他读取错误必须保留原文件并等待明确恢复。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    Missing,
    Io(std::io::ErrorKind),
    TooLarge,
    Invalid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AppearanceMode {
    System,
    #[default]
    Light,
    Dark,
}

impl AppearanceMode {
    /// 结合系统外观返回实际是否使用夜间模式。
    pub(crate) fn resolve(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// 返回外观选项在分段控件中的顺序。
    pub(crate) fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum MotionMode {
    #[default]
    System,
    On,
    Off,
}

impl MotionMode {
    /// 返回是否减少动态效果；显式开启动画对应假。
    pub(crate) fn resolve(self, system_reduced: bool) -> bool {
        match self {
            Self::System => system_reduced,
            Self::On => false,
            Self::Off => true,
        }
    }

    /// 返回动态效果选项在分段控件中的顺序。
    pub(crate) fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::On => 1,
            Self::Off => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DateModePreference {
    #[default]
    Solar,
    Lunar,
    Pillars,
}

impl DateModePreference {
    /// 返回公历、农历、干支的固定控件顺序。
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Solar => 0,
            Self::Lunar => 1,
            Self::Pillars => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum UiScale {
    #[default]
    Base,
    Medium,
    Large,
}

impl UiScale {
    /// 返回界面字体使用的数值倍率。
    pub(crate) fn factor(self) -> f32 {
        match self {
            Self::Base => 1.0,
            Self::Medium => 1.1,
            Self::Large => 1.25,
        }
    }

    /// 返回字号档位的控件顺序。
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Base => 0,
            Self::Medium => 1,
            Self::Large => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ExportScale {
    Base,
    #[default]
    High,
    Ultra,
}

impl ExportScale {
    /// 返回图片输出的整数倍率。
    pub(crate) fn factor(self) -> u32 {
        match self {
            Self::Base => 1,
            Self::High => 2,
            Self::Ultra => 3,
        }
    }

    /// 返回导出倍率档位的控件顺序。
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Base => 0,
            Self::High => 1,
            Self::Ultra => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WindowLayout {
    pub(crate) size: Option<[f32; 2]>,
    pub(crate) position: Option<[f32; 2]>,
    pub(crate) two_columns: bool,
    pub(crate) sidebar_collapsed: bool,
}

/// 工作区独占的偏好字段；Workspace 直接持有，避免再维护一份同义字段。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WorkspacePreferences {
    pub(crate) appearance: AppearanceMode,
    pub(crate) motion: MotionMode,
    pub(crate) date_mode: DateModePreference,
    pub(crate) ui_scale: UiScale,
    pub(crate) chinese_variant: ChineseVariant,
    pub(crate) chart_chinese_variant: ChineseVariant,
    pub(crate) inward_label_position: InwardLabelPosition,
    pub(crate) seal_appearance: SealAppearance,
    pub(crate) restore_layout: bool,
    pub(crate) remember_display: bool,
    pub(crate) export_scale: ExportScale,
}

impl Default for WorkspacePreferences {
    /// 首次启动和缺失字段使用的小值默认集合。
    fn default() -> Self {
        Self {
            appearance: AppearanceMode::Light,
            motion: MotionMode::System,
            date_mode: DateModePreference::Solar,
            ui_scale: UiScale::Base,
            chinese_variant: ChineseVariant::Simplified,
            chart_chinese_variant: ChineseVariant::Simplified,
            inward_label_position: InwardLabelPosition::default(),
            seal_appearance: SealAppearance::default(),
            restore_layout: true,
            remember_display: false,
            export_scale: ExportScale::High,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    #[serde(flatten)]
    pub(crate) values: PreferenceValues,
    pub(crate) palette: Palette,
    pub(crate) display: Display,
    pub(crate) window: WindowLayout,
}

/// 只读的小值投影；运行时数据仍由工作区、日期编辑器及更新器各自持有。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PreferenceValues {
    pub(crate) automatic_updates: bool,
    pub(crate) auto_download: bool,
    pub(crate) update_interval_minutes: u16,
    pub(crate) last_update_download: u64,
    pub(crate) show_update_badge: bool,
    pub(crate) auto_restart: bool,
    pub(crate) show_update_changes: bool,
    pub(crate) update_hidden_version: [u64; 3],
    pub(crate) update_notice_base: Option<[u64; 3]>,
    pub(crate) update_known_urgent: Option<[u64; 3]>,
    pub(crate) update_hidden_until: u64,
    #[serde(flatten)]
    pub(crate) workspace: WorkspacePreferences,
    pub(crate) late_zi_next: bool,
    pub(crate) pillar_day_start_zi: bool,
}

pub(crate) fn update_notice_base() -> [u64; 3] {
    static VERSION: std::sync::LazyLock<[u64; 3]> = std::sync::LazyLock::new(|| {
        let version =
            semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version");
        [version.major, version.minor, version.patch]
    });
    *VERSION
}

impl Default for PreferenceValues {
    /// 为首次启动和旧配置缺失字段提供完整默认值；工作区字段只在 WorkspacePreferences 维护。
    fn default() -> Self {
        Self {
            automatic_updates: true,
            auto_download: true,
            update_interval_minutes: 360,
            last_update_download: 0,
            show_update_badge: true,
            auto_restart: false,
            show_update_changes: true,
            update_hidden_version: [0; 3],
            update_notice_base: None,
            update_known_urgent: None,
            update_hidden_until: 0,
            workspace: WorkspacePreferences::default(),
            late_zi_next: false,
            pillar_day_start_zi: false,
        }
    }
}

impl Default for Preferences {
    /// 普通设置默认值由 PreferenceValues 与 WorkspacePreferences 共同定义，文件格式仍保持扁平 JSON。
    fn default() -> Self {
        Self {
            values: PreferenceValues::default(),
            palette: Palette::default(),
            display: Display::default(),
            window: WindowLayout::default(),
        }
    }
}

/// 设置修改的唯一业务操作集合，视图不逐字段暴露可变内部状态。
#[derive(Clone, Copy)]
pub(crate) enum PreferenceChange {
    AutomaticUpdates(bool),
    AutoDownload(bool),
    UpdateInterval(u16),
    LastUpdateDownload(u64),
    ShowUpdateBadge(bool),
    AutoRestart(bool),
    ShowUpdateChanges(bool),
    UpdateHiddenVersion([u64; 3]),
    UpdateKnownUrgent(Option<[u64; 3]>),
    UpdateHiddenUntil(u64),
    Appearance(AppearanceMode),
    Motion(MotionMode),
    DateMode(DateModePreference),
    UiScale(UiScale),
    ChineseVariant(ChineseVariant),
    ChartChineseVariant(ChineseVariant),
    InwardLabelPosition(InwardLabelPosition),
    SealAppearance(SealAppearance),
    RestoreLayout(bool),
    RememberDisplay(bool),
    ExportScale(ExportScale),
    LateZiNext(bool),
    PillarDayStartZi(bool),
}

impl PreferenceValues {
    /// 加载和恢复共用同一份字段到操作映射，新增设置只补这一处。
    pub(crate) fn changes(self) -> [PreferenceChange; 23] {
        [
            PreferenceChange::AutomaticUpdates(self.automatic_updates),
            PreferenceChange::AutoDownload(self.auto_download),
            PreferenceChange::UpdateInterval(self.update_interval_minutes),
            PreferenceChange::LastUpdateDownload(self.last_update_download),
            PreferenceChange::ShowUpdateBadge(self.show_update_badge),
            PreferenceChange::AutoRestart(self.auto_restart),
            PreferenceChange::ShowUpdateChanges(self.show_update_changes),
            PreferenceChange::UpdateHiddenVersion(self.update_hidden_version),
            PreferenceChange::UpdateKnownUrgent(self.update_known_urgent),
            PreferenceChange::UpdateHiddenUntil(self.update_hidden_until),
            PreferenceChange::Appearance(self.workspace.appearance),
            PreferenceChange::Motion(self.workspace.motion),
            PreferenceChange::DateMode(self.workspace.date_mode),
            PreferenceChange::UiScale(self.workspace.ui_scale),
            PreferenceChange::ChineseVariant(self.workspace.chinese_variant),
            PreferenceChange::ChartChineseVariant(self.workspace.chart_chinese_variant),
            PreferenceChange::InwardLabelPosition(self.workspace.inward_label_position),
            PreferenceChange::SealAppearance(self.workspace.seal_appearance),
            PreferenceChange::RestoreLayout(self.workspace.restore_layout),
            PreferenceChange::RememberDisplay(self.workspace.remember_display),
            PreferenceChange::ExportScale(self.workspace.export_scale),
            PreferenceChange::LateZiNext(self.late_zi_next),
            PreferenceChange::PillarDayStartZi(self.pillar_day_start_zi),
        ]
    }
}
/// 优先使用显式配置目录，否则按平台约定解析用户配置目录。
pub(crate) fn config_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ZHIJI_CONFIG_DIR") {
        return Some(PathBuf::from(path));
    }
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|path| Path::new(path).is_absolute())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    base.map(|base| base.join("zhiji"))
}

/// 返回关于页展示的平台默认配置位置，不展开实际用户路径。
pub(crate) fn config_location_label() -> &'static str {
    // 无头截图使用固定位置，保证同一套视觉基准可在各平台执行。
    if rune::tooling::is_headless() {
        return "~/Library/Application Support/zhiji";
    }
    #[cfg(target_os = "windows")]
    {
        "%APPDATA%\\zhiji"
    }
    #[cfg(target_os = "macos")]
    {
        "~/Library/Application Support/zhiji"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "~/.config/zhiji"
    }
}

/// 返回统一偏好文件路径，无法解析配置目录时为空。
pub(crate) fn path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("settings.json"))
}

/// 有界读取设置，区分首次启动、系统错误、超限和内容损坏。
pub(crate) fn read(path: &Path) -> Result<Preferences, ReadError> {
    let file = std::fs::File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            ReadError::Missing
        } else {
            ReadError::Io(error.kind())
        }
    })?;
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| ReadError::Io(error.kind()))?;
    if bytes.len() > MAX_SETTINGS_BYTES as usize {
        return Err(ReadError::TooLarge);
    }
    let mut preferences: Preferences =
        serde_json::from_slice(&bytes).map_err(|_| ReadError::Invalid)?;
    // 旧设置同时控制界面和命盘；首次读取新增字段时沿用原选择，之后分别保存。
    let fields: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| ReadError::Invalid)?;
    if fields.get("chart_chinese_variant").is_none() {
        preferences.values.workspace.chart_chinese_variant =
            preferences.values.workspace.chinese_variant;
    }
    Ok(preferences)
}

/// 在同目录保留唯一命名的原始副本；原文件缺失时无需备份。
pub(crate) fn backup_original(path: &Path) -> std::io::Result<()> {
    match std::fs::File::open(path) {
        Ok(mut original) => {
            let parent = path
                .parent()
                .ok_or_else(|| std::io::Error::other("missing directory"))?;
            let mut backup = tempfile::Builder::new()
                .prefix("settings-recovery-")
                .suffix(".json")
                .tempfile_in(parent)?;
            std::io::copy(&mut original, &mut backup)?;
            backup.flush()?;
            backup.as_file().sync_all()?;
            backup.keep().map_err(|error| error.error)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

/// 在目标目录写临时 JSON 后替换偏好文件，失败时保留 I/O 原因。
pub(crate) fn write(path: &Path, preferences: &Preferences) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("missing configuration directory"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&serde_json::to_vec_pretty(preferences)?)?;
    file.write_all(b"\n")?;
    // 临时文件先落盘再原子替换，避免崩溃后留下未完成的内容。
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/preferences/settings.rs"]
mod tests;
