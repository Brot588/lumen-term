//! URL detection inside a rendered terminal line, and opening them.

use crate::term::Cell;

pub struct Span {
    pub start: usize,
    pub end: usize,
    pub url: String,
}

/// Find http(s):// and www. links in one terminal row.
pub fn find_links(line: &[Cell], hyperlinks: &[String]) -> Vec<Span> {
    let mut text = String::new();
    let mut col_at: Vec<usize> = Vec::new();
    let mut link_at: Vec<Option<u32>> = Vec::new();
    for (i, cell) in line.iter().enumerate() {
        if cell.wide {
            continue;
        }
        let ch = if cell.ch == '\0' { ' ' } else { cell.ch };
        let start = text.len();
        text.push(ch);
        for _ in start..text.len() {
            col_at.push(i);
            link_at.push(cell.link);
        }
    }
    col_at.push(line.len());

    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let Some(id) = link_at[i] else {
            i += 1;
            continue;
        };
        let start = i;
        let mut end = i;
        while end < text.len() && link_at[end] == Some(id) {
            end += 1;
        }
        if let Some(url) = hyperlinks.get(id as usize) {
            if !url.is_empty() {
                spans.push(Span {
                    start: col_at[start],
                    end: col_at[end - 1],
                    url: url.clone(),
                });
            }
        }
        i = end;
    }
    i = 0;
    while i < bytes.len() {
        if link_at[i].is_some() {
            i += 1;
            continue;
        }
        if !text.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &text[i..];
        let rest_bytes = rest.as_bytes();
        let prefix = ["https://", "http://", "file://", "ssh://", "www."]
            .iter()
            .find(|p| {
                let pb = p.as_bytes();
                rest_bytes.len() >= pb.len() && rest_bytes[..pb.len()].eq_ignore_ascii_case(pb)
            });
        let Some(p) = prefix else {
            if let Some(end) = bare_domain_end(&text, i) {
                spans.push(Span {
                    start: col_at[i],
                    end: col_at[end - 1],
                    url: format!("https://{}", &text[i..end]),
                });
                i = end;
            } else {
                i += 1;
            }
            continue;
        };
        let mut end = i + p.len();
        while end < bytes.len() {
            let b = bytes[end];
            let ok = b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'-' | b'.'
                        | b'_'
                        | b'~'
                        | b':'
                        | b'/'
                        | b'?'
                        | b'#'
                        | b'&'
                        | b'='
                        | b'%'
                        | b'+'
                        | b'@'
                        | b'['
                        | b']'
                        | b'!'
                        | b'$'
                        | b'\''
                        | b'('
                        | b')'
                        | b'*'
                        | b','
                        | b';'
                );
            if !ok {
                break;
            }
            end += 1;
        }
        while end > i + p.len() {
            let last = bytes[end - 1];
            if matches!(
                last,
                b'.' | b',' | b';' | b':' | b'!' | b'?' | b')' | b']' | b'}' | b'\'' | b'"'
            ) {
                end -= 1;
            } else {
                break;
            }
        }
        if end > i + p.len() && text.is_char_boundary(end) {
            spans.push(Span {
                start: col_at[i],
                end: col_at[end - 1],
                url: text[i..end].to_string(),
            });
            i = end;
        } else {
            i += 1;
        }
    }
    spans
}

const TLDS: &[&str] = &[
    "com", "org", "net", "io", "dev", "app", "ai", "cn", "co", "uk", "de", "jp", "fr", "info",
    "xyz", "me", "sh", "tech", "cloud", "site", "page", "blog", "run", "tv", "gg", "so", "live",
    "pro", "edu", "gov",
];

fn bare_domain_end(text: &str, i: usize) -> Option<usize> {
    if i >= text.len() || !text.is_char_boundary(i) {
        return None;
    }
    if let Some(prev) = text[..i].chars().next_back() {
        if !(prev.is_whitespace() || "([<\"'".contains(prev)) {
            return None;
        }
    }
    let bytes = text.as_bytes();
    if !bytes[i].is_ascii_alphanumeric() {
        return None;
    }
    let mut j = i;
    while j < bytes.len() {
        let b = bytes[j];
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'.' {
            j += 1;
        } else {
            break;
        }
    }
    while j > i && bytes[j - 1] == b'.' {
        j -= 1;
    }
    let domain = &text[i..j];
    let dot = domain.rfind('.')?;

    let tld = domain[dot + 1..].to_ascii_lowercase();
    if !TLDS.contains(&tld.as_str()) {
        return None;
    }
    let mut end = j;
    if end < bytes.len() && bytes[end] == b'/' {
        end += 1;
        while end < bytes.len() {
            let b = bytes[end];
            let ok = b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'-' | b'.'
                        | b'_'
                        | b'~'
                        | b':'
                        | b'/'
                        | b'?'
                        | b'#'
                        | b'&'
                        | b'='
                        | b'%'
                        | b'+'
                        | b'@'
                        | b'['
                        | b']'
                        | b'!'
                        | b'$'
                        | b'\''
                        | b'('
                        | b')'
                        | b'*'
                        | b','
                        | b';'
                );
            if !ok {
                break;
            }
            end += 1;
        }
    }
    while end > j {
        let last = bytes[end - 1];
        if matches!(
            last,
            b'.' | b',' | b';' | b':' | b'!' | b'?' | b')' | b']' | b'}' | b'\'' | b'"'
        ) {
            end -= 1;
        } else {
            break;
        }
    }
    if end > j {
        Some(end)
    } else {
        None
    }
}

pub fn open(url: &str) {
    let url = if url.to_ascii_lowercase().starts_with("www.") {
        format!("https://{url}")
    } else {
        url.to_string()
    };
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    unsafe {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                op: *const u16,
                file: *const u16,
                params: *const u16,
                dir: *const u16,
                show: i32,
            ) -> isize;
        }
        ShellExecuteW(
            0,
            op.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::Cell;

    fn line(s: &str) -> Vec<Cell> {
        s.chars()
            .map(|ch| Cell {
                ch,
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn finds_https_links() {
        let cells = line("see https://example.com/a?b=1, ok");
        let links = find_links(&cells, &[]);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://example.com/a?b=1");
        assert_eq!(&cells[links[0].start].ch, &'h');
    }

    #[test]
    fn ignores_plain_words() {
        assert!(find_links(&line("hello world http"), &[]).is_empty());
    }

    #[test]
    fn cjk_before_a_link_does_not_panic() {
        let links = find_links(&line("中文输出 https://a.b/c"), &[]);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://a.b/c");
    }

    #[test]
    fn finds_bare_domains() {
        let links = find_links(&line("visit example.com/path now"), &[]);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://example.com/path");
    }

    #[test]
    fn ignores_files_and_emails() {
        assert!(find_links(&line("file.txt user@example.com"), &[]).is_empty());
    }

    #[test]
    fn follows_osc8_hyperlinks() {
        let mut cells = line("click here");
        for cell in &mut cells {
            cell.link = Some(0);
        }
        let links = find_links(&cells, &["https://example.com/x".to_string()]);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://example.com/x");
    }

    #[test]
    fn trims_trailing_punctuation() {
        let links = find_links(&line("(http://a.b/c)."), &[]);
        assert_eq!(links[0].url, "http://a.b/c");
    }
}
