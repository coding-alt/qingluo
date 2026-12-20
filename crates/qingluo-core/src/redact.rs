/// Remove secrets and sensitive identifiers from text before it is logged or shown in errors.
pub fn scrub(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for s in secrets {
        let s = s.trim();
        if s.len() >= 4 {
            out = out.replace(s, "***");
        }
    }
    out = scrub_bearer(&out);
    out = scrub_prefixed_tokens(&out, "sk-");
    out = scrub_prefixed_tokens(&out, "sk-ant-");
    out = scrub_hex_runs(&out);
    out = scrub_digit_runs(&out);
    out
}

fn scrub_bearer(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.to_ascii_lowercase().find("bearer ") {
        out.push_str(&rest[..idx + 7]);
        rest = &rest[idx + 7..];
        let end = rest.find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == '}' || c == ']').unwrap_or(rest.len());
        if end > 0 { out.push_str("***"); }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn scrub_prefixed_tokens(s: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find(prefix) {
        // only treat as token at a boundary (start or non-alphanumeric before)
        let boundary = idx == 0 || !rest[..idx].chars().next_back().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false);
        if !boundary {
            out.push_str(&rest[..idx + prefix.len()]);
            rest = &rest[idx + prefix.len()..];
            continue;
        }
        out.push_str(&rest[..idx]);
        let after = &rest[idx + prefix.len()..];
        let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(after.len());
        if end >= 6 {
            out.push_str(prefix);
            out.push_str("***");
            rest = &after[end..];
        } else {
            out.push_str(prefix);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn scrub_hex_runs(s: &str) -> String {
    mask_runs(s, |c| c.is_ascii_hexdigit(), 32, |run| run.chars().all(|c| c.is_ascii_hexdigit()))
}

fn scrub_digit_runs(s: &str) -> String {
    // 18-digit Chinese ID or 16-19 digit bank card. Keep last 4 digits for readability.
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() { i += 1; }
            let len = i - start;
            // Must not be part of a longer alphanumeric token.
            let prev_ok = start == 0 || !chars[start - 1].is_ascii_alphanumeric();
            let next_ok = i >= chars.len() || !chars[i].is_ascii_alphanumeric();
            if (len == 18 || (16..=19).contains(&len)) && prev_ok && next_ok {
                let tail: String = chars[i - 4..i].iter().collect();
                out.push_str("****");
                out.push_str(&tail);
            } else {
                out.extend(&chars[start..i]);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn mask_runs<F, G>(s: &str, is_part: F, min_len: usize, all_ok: G) -> String
where
    F: Fn(char) -> bool,
    G: Fn(&str) -> bool,
{
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if is_part(chars[i]) {
            let start = i;
            while i < chars.len() && is_part(chars[i]) { i += 1; }
            let run: String = chars[start..i].iter().collect();
            let prev_alnum = start > 0 && chars[start - 1].is_ascii_alphanumeric();
            let next_alnum = i < chars.len() && chars[i].is_ascii_alphanumeric();
            if run.chars().count() >= min_len && !prev_alnum && !next_alnum && all_ok(&run) {
                out.push_str("***");
            } else {
                out.push_str(&run);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_known_secrets_and_bearer_tokens() {
        let out = scrub("Authorization: Bearer abcdef123456 failed with key sk-live-1234567890abcdef", &[]);
        assert!(!out.contains("abcdef123456"));
        assert!(!out.contains("sk-live-1234567890abcdef"));
        assert!(out.contains("Bearer ***"));
    }

    #[test]
    fn scrubs_explicit_secret_values() {
        let out = scrub("provider said: bad key sk-custom-secret-xyz", &["sk-custom-secret-xyz".into()]);
        assert_eq!(out, "provider said: bad key ***");
    }

    #[test]
    fn masks_hex_tokens_ids_and_bank_cards() {
        let hex = "a".repeat(40);
        let out = scrub(&format!("token {hex}"), &[]);
        assert!(out.contains("token ***"));
        let id = "110101199003071234";
        let out2 = scrub(&format!("身份证 {id}，银行卡 6222021234567890123"), &[]);
        assert!(!out2.contains(id));
        assert!(!out2.contains("6222021234567890123"));
        assert!(out2.contains("****1234"));
        // Short numbers stay intact.
        assert_eq!(scrub("等待 30 秒，共 1234 元", &[]), "等待 30 秒，共 1234 元");
    }
}
