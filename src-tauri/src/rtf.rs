//! ProPresenter keeps slide text as RTF in which every non-ASCII character is
//! escaped as \uN? (a decimal code point plus one fallback character). This
//! walks the control words and groups and rebuilds plain text, with \par and
//! \line as line breaks.

pub fn rtf_to_text(rtf: &str) -> String {
    let c: Vec<char> = rtf.chars().collect();
    let len = c.len();
    let mut out: Vec<u16> = Vec::new();
    let mut i = 0;
    // What a group inherits and gives back when it closes.
    #[derive(Clone, Copy)]
    struct Group {
        /// Inside a table, a picture or an unknown destination: no text.
        skip: bool,
        /// How many stand-in characters follow each \uN (\ucN, 1 by default).
        uc: usize,
        font: i64,
    }
    let mut g = Group { skip: false, uc: 1, font: -1 };
    let mut stack: Vec<Group> = Vec::new();
    // Code pages: \ansicpgN for the document, \fcharsetN per font. Windows
    // writes Cyrillic as \'cf\'f0… in the font's own code page.
    let mut doc_cp = encoding_rs::WINDOWS_1252;
    let mut fonts: std::collections::HashMap<i64, &'static encoding_rs::Encoding> = Default::default();
    let mut in_fonttbl: Option<usize> = None;
    let mut table_font = -1i64;
    let push = |out: &mut Vec<u16>, ch: char| {
        let mut b = [0u16; 2];
        out.extend_from_slice(ch.encode_utf16(&mut b));
    };

    while i < len {
        match c[i] {
            '{' => {
                stack.push(g);
                i += 1;
            }
            '}' => {
                g = stack.pop().unwrap_or(g);
                if in_fonttbl.is_some_and(|d| stack.len() < d) {
                    in_fonttbl = None;
                }
                i += 1;
            }
            // A line end in the file is only layout; text breaks are \par,
            // \line or a backslash before the line end.
            '\r' | '\n' => i += 1,
            '\\' => {
                i += 1;
                let Some(&next) = c.get(i) else { break };
                if next == '\'' {
                    let hex: String = c.iter().skip(i + 1).take(2).collect();
                    i = (i + 3).min(len);
                    if g.skip {
                        continue;
                    }
                    if let Ok(b) = u8::from_str_radix(&hex, 16) {
                        let enc = fonts.get(&g.font).copied().unwrap_or(doc_cp);
                        out.extend(enc.decode_without_bom_handling(&[b]).0.encode_utf16());
                    }
                    continue;
                }
                if !next.is_ascii_alphabetic() {
                    i += 1;
                    match next {
                        // {\*\something …}: a destination this reader doesn't know.
                        '*' => g.skip = true,
                        '\\' | '{' | '}' if !g.skip => push(&mut out, next),
                        '~' if !g.skip => push(&mut out, ' '),
                        '_' if !g.skip => push(&mut out, '-'),
                        '\r' | '\n' if !g.skip => {
                            out.push('\n' as u16);
                            if next == '\r' && c.get(i) == Some(&'\n') {
                                i += 1;
                            }
                        }
                        _ => {} // \- (a possible hyphen) and the like
                    }
                    continue;
                }
                let mut word = String::new();
                while i < len && c[i].is_ascii_alphabetic() {
                    word.push(c[i]);
                    i += 1;
                }
                let mut num = String::new();
                if i + 1 < len && c[i] == '-' && c[i + 1].is_ascii_digit() {
                    num.push('-');
                    i += 1;
                }
                while i < len && c[i].is_ascii_digit() {
                    num.push(c[i]);
                    i += 1;
                }
                if i < len && c[i] == ' ' {
                    i += 1;
                }
                let n: Option<i64> = num.parse().ok();
                match word.as_str() {
                    "u" if n.is_some() => {
                        let code = n.unwrap_or(0);
                        if !g.skip {
                            out.push((if code < 0 { code + 65536 } else { code }) as u16);
                        }
                        // The stand-in for readers without Unicode: a plain
                        // character or a \'hh; never another command.
                        for _ in 0..g.uc {
                            match (c.get(i), c.get(i + 1)) {
                                (Some('\\'), Some('\'')) => i = (i + 4).min(len),
                                (Some('\\' | '{' | '}' | '\r' | '\n'), _) | (None, _) => break,
                                _ => i += 1,
                            }
                        }
                    }
                    "uc" => g.uc = n.unwrap_or(1).clamp(0, 8) as usize,
                    "ansicpg" => doc_cp = code_page(n.unwrap_or(0)).unwrap_or(doc_cp),
                    "f" => {
                        g.font = n.unwrap_or(-1);
                        if in_fonttbl.is_some() {
                            table_font = g.font;
                        }
                    }
                    "fcharset" if in_fonttbl.is_some() => {
                        if let Some(e) = charset(n.unwrap_or(0)) {
                            fonts.insert(table_font, e);
                        }
                    }
                    "fonttbl" => {
                        g.skip = true;
                        in_fonttbl = Some(stack.len());
                    }
                    "colortbl" | "expandedcolortbl" | "listtable" | "listoverridetable" | "stylesheet" | "info" | "pict" => g.skip = true,
                    _ if g.skip => {}
                    "par" | "line" | "sect" | "page" | "row" => out.push('\n' as u16),
                    "tab" | "cell" | "emspace" | "enspace" => out.push(' ' as u16),
                    "lquote" => push(&mut out, '‘'),
                    "rquote" => push(&mut out, '’'),
                    "ldblquote" => push(&mut out, '“'),
                    "rdblquote" => push(&mut out, '”'),
                    "emdash" => push(&mut out, '—'),
                    "endash" => push(&mut out, '–'),
                    "bullet" => push(&mut out, '•'),
                    _ => {}
                }
            }
            ch => {
                if !g.skip {
                    push(&mut out, ch);
                }
                i += 1;
            }
        }
    }

    String::from_utf16_lossy(&out)
        .replace('\r', "")
        .split('\n')
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn code_page(n: i64) -> Option<&'static encoding_rs::Encoding> {
    use encoding_rs::*;
    Some(match n {
        1250 => WINDOWS_1250,
        1251 => WINDOWS_1251,
        1252 => WINDOWS_1252,
        1253 => WINDOWS_1253,
        1254 => WINDOWS_1254,
        1257 => WINDOWS_1257,
        10007 => X_MAC_CYRILLIC,
        10000 => MACINTOSH,
        _ => return None,
    })
}

/// \fcharsetN of a font → its code page. 0 (ANSI) and 1 (default) say nothing.
fn charset(n: i64) -> Option<&'static encoding_rs::Encoding> {
    code_page(match n {
        204 => 1251,
        238 => 1250,
        161 => 1253,
        162 => 1254,
        186 => 1257,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basic() {
        // Built with B (a backslash) so no tool can mistake the escapes.
        const B: char = '\\';
        let u = |n: i32| format!("{B}u{n}?");
        let rtf = format!(
            "{{{B}rtf1{B}ansi{B}ansicpg1252{{{B}fonttbl{B}f0{B}fnil Helvetica;}}{{{B}colortbl;{B}red255;}}{{{B}*{B}expandedcolortbl;;}}{B}pard{B}f0{B}fs120 {B}uc1{}{}{} {}{}{}{B}par Second line{B}line third}}",
            u(1042), u(1110), u(1076), u(1053), u(1077), u(1073)
        );
        assert_eq!(rtf_to_text(&rtf), "Від Неб\nSecond line\nthird");
        assert_eq!(rtf_to_text(r"{\rtf1 caf\'e9 \u-10179?\u-8704?}"), "café 😀");
    }
    #[test]
    fn mac_and_windows_dialects() {
        // macOS: \uc0 (no stand-in characters) and "\<line end>" as a break.
        assert_eq!(rtf_to_text("{\\rtf1\\ansi\\ansicpg1251\n\\f0\\fs120 \\uc0\\u1042 \\u1110 \\u1076  \\u1041 \\\nTwo}"), "Від Б\nTwo");
        // Windows: Cyrillic as bytes in the font's own code page.
        assert_eq!(rtf_to_text(r"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0\fnil Arial;}{\f1\fnil\fcharset204 Arial;}}\f0 caf\'e9 \f1\'cf\'f0\'e8\'ef\'e5\'e2\f0  it\rquote s}"), "café Припев it’s");
        // The stand-in may itself be a byte escape.
        assert_eq!(rtf_to_text(r"{\rtf1\u1055\'cf\u1088\'f0}"), "Пр");
        // Destinations inside a skipped one don't switch the text back on.
        assert_eq!(rtf_to_text(r"{\rtf1{\*\generator {\stylesheet x;}junk;}Text\~a\-b}"), "Text ab");
    }
}
