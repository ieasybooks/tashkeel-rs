use std::collections::HashMap;

use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use crate::{Error, Model, Result, inference::CATT_POSITIONS};

use super::{is_arabic_letter, is_tashkeel};

#[derive(Deserialize)]
struct Vocabulary {
    characters: HashMap<String, i64>,
    classes: HashMap<usize, String>,
}

pub(crate) struct Tokenizer {
    model: Model,
    characters: HashMap<char, i64>,
    classes: Vec<String>,
}

pub(crate) struct Encoded {
    pub(crate) ids: Vec<i64>,
    /// Byte offsets into the original input. None means no safe mark target.
    pub(crate) sources: Vec<Option<usize>>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct TokenCounter {
    pub(crate) positions: usize,
    pending_space: bool,
}

impl Tokenizer {
    pub(crate) fn new(model: Model) -> Result<Self> {
        let json = match model {
            Model::Shakkelha => include_str!("../../data/shakkelha.json"),
            Model::Catt => include_str!("../../data/catt.json"),
        };
        let vocabulary: Vocabulary = serde_json::from_str(json)?;
        let classes = (0..model.class_count())
            .map(|index| {
                vocabulary.classes.get(&index).cloned().ok_or_else(|| {
                    Error::Model(format!("embedded {model} vocabulary lacks class {index}"))
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let characters = vocabulary
            .characters
            .into_iter()
            .filter_map(|(key, value)| {
                let mut chars = key.chars();
                let first = chars.next()?;
                chars.next().is_none().then_some((first, value))
            })
            .collect();
        Ok(Self {
            model,
            characters,
            classes,
        })
    }

    pub(crate) fn position_limit(&self) -> usize {
        match self.model {
            Model::Shakkelha => usize::MAX - 2,
            // Encoder-only CATT does not pass BOS or EOS to the encoder.
            Model::Catt => CATT_POSITIONS,
        }
    }

    pub(crate) fn count_after(&self, mut counter: TokenCounter, c: char) -> TokenCounter {
        match self.model {
            Model::Catt => counter.catt(c, |_, _| {}),
            Model::Shakkelha => counter.positions += usize::from(!is_tashkeel(c)),
        }
        counter
    }

    pub(crate) fn encode(&self, text: &str) -> Encoded {
        let mut encoded = Encoded {
            ids: Vec::new(),
            sources: Vec::new(),
        };
        if self.model == Model::Shakkelha {
            encoded.push(1, None);
            for (offset, c) in text.char_indices().filter(|&(_, c)| !is_tashkeel(c)) {
                encoded.push(
                    self.characters.get(&c).copied().unwrap_or(3),
                    is_arabic_letter(c).then_some(offset),
                );
            }
            encoded.push(2, None);
        } else {
            let mut counter = TokenCounter::default();
            for (offset, c) in text.char_indices() {
                counter.catt(c, |letter, target| {
                    encoded.push(self.characters[&letter], target.then_some(offset));
                });
            }
        }
        encoded
    }

    pub(crate) fn render(
        &self,
        original: &str,
        encoded: &Encoded,
        labels: &[usize],
    ) -> Result<String> {
        if labels.len() != encoded.ids.len() || labels.iter().any(|&id| id >= self.classes.len()) {
            return Err(Error::Inference(
                "model returned invalid label count or class".into(),
            ));
        }
        let mut predictions = encoded
            .sources
            .iter()
            .zip(labels)
            .filter_map(|(&offset, &id)| offset.map(|offset| (offset, self.classes[id].as_str())))
            .peekable();
        let mut output = String::with_capacity(original.len());
        for (offset, c) in original.char_indices() {
            if is_tashkeel(c) {
                continue;
            }
            output.push(c);
            if predictions
                .peek()
                .is_some_and(|&(position, _)| position == offset)
                && let Some((_, marks)) = predictions.next()
            {
                // Special output classes carry no printable diacritics.
                output.extend(marks.chars().filter(|&mark| is_tashkeel(mark)));
            }
        }
        Ok(output)
    }
}

impl Encoded {
    fn push(&mut self, id: i64, source: Option<usize>) {
        self.ids.push(id);
        self.sources.push(source);
    }

    pub(crate) fn has_targets(&self) -> bool {
        self.sources.iter().any(Option::is_some)
    }
}

impl TokenCounter {
    // Use the same normalized positions for chunk limits and model inputs.
    fn catt(&mut self, c: char, mut emit: impl FnMut(char, bool)) {
        let mut push = |letter, target| {
            if letter == ' ' {
                self.pending_space = self.positions > 0;
                return;
            }
            if self.pending_space {
                emit(' ', false);
                self.positions += 1;
                self.pending_space = false;
            }
            emit(letter, target);
            self.positions += 1;
        };
        if matches!(c, '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}') {
            // Keep multi-letter ligatures as context. Their internal marks
            // cannot be placed safely on one original scalar.
            let mut letters = c.nfkc().filter_map(catt_letter).peekable();
            if let Some(first) = letters.next() {
                push(first, letters.peek().is_none());
                for letter in letters {
                    push(letter, false);
                }
            }
        } else if let Some(letter) = catt_letter(c) {
            push(letter, true);
        }
    }
}

fn catt_letter(c: char) -> Option<char> {
    match c {
        '\u{0640}' | '\u{0670}' => None,
        '\u{0671}' => Some('ا'),
        c if is_tashkeel(c) => None,
        c if is_arabic_letter(c) => Some(c),
        _ => Some(' '),
    }
}
