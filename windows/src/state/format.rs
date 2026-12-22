//! Formatting helpers shared by the Windows UI (tnum-ready strings, UI-HC-12).
//! All functions are pure and unit-tested.

/// Format a byte count using binary units (KiB/MiB/GiB).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if b < KIB {
        format!("{bytes} B")
    } else if b < MIB {
        format!("{:.2} KiB", b / KIB)
    } else if b < GIB {
        format!("{:.2} MiB", b / MIB)
    } else if b < TIB {
        format!("{:.2} GiB", b / GIB)
    } else {
        format!("{:.2} TiB", b / TIB)
    }
}

/// Format a transfer speed in bytes/sec as `.. /s`.
pub fn format_speed(bytes_per_sec: f64) -> String {
    if bytes_per_sec <= 0.0 {
        "0 B/s".to_string()
    } else {
        format!("{} /s", format_bytes(bytes_per_sec as u64))
    }
}

/// Format an ETA in seconds. `None` means unknown.
pub fn format_eta(seconds: Option<u64>) -> String {
    match seconds {
        None | Some(0) => "—".to_string(),
        Some(s) => {
            let h = s / 3600;
            let m = (s % 3600) / 60;
            let sec = s % 60;
            if h > 0 {
                format!("{h:02}:{m:02}:{sec:02}")
            } else {
                format!("{m:02}:{sec:02}")
            }
        }
    }
}

/// Format a share ratio with 2 decimals.
pub fn format_ratio(ratio: f64) -> String {
    format!("{ratio:.2}")
}

/// Decode a 2-bit piece status `0b00..0b11` from a packed byte at `index`.
pub fn piece_state_at(packed: &[u8], index: usize) -> u8 {
    if packed.is_empty() {
        return 0;
    }
    let byte = packed[index / 4];
    let shift = (3 - (index % 4)) * 2;
    (byte >> shift) & 0b11
}

/// Human label for a 2-bit piece status (UI-HC-12: no raw jargon on primary screens).
pub fn piece_label(state: u8) -> &'static str {
    match state {
        0b00 => "Missing",
        0b01 => "Priority",
        0b10 => "Downloading",
        0b11 => "Complete",
        _ => "Unknown",
    }
}

/// Percentage string `0.0%`..`100.0%` from verified / total.
pub fn format_percent(verified: u64, total: u64) -> String {
    if total == 0 {
        "0.0%".to_string()
    } else {
        let pct = (verified as f64 / total as f64) * 100.0;
        format!("{pct:.1}%")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.00 KiB");
        assert_eq!(format_bytes(3_850_000_000), "3.59 GiB");
        assert_eq!(format_bytes(1_099_511_627_776), "1.00 TiB");
    }

    #[test]
    fn speed_format() {
        assert_eq!(format_speed(0.0), "0 B/s");
        assert!(format_speed(12_400_000.0).contains("MiB /s"));
    }

    #[test]
    fn eta_format() {
        assert_eq!(format_eta(None), "—");
        assert_eq!(format_eta(Some(0)), "—");
        assert_eq!(format_eta(Some(4)), "00:04");
        assert_eq!(format_eta(Some(252)), "04:12");
        assert_eq!(format_eta(Some(15132)), "04:12:12");
    }

    #[test]
    fn ratio_format() {
        assert_eq!(format_ratio(0.0), "0.00");
        assert_eq!(format_ratio(1.24), "1.24");
    }

    #[test]
    fn piece_decode_no_oob() {
        assert_eq!(piece_state_at(&[], 0), 0);
        assert_eq!(piece_state_at(&[], 1024), 0);
        // bits: 0b00_01_10_11 => 0,1,2,3
        let packed = [0b00_01_10_11u8];
        assert_eq!(piece_state_at(&packed, 0), 0);
        assert_eq!(piece_state_at(&packed, 1), 1);
        assert_eq!(piece_state_at(&packed, 2), 2);
        assert_eq!(piece_state_at(&packed, 3), 3);
    }

    #[test]
    fn percent_format() {
        assert_eq!(format_percent(0, 0), "0.0%");
        assert_eq!(format_percent(1_850_000_000, 3_850_000_000), "48.1%");
        assert_eq!(format_percent(100, 100), "100.0%");
    }
}
