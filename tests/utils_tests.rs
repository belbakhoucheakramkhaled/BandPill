use bandpill::utils::{
    atomic_write_file, base64_encode, encode_powershell_script, format_speed, format_usage,
    scale_px, to_wide_chars, unscale_px,
};

#[test]
fn test_base64_encode() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"Hello World"), "SGVsbG8gV29ybGQ=");
}

#[test]
fn test_encode_powershell_script() {
    // "Hello" in UTF-16LE is: H(72, 0), e(101, 0), l(108, 0), l(108, 0), o(111, 0)
    // Base64 encoding of those 10 bytes:
    let encoded = encode_powershell_script("Hello");
    assert_eq!(encoded, "SABlAGwAbABvAA==");
}

#[test]
fn test_format_speed_scales() {
    assert_eq!(format_speed(0.0), "0 B/s");
    assert_eq!(format_speed(512.0), "512 B/s");
    assert_eq!(format_speed(1023.0), "1023 B/s");
    assert_eq!(format_speed(1024.0), "1.0 KB/s");
    assert_eq!(format_speed(1536.0), "1.5 KB/s");
    assert_eq!(format_speed(1024.0 * 1024.0), "1.0 MB/s");
    assert_eq!(format_speed(4.8 * 1024.0 * 1024.0), "4.8 MB/s");
}

#[test]
fn test_format_usage_mb_mode() {
    let (num, unit, full) = format_usage(230.4, "MB");
    assert_eq!(num, "230");
    assert_eq!(unit, "MB");
    assert_eq!(full, "230 MB");

    let (num, unit, full) = format_usage(1500.0, "MB");
    assert_eq!(num, "1500");
    assert_eq!(unit, "MB");
    assert_eq!(full, "1500 MB");
}

#[test]
fn test_format_usage_compact_mode() {
    let (num, unit, full) = format_usage(230.0, "MB_COMPACT");
    assert_eq!(num, "230");
    assert_eq!(unit, "MB");
    assert_eq!(full, "230MB");
}

#[test]
fn test_format_usage_auto_mode() {
    // Under 1024 MB -> format as MB
    let (num, unit, full) = format_usage(850.2, "AUTO");
    assert_eq!(num, "850");
    assert_eq!(unit, "MB");
    assert_eq!(full, "850 MB");

    // Over 1024 MB (< 10 GB) -> format as X.X GB
    let (num, unit, full) = format_usage(1536.0, "AUTO");
    assert_eq!(num, "1.5");
    assert_eq!(unit, "GB");
    assert_eq!(full, "1.5 GB");

    // Over 10 GB -> format as rounded integer GB
    let (num, unit, full) = format_usage(12.4 * 1024.0, "AUTO");
    assert_eq!(num, "12");
    assert_eq!(unit, "GB");
    assert_eq!(full, "12 GB");
}

#[test]
fn test_to_wide_chars_null_termination() {
    let wide = to_wide_chars("Hello");
    assert_eq!(wide.len(), 6);
    assert_eq!(wide[5], 0);
    assert_eq!(wide[0], 'H' as u16);
    assert_eq!(wide[4], 'o' as u16);
}

#[test]
fn test_atomic_write_file_creates_and_replaces_cleanly() {
    let dir = std::env::temp_dir().join(format!("bandpill_atomic_test_{}", std::process::id()));
    let path = dir.join("nested").join("state.json");

    atomic_write_file(&path, "{\"v\":1}").expect("first atomic write");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"v\":1}");

    atomic_write_file(&path, "{\"v\":2,\"updated\":true}").expect("second atomic write");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\"v\":2,\"updated\":true}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_dpi_scale_and_unscale_roundtrip() {
    assert_eq!(scale_px(100, 1.0), 100);
    assert_eq!(scale_px(100, 1.5), 150);
    assert_eq!(scale_px(100, 2.0), 200);
    assert_eq!(unscale_px(150, 1.5), 100);
    assert_eq!(unscale_px(200, 2.0), 100);
}
