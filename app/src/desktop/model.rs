//! Display helpers and view-facing models ported from the original front-end.

use softether_tray_lib::client_dir::{ClientCandidate, ClientSource};
use softether_tray_lib::softether::{DiagResult, NicInfo};

use super::strings::{fmt, t};

pub const DEFAULT_NIC_NAME: &str = "softether";
pub const OVERVIEW_NIC_NAME: &str = "VPN";

pub fn format_bytes(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "0 B".to_owned();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = value;
    let mut index = 0;
    while size >= 1024.0 && index < UNITS.len() - 1 {
        size /= 1024.0;
        index += 1;
    }
    if size >= 100.0 || index == 0 {
        format!("{size:.0} {}", UNITS[index])
    } else {
        format!("{size:.1} {}", UNITS[index])
    }
}

pub fn format_rate(bytes_per_second: f64) -> String {
    format!("{}/s", format_bytes(bytes_per_second))
}

pub fn format_duration(seconds: i64) -> String {
    if seconds < 0 {
        return "—".to_owned();
    }
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        fmt(
            "duration.hoursMinutes",
            &[("h", &hours.to_string()), ("m", &minutes.to_string())],
        )
    } else if minutes > 0 {
        fmt(
            "duration.minutesSeconds",
            &[("m", &minutes.to_string()), ("s", &secs.to_string())],
        )
    } else {
        fmt("duration.seconds", &[("s", &secs.to_string())])
    }
}

pub fn localize_status(value: Option<&str>) -> String {
    let Some(value) = value.filter(|v| !v.is_empty()) else {
        return t("common.unknown").to_owned();
    };
    let lower = value.to_lowercase();
    if value.contains("未连接")
        || value.contains("离线")
        || lower.contains("not connected")
    {
        return t("status.disconnected").to_owned();
    }
    for (needle, key) in [
        ("连接完成", "status.completed"),
        ("Connection Completed", "status.completed"),
        ("已连接", "status.connected"),
        ("Connected", "status.connected"),
        ("连接中", "status.connecting"),
        ("Connecting", "status.connecting"),
    ] {
        if value.contains(needle) {
            return t(key).to_owned();
        }
    }
    value.to_owned()
}

fn is_disconnected(value: &str) -> bool {
    value.contains("未连接") || value.contains("离线") || value.to_lowercase().contains("not connected")
}

pub fn is_account_connected(status: Option<&str>) -> bool {
    let value = status.unwrap_or("");
    if is_disconnected(value) {
        return false;
    }
    ["已连接", "连接完成", "Connected", "Connection Completed"]
        .iter()
        .any(|needle| value.contains(needle))
}

pub fn is_account_connecting(status: Option<&str>) -> bool {
    let value = status.unwrap_or("");
    if value.is_empty() || is_disconnected(value) || is_account_connected(Some(value)) {
        return false;
    }
    [
        "连接中",
        "正在连接",
        "开始连接",
        "重试",
        "验证用户身份",
        "Connecting",
        "Retrying",
        "Authenticating",
    ]
    .iter()
    .any(|needle| value.contains(needle))
}

pub fn is_yes(value: Option<&str>) -> bool {
    matches!(value, Some("是")) || value.is_some_and(|v| v.trim().eq_ignore_ascii_case("yes"))
}

pub fn localize_flag(value: Option<&str>) -> String {
    let text = value.unwrap_or("");
    let suffix = |s: &str| s.replace("算法:", &format!("{}:", t("overview.algorithm")).replace("算法：", &format!("{}:", t("overview.algorithm"))));
    if let Some(rest) = text.strip_prefix("已启用") {
        return format!("{}{}", t("common.enabled"), suffix(rest));
    }
    if let Some(rest) = text.strip_prefix("已禁用") {
        return format!("{}{}", t("common.disabled"), suffix(rest));
    }
    text.to_owned()
}

pub fn next_nic_name(base: &str, existing: &[String]) -> String {
    let root = if base.trim().is_empty() {
        DEFAULT_NIC_NAME
    } else {
        base.trim()
    };
    let taken: Vec<String> = existing
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    if !taken.iter().any(|name| name == &root.to_lowercase()) {
        return root.to_owned();
    }
    let mut index = 2u32;
    loop {
        let candidate = format!("{root}{index}");
        if !taken.iter().any(|name| name == &candidate.to_lowercase()) {
            return candidate;
        }
        index += 1;
    }
}

pub fn basename(dir: &str) -> String {
    dir.split('/')
        .filter(|part| !part.is_empty())
        .next_back()
        .unwrap_or(dir)
        .to_owned()
}

pub fn join_warnings(list: &[String]) -> String {
    list.join(if softether_tray_lib::i18n::is_en() {
        "; "
    } else {
        "；"
    })
}

pub fn status_tone_text(status: Option<&str>) -> (&'static str, bool, bool) {
    if is_account_connected(status) {
        ("ok", true, false)
    } else if is_account_connecting(status) {
        ("warn", false, true)
    } else {
        ("off", false, false)
    }
}

pub fn diag_quality(result: &DiagResult) -> (&'static str, &'static str) {
    if result.received == 0 {
        return ("bad", t("diag.unreachable"));
    }
    if result.loss_percent >= 5.0 {
        return ("bad", t("diag.severe_loss"));
    }
    if result.loss_percent > 0.0 {
        return ("warn", t("diag.lossy"));
    }
    if result.rtt_avg_ms.unwrap_or(0.0) > 120.0 {
        return ("warn", t("diag.high_latency"));
    }
    ("ok", t("diag.normal"))
}

pub fn candidate_label(candidate: &ClientCandidate) -> String {
    let base = basename(&candidate.dir);
    if candidate.usable {
        base
    } else {
        format!("{base}{}", t("client.unusableSuffix"))
    }
}

pub fn source_from_str(value: Option<&str>) -> ClientSource {
    value
        .and_then(ClientSource::parse)
        .unwrap_or(ClientSource::Bundled)
}

pub fn nic_names(nics: &[NicInfo]) -> Vec<String> {
    nics.iter().map(|nic| nic.name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_like_the_frontend() {
        assert_eq!(format_bytes(0.0), "0 B");
        assert_eq!(format_bytes(1023.0), "1023 B");
        assert_eq!(format_bytes(1024.0), "1.0 KB");
        assert_eq!(format_bytes(150_000.0), "146 KB");
        assert_eq!(format_rate(2048.0), "2.0 KB/s");
    }

    #[test]
    fn picks_next_nic_name_case_insensitively() {
        let existing = vec!["VPN".to_owned(), "vpn2".to_owned()];
        assert_eq!(next_nic_name("vpn", &existing), "vpn3");
        assert_eq!(next_nic_name("lan", &existing), "lan");
        assert_eq!(next_nic_name("", &existing), DEFAULT_NIC_NAME);
    }

    #[test]
    fn status_helpers_handle_connecting_and_disconnected() {
        assert!(is_account_connecting(Some("连接中")));
        assert!(is_account_connecting(Some("Retrying")));
        assert!(!is_account_connecting(Some("未连接")));
        assert!(is_account_connected(Some("已连接")));
        assert!(!is_account_connected(Some("Not Connected")));
        assert!(is_yes(Some("是")));
        assert!(is_yes(Some(" Yes ")));
        assert!(!is_yes(Some("否")));
    }
}
