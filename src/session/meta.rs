//! 命例元信息与起盘来源记录；还原盘面仍以排盘参数 `input` 为唯一真源。

use std::time::{SystemTime, UNIX_EPOCH};

use zhiji_core::Branch;

pub(crate) const MAX_TITLE_CHARS: usize = 128;
pub(crate) const MAX_NOTE_CHARS: usize = 16_384;
pub(crate) const MAX_TAGS: usize = 32;
pub(crate) const MAX_TAG_CHARS: usize = 32;
pub(crate) const MAX_SOURCE_TEXT_CHARS: usize = 256;
pub(crate) const MAX_ID_BYTES: usize = 64;

/// 紫占起盘的来源类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DivinationKind {
    Random,
    Clock,
}

/// 命例的原始起盘来源记录，用于追溯生辰、地点和换算前提。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CaseSource {
    Manual,
    Solar {
        date_time: String,
        place: Option<String>,
        timezone: Option<String>,
        longitude: Option<f64>,
        late_zi_next: bool,
    },
    Lunar {
        year: i32,
        month: u8,
        leap: bool,
        day: u8,
        hour_branch: u8,
    },
    Pillars {
        pillars: String,
        selected_time: String,
        late_zi_next: bool,
        pillar_day_start_zi: bool,
    },
    Divination {
        kind: DivinationKind,
        local_date_time: String,
        late_zi_next: bool,
    },
}

/// 随 `.ziwei` v5 持久化的命例元信息；缺省时视为空白命例。
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CaseMeta {
    pub(crate) id: Option<String>,
    pub(crate) title: String,
    pub(crate) note: String,
    pub(crate) tags: Vec<String>,
    pub(crate) created_at: Option<u64>,
    pub(crate) updated_at: Option<u64>,
    pub(crate) source: Option<CaseSource>,
}

impl CaseMeta {
    /// 判断全部元信息是否为空，供序列化的省略优化及默认状态判定复用。
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.id.is_none()
            && self.title.is_empty()
            && self.note.is_empty()
            && self.tags.is_empty()
            && self.created_at.is_none()
            && self.updated_at.is_none()
            && self.source.is_none()
    }

    /// 校验元信息与来源字段的边界和合法性，拒绝异常大文本或非法数值。
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if let Some(id) = &self.id
            && (id.is_empty()
                || id.len() > MAX_ID_BYTES
                || !id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err("命例编号无效");
        }
        if self.title.chars().count() > MAX_TITLE_CHARS {
            return Err("命例名称过长");
        }
        if self.note.chars().count() > MAX_NOTE_CHARS {
            return Err("命例备注过长");
        }
        if self.tags.len() > MAX_TAGS {
            return Err("命例标签过多");
        }
        if self
            .tags
            .iter()
            .any(|tag| tag.trim().is_empty() || tag.chars().count() > MAX_TAG_CHARS)
        {
            return Err("命例标签无效");
        }
        if let Some(source) = &self.source {
            source.validate()?;
        }
        Ok(())
    }

    /// 保存为 v5 时补齐稳定编号和时间戳，并保持已有创建时间不变。
    pub(crate) fn stamp_for_save(&mut self, now_unix: u64) {
        if self.id.is_none() {
            self.id = generate_id();
        }
        if self.created_at.is_none() {
            self.created_at = Some(now_unix);
        }
        self.updated_at = Some(now_unix);
    }

    /// 另存为新路径时生成新的命例编号与时间戳，保留标题、备注、标签和来源记录。
    pub(crate) fn stamp_for_fork(&mut self, now_unix: u64) {
        self.id = generate_id();
        self.created_at = Some(now_unix);
        self.updated_at = Some(now_unix);
    }

    /// 规范化标签：去首尾空白并按首次出现顺序去重。
    #[allow(dead_code)]
    pub(crate) fn normalize_tags(tags: impl IntoIterator<Item = String>) -> Vec<String> {
        let mut normalized = Vec::new();
        for tag in tags {
            let trimmed = tag.trim();
            if !trimmed.is_empty()
                && !normalized
                    .iter()
                    .any(|existing: &String| existing == trimmed)
            {
                normalized.push(trimmed.to_owned());
            }
        }
        normalized
    }
}

impl CaseSource {
    /// 校验来源字段长度、经度范围与农历时辰编号。
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Manual => Ok(()),
            Self::Solar {
                date_time,
                place,
                timezone,
                longitude,
                ..
            } => {
                if !valid_source_text(date_time) {
                    return Err("命例来源日期无效");
                }
                if let Some(place) = place
                    && !valid_source_text(place)
                {
                    return Err("命例来源出生地无效");
                }
                if let Some(timezone) = timezone
                    && !valid_source_text(timezone)
                {
                    return Err("命例来源时区无效");
                }
                if let Some(longitude) = longitude
                    && (!longitude.is_finite() || !(-180.0..=180.0).contains(longitude))
                {
                    return Err("命例来源经度无效");
                }
                Ok(())
            }
            Self::Lunar {
                month,
                day,
                hour_branch,
                ..
            } => {
                if !(1..=12).contains(month)
                    || !(1..=30).contains(day)
                    || Branch::from_index(*hour_branch).is_none()
                {
                    return Err("命例来源农历信息无效");
                }
                Ok(())
            }
            Self::Pillars {
                pillars,
                selected_time,
                ..
            } => {
                if !valid_source_text(pillars) || !valid_source_text(selected_time) {
                    return Err("命例来源干支信息无效");
                }
                Ok(())
            }
            Self::Divination {
                local_date_time, ..
            } => {
                if !valid_source_text(local_date_time) {
                    return Err("命例来源时间无效");
                }
                Ok(())
            }
        }
    }
}

fn valid_source_text(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= MAX_SOURCE_TEXT_CHARS
}

/// 使用系统随机源生成 128-bit 小写十六进制命例编号。
pub(crate) fn generate_id() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    let mut hex = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Some(hex)
}

/// 返回当前 Unix 秒时间戳，系统时钟异常早于纪元时回退为 0。
pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}
