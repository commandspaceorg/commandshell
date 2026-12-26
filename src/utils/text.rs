//! Text helpers shared by attribute parsing.

/// Splits `s` on unescaped `,`, turning `\,` into `,`.
///
/// Every other backslash is kept verbatim, so readline/fish key specs (`\C-e`, `\ce`) survive
/// tag parsing unchanged.
pub fn split_unescaped_comma(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&',') => {
                chars.next();
                current.push(',');
            }
            ',' => parts.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }

    parts.push(current);
    parts
}
