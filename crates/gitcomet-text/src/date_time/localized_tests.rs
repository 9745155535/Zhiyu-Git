use super::*;
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn localized_relative_time_keeps_english_and_chinese_boundaries_and_overflow_protection() {
    let now_secs = 10_000_000;
    let now = UNIX_EPOCH + Duration::from_secs(now_secs as u64);
    for (delta, english, chinese) in [
        (-60, "just now", "刚刚"),
        (0, "just now", "刚刚"),
        (9, "just now", "刚刚"),
        (10, "10 secs ago", "10秒前"),
        (59, "59 secs ago", "59秒前"),
        (60, "1 min ago", "1分钟前"),
        (119, "1 min ago", "1分钟前"),
        (120, "2 mins ago", "2分钟前"),
        (3599, "59 mins ago", "59分钟前"),
        (3600, "1 hour ago", "1小时前"),
        (7200, "2 hours ago", "2小时前"),
        (86399, "23 hours ago", "23小时前"),
        (86400, "1 day ago", "1天前"),
        (6 * 86400, "6 days ago", "6天前"),
        (7 * 86400, "1 week ago", "1周前"),
        (29 * 86400, "4 weeks ago", "4周前"),
        (30 * 86400, "1 month ago", "1个月前"),
        (364 * 86400, "12 months ago", "12个月前"),
        (365 * 86400, "1 year ago", "1年前"),
    ] {
        let timestamp = now_secs - delta;
        assert_eq!(
            format_relative_time_localized(timestamp, now, DateLanguage::English),
            english
        );
        assert_eq!(
            format_relative_time_localized(timestamp, now, DateLanguage::Chinese),
            chinese
        );
        assert_eq!(format_relative_time(timestamp, now), english);
    }
    assert_eq!(
        format_relative_time_localized(i64::MAX, now, DateLanguage::Chinese),
        "刚刚"
    );
    assert!(format_relative_time_localized(i64::MIN, now, DateLanguage::Chinese).ends_with("年前"));
    let before_epoch = UNIX_EPOCH - Duration::from_secs(60);
    assert_eq!(
        format_relative_time_localized(-121, before_epoch, DateLanguage::Chinese),
        "1分钟前"
    );
}

#[test]
fn localized_age_dates_preserve_timezone_and_year_boundaries() {
    let now = UNIX_EPOCH + Duration::from_secs(1_795_867_200);
    let age = |timestamp, timezone| {
        format_age_or_date_localized(timestamp, now, timezone, DateLanguage::Chinese)
    };
    assert_eq!(age(1_795_867_205, Timezone::Utc), "刚刚");
    assert_eq!(age(1_795_867_200 - 6 * 86400, Timezone::Utc), "6天前");
    assert_eq!(age(1_795_867_200 - 7 * 86400, Timezone::Utc), "上周");
    assert_eq!(age(1_795_867_200 - 13 * 86400, Timezone::Utc), "上周");
    assert_eq!(age(1_795_867_200 - 14 * 86400, Timezone::Utc), "11月14日");
    assert_eq!(age(1_791_115_200, Timezone::Utc), "10月4日");
    assert_eq!(age(1_766_318_400, Timezone::Utc), "2025年12月21日");
    assert_eq!(age(1_791_156_600, Timezone::Utc), "10月4日");
    assert_eq!(age(1_791_156_600, Timezone::Fixed(7200)), "10月5日");
    assert!(age(i64::MIN, Timezone::Utc).ends_with("年前"));
    assert_eq!(age(i64::MAX, Timezone::Utc), "刚刚");
    for timestamp in [i64::MIN, -1, 0, 1_766_318_400, 1_791_156_600, i64::MAX] {
        assert_eq!(
            format_age_or_date_localized(timestamp, now, Timezone::Utc, DateLanguage::English),
            format_age_or_date(timestamp, now, Timezone::Utc)
        );
    }
}
