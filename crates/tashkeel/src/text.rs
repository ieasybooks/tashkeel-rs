//! Text preservation and model-independent handling of Arabic diacritics.
//!
//! Only the eight common tashkeel marks U+064B–U+0652 are replaced. Other
//! combining marks, base characters, punctuation and whitespace are retained.

pub(crate) mod tokenizer;

/// Whether a character is one of the eight common Arabic tashkeel marks.
pub fn is_tashkeel(character: char) -> bool {
    matches!(character, '\u{064b}'..='\u{0652}')
}

/// Remove exactly the eight common tashkeel marks, preserving everything else.
pub fn strip_tashkeel(text: &str) -> String {
    text.chars().filter(|&c| !is_tashkeel(c)).collect()
}

pub(crate) fn is_arabic_letter(character: char) -> bool {
    matches!(character, '\u{0621}'..='\u{063a}' | '\u{0641}'..='\u{064a}')
}

/// Split on sentence/paragraph boundaries, then words, then Unicode scalars.
/// Every source scalar (including old tashkeel) consumes the scalar budget.
pub(crate) fn chunks<'a>(
    text: &'a str,
    scalar_limit: usize,
    tokenizer: &'a tokenizer::Tokenizer,
) -> impl Iterator<Item = &'a str> + Clone {
    text.split_inclusive(|c| {
        matches!(
            c,
            '\n' | '\r' | '\u{2028}' | '\u{2029}' | '.' | '!' | '?' | '؟' | '؛'
        )
    })
    .flat_map(move |mut remaining| {
        std::iter::from_fn(move || {
            if remaining.is_empty() {
                return None;
            }
            let mut end = 0;
            let mut word_boundary = 0;
            let mut counter = tokenizer::TokenCounter::default();
            for (offset, c) in remaining.char_indices().take(scalar_limit) {
                let next = tokenizer.count_after(counter, c);
                if next.positions > tokenizer.position_limit() {
                    break;
                }
                counter = next;
                end = offset + c.len_utf8();
                if c.is_whitespace() {
                    word_boundary = end;
                }
            }
            // Validated limits and the bounded per-character normalization ensure
            // at least one scalar always fits. Never split a UTF-8 code point.
            debug_assert!(end > 0);
            if end < remaining.len() && word_boundary > 0 {
                end = word_boundary;
            }
            let (chunk, rest) = remaining.split_at(end);
            remaining = rest;
            Some(chunk)
        })
    })
}

#[cfg(test)]
mod tests;
