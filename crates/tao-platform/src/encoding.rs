//! Text encoding helpers for HTTP responses returned by external plugin APIs
//! (such as GBK / GB18030 Chinese financial endpoints alongside UTF-8 JSON).

/// Decode an HTTP response body into UTF-8 text.
///
/// 1. When `content_type` explicitly declares `gb18030`, `gbk`, or `gb2312`,
///    attempts GB18030 decoding first (falling back to UTF-8).
/// 2. Otherwise attempts zero-overhead UTF-8 validation first, falling back to
///    GB18030 decoding on macOS when non-UTF-8 bytes are encountered, and
///    finally `String::from_utf8_lossy`.
pub fn decode_http_text(bytes: &[u8], content_type: Option<&str>) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    let prefers_gb = content_type.is_some_and(|ct| {
        let lower = ct.to_ascii_lowercase();
        lower.contains("gb18030") || lower.contains("gbk") || lower.contains("gb2312")
    });

    if prefers_gb && let Some(decoded) = decode_gb18030(bytes) {
        return decoded;
    }

    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_owned();
    }

    if let Some(decoded) = decode_gb18030(bytes) {
        return decoded;
    }

    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(target_os = "macos")]
fn decode_gb18030(bytes: &[u8]) -> Option<String> {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use objc2::AnyThread;
    use objc2_foundation::NSString;

    // `CFStringConvertEncodingToNSStringEncoding(kCFStringEncodingGB_18030_2000)`
    // (`0x8000_0000 | 0x0632`), a strict superset of GB2312 and GBK on macOS.
    const NS_GB_18030_2000_STRING_ENCODING: usize = 0x8000_0632;

    let ptr = NonNull::new(bytes.as_ptr().cast_mut().cast::<c_void>())?;
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: `ptr` points to `bytes.len()` valid immutable bytes for the
        // duration of `initWithBytes_length_encoding`, which copies the decoded
        // characters into the newly allocated `NSString`.
        let ns_str = unsafe {
            NSString::initWithBytes_length_encoding(
                NSString::alloc(),
                ptr,
                bytes.len(),
                NS_GB_18030_2000_STRING_ENCODING,
            )
        }?;
        Some(ns_str.to_string())
    })
}

#[cfg(not(target_os = "macos"))]
fn decode_gb18030(_bytes: &[u8]) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_responses_unchanged() {
        let raw = "贵州茅台 · Kweichow Moutai";
        assert_eq!(
            decode_http_text(raw.as_bytes(), Some("application/json; charset=utf-8")),
            raw
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn decodes_gbk_stock_quote_payloads_on_macos() {
        // "贵州茅台" in GBK: B9 F3 D6 DD C3 A9 CC A8
        let mut payload = b"v_sh600519=\"1~".to_vec();
        payload.extend_from_slice(&[0xB9, 0xF3, 0xD6, 0xDD, 0xC3, 0xA9, 0xCC, 0xA8]);
        payload.extend_from_slice(b"~600519~1568.00\";");

        let decoded = decode_http_text(&payload, Some("text/plain; charset=GBK"));
        assert_eq!(decoded, "v_sh600519=\"1~贵州茅台~600519~1568.00\";");

        // Also falls back to GB18030 automatically even without a charset header.
        let auto_decoded = decode_http_text(&payload, None);
        assert_eq!(auto_decoded, "v_sh600519=\"1~贵州茅台~600519~1568.00\";");
    }
}
