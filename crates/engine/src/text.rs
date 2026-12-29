//! Numbers for people. 1 kB is 1000 bytes.

pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    let (v, unit) = match bytes {
        0..1000 => return format!("{bytes} B"),
        1000..999_950 => (b / 1e3, "kB"),
        999_950..999_950_000 => (b / 1e6, "MB"),
        _ => (b / 1e9, "GB"),
    };
    if v < 9.995 {
        format!("{v:.2} {unit}")
    } else if v < 99.95 {
        format!("{v:.1} {unit}")
    } else {
        format!("{v:.0} {unit}")
    }
}

/// With a sign, for changes
pub fn change(from: u64, to: u64) -> String {
    match from.cmp(&to) {
        std::cmp::Ordering::Less => format!("+{}", size(to - from)),
        std::cmp::Ordering::Equal => "0 B".into(),
        std::cmp::Ordering::Greater => format!("-{}", size(from - to)),
    }
}

/// `1234567` becomes `1,234,567`.
pub fn count(n: u64) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, c) in t.chars().enumerate() {
        if i > 0 && (t.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn share(part: f64) -> String {
    let p = 100.0 * part;
    if p <= 0.0 {
        "0 %".into()
    } else if p < 0.1 {
        "< 0.1 %".into()
    } else {
        format!("{p:.1} %")
    }
}

pub fn many(n: usize, one: &str, more: &str) -> String {
    format!("{} {}", count(n as u64), if n == 1 { one } else { more })
}

/// `5 MB`, `1.5GB` or `800`, in steps of 1000, and `MiB` in steps of 1024.
pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim().replace('_', "");
    let end = t.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(t.len());
    let n: f64 = t[..end].parse().ok()?;
    let k: f64 = match t[end..].trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "kb" | "k" => 1e3,
        "mb" | "m" => 1e6,
        "gb" | "g" => 1e9,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * k).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_right() {
        assert_eq!(
            [0, 999, 1000, 12_345, 999_949, 999_950, 123_456_789, 5_000_000_000].map(size),
            ["0 B", "999 B", "1.00 kB", "12.3 kB", "1000 kB", "1.00 MB", "123 MB", "5.00 GB"]
        );
        assert_eq!([0, 12, 123, 1234, 1_234_567].map(count), ["0", "12", "123", "1,234", "1,234,567"]);
        assert_eq!((change(5, 1005), change(1005, 5), change(1, 1)), ("+1.00 kB".into(), "-1.00 kB".into(), "0 B".into()));
        assert_eq!([0.0, 0.0001, 0.5, 1.0].map(share), ["0 %", "< 0.1 %", "50.0 %", "100.0 %"]);
        assert_eq!(
            ["5 MB", "1.5GB", "800", "2MiB", "x", "3 Q", "1_000 kB"].map(parse_size),
            [Some(5_000_000), Some(1_500_000_000), Some(800), Some(2_097_152), None, None, Some(1_000_000)]
        );
    }
}
