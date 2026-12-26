// chars with special meaning in templating
// `/` is the section separator
pub const RESERVED_CHARS: &str = "\\/?";
// should we also restrict prefixes: !@=^_?.

// . is kinda ugly but nested views aren't a full feature anyway
pub const VIEW_SEP: &str = "-";
pub const INTERNAL_VIEW_SEP: &str = "/";

// disjoint from view_char
// maybe this will be the set of allowed output-sep chars
pub fn separator_char(c: char) -> bool {
    "-:&".contains(c)
}

// restricts view name and view alias.
// Should not allow '_'.
pub fn view_char(c: char) -> bool {
    !separator_char(c) && c.is_alphanumeric()
}

pub const PUNCT_CHARS: &str = "_!%,@.- ?+=+~";

// based on allowed shell alias chars, subset of name_char.
pub fn alias_char(c: char) -> bool {
    view_char(c) || PUNCT_CHARS[..7].contains(c)
}

// output-sep is ok since views are flat
// we should not allow '/' at least, for template purposes as well because thats our internal view separator, unsure of anything else
// user responsibility to ensure the name is valid in their shell
// must be disjoint from RESERVED_CHARS
pub fn name_char(c: char) -> bool {
    !RESERVED_CHARS.contains(c)
}

// chars which cannot appear in a shell function declaration header (`name() {`)
const SHELL_NAME_DENY: &str = "()$@#;{}'\"";

pub fn shell_name_char(c: char) -> bool {
    !RESERVED_CHARS.contains(c) && !c.is_whitespace() && !SHELL_NAME_DENY.contains(c)
}

// all chars which can appear in template: $${..}
// must contain VIEW_SEP, name_char, reserved_chars
pub fn template_char(c: char) -> bool {
    name_char(c) || RESERVED_CHARS.contains(c)
}

pub fn desc_char(_c: char) -> bool {
    true // todo: restrictions?
}
