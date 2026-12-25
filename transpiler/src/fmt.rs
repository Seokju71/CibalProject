/// Comment-preserving 4-space formatter for Cibal (`.cib`) source files.
/// Tracks string literals, char literals, line/block comments, and `@raw` blocks
/// so embedded C++11 code and comments are preserved without mangling.
pub fn format_cibal(src: &str) -> String {
    let normalized = src.replace("\r\n", "\n");
    let mut out = String::with_capacity(normalized.len() + 16);
    let mut indent: usize = 0;
    let mut in_block_comment = false;
    let mut blank_run: usize = 0;
    let mut in_raw_depth: Option<usize> = None;

    for raw_line in normalized.lines() {
        let trimmed_end = raw_line.trim_end();
        let trimmed = trimmed_end.trim_start();

        if trimmed.is_empty() {
            if in_raw_depth.is_some() {
                out.push('\n');
                blank_run = 0;
            } else if blank_run == 0 && !out.is_empty() {
                out.push('\n');
                blank_run = 1;
            }
            continue;
        }
        blank_run = 0;

        // Track brace delta on this line outside comments/strings/chars.
        let (leading_closes, net_delta, starts_raw) =
            scan_line_braces(trimmed, &mut in_block_comment);

        if let Some(raw_start_depth) = in_raw_depth {
            // Preserve interior of @raw blocks verbatim, only trim trailing whitespace.
            let next_indent = (indent as isize + net_delta).max(0) as usize;
            if next_indent < raw_start_depth && leading_closes > 0 {
                // Closing brace of the @raw block itself.
                in_raw_depth = None;
                indent = next_indent;
                for _ in 0..indent {
                    out.push_str("    ");
                }
                out.push_str(trimmed);
                out.push('\n');
            } else {
                out.push_str(trimmed_end);
                out.push('\n');
                indent = next_indent;
            }
            continue;
        }

        let line_indent = indent.saturating_sub(leading_closes);
        for _ in 0..line_indent {
            out.push_str("    ");
        }
        out.push_str(trimmed);
        out.push('\n');

        let prev_indent = indent;
        indent = (indent as isize + net_delta).max(0) as usize;
        if starts_raw && indent > prev_indent {
            in_raw_depth = Some(indent);
        }
    }

    // Remove trailing blank lines, keep a single trailing newline.
    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Returns (leading_close_braces, net_brace_delta, line_opens_raw_block).
fn scan_line_braces(line: &str, in_block_comment: &mut bool) -> (usize, isize, bool) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut leading_closes = 0;
    let mut seen_non_close = false;
    let mut net: isize = 0;
    let mut in_str = false;
    let mut in_char = false;
    let starts_raw = !*in_block_comment && line.starts_with("@raw");

    while i < bytes.len() {
        let b = bytes[i];
        if *in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_str {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if in_char {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_char = false;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            *in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'"' {
            in_str = true;
            seen_non_close = true;
            i += 1;
            continue;
        }
        if b == b'\'' {
            in_char = true;
            seen_non_close = true;
            i += 1;
            continue;
        }
        if b == b'{' {
            net += 1;
            seen_non_close = true;
        } else if b == b'}' {
            if !seen_non_close {
                leading_closes += 1;
            }
            net -= 1;
        } else if !b.is_ascii_whitespace() {
            seen_non_close = true;
        }
        i += 1;
    }

    (leading_closes, net, starts_raw)
}

#[cfg(test)]
mod tests {
    use super::format_cibal;

    #[test]
    fn formats_indentation_blanks_and_raw_block() {
        let input = "fn main()->i32{  \nvar x = 1;  \n\n\nif x == 1{\nprintln(\"{x}\");\n}\n@raw {\n  int raw_v = 1;\n}\nreturn 0;\n}";
        let expected = "fn main()->i32{\n    var x = 1;\n\n    if x == 1{\n        println(\"{x}\");\n    }\n    @raw {\n  int raw_v = 1;\n    }\n    return 0;\n}\n";
        assert_eq!(format_cibal(input), expected);
    }

    #[test]
    fn ignores_braces_in_comments_and_strings() {
        let input = "fn f() -> i32 {\n// {\nlet s: str = \"}\";\nreturn 0;\n}";
        let expected = "fn f() -> i32 {\n    // {\n    let s: str = \"}\";\n    return 0;\n}\n";
        assert_eq!(format_cibal(input), expected);
    }
}
