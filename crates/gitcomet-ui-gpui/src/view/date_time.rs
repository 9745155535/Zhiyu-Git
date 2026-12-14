//! Date presentation follows the UI language; persisted formats and timestamps
//! continue to use the shared text library's values.

use gitcomet_text::date_time::{self as shared, DateLanguage};
pub(super) use gitcomet_text::date_time::{
    DateTimeFormat, Timezone, format_datetime_into, system_time_from_unix,
};
#[cfg(test)]
pub(super) use gitcomet_text::date_time::{format_datetime, format_datetime_utc};
use std::time::SystemTime;

fn language() -> DateLanguage {
    if crate::i18n::is_chinese() {
        DateLanguage::Chinese
    } else {
        DateLanguage::English
    }
}

pub(super) fn format_relative_time(unix_secs: i64, now: SystemTime) -> String {
    shared::format_relative_time_localized(unix_secs, now, language())
}

pub(super) fn format_age_or_date(unix_secs: i64, now: SystemTime, timezone: Timezone) -> String {
    shared::format_age_or_date_localized(unix_secs, now, timezone, language())
}
