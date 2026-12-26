pub fn split_words(input: &str) -> Vec<&str> {
    #[derive(PartialEq, Copy, Clone)]
    enum Class {
        Lower,
        Upper,
        Digit,
        Other,
    }

    fn class(c: char) -> Class {
        if c.is_ascii_lowercase() {
            Class::Lower
        } else if c.is_ascii_uppercase() {
            Class::Upper
        } else if c.is_ascii_digit() {
            Class::Digit
        } else {
            Class::Other
        }
    }

    let mut words = Vec::new();
    let mut start = None;
    let mut prev_class = Class::Other;

    for (i, c) in input.char_indices() {
        let curr_class = class(c);

        if curr_class == Class::Other {
            if let Some(s) = start.take() {
                words.push(&input[s..i]);
            }
            prev_class = Class::Other;
            continue;
        }

        if let Some(s) = start {
            // split on digit/letter transitions
            if curr_class != prev_class {
                // BUT keep Upper+Lower together (CamelCase)
                if !(prev_class == Class::Upper && curr_class == Class::Lower) {
                    words.push(&input[s..i]);
                    start = Some(i);
                }
            }
        } else {
            start = Some(i);
        }

        prev_class = curr_class;
    }

    if let Some(s) = start {
        words.push(&input[s..]);
    }

    words
}

#[cfg(feature = "english")]
pub static LANG: hypher::Lang = hypher::Lang::English;

pub fn split_and_hyphenate(input: &str) -> Vec<&str> {
    split_words(input)
        .into_iter()
        .flat_map(|word| hypher::hyphenate(word, LANG))
        .collect()
}
