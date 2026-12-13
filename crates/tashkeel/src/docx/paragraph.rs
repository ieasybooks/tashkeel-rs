//! Project paragraph-level marks onto the original Word text elements.

use super::xml::{Edits, NodeId, ParsedXml, TextSpan};
use super::{document, is_mark};
use crate::Result;

enum Piece {
    Text {
        node: NodeId,
        range: std::ops::Range<usize>,
    },
    Structural(&'static str),
}

pub(super) struct Paragraph<'a> {
    xml: &'a ParsedXml,
    pieces: Vec<Piece>,
    original: String,
    limit: usize,
}

impl<'a> Paragraph<'a> {
    pub(super) fn new(xml: &'a ParsedXml, limit: usize) -> Self {
        Self {
            xml,
            pieces: Vec::new(),
            original: String::new(),
            limit,
        }
    }

    fn append(&mut self, text: &str) -> Result<()> {
        if text.len() > self.limit - self.original.len() {
            return Err(document("paragraph exceeds the text size limit"));
        }
        self.original.push_str(text);
        Ok(())
    }

    pub(super) fn text(&mut self, node: NodeId) -> Result<()> {
        let start = self.original.len();
        for span in spans(self.xml, node) {
            self.append(span?.0)?;
        }
        if self.original.len() != start {
            self.pieces.push(Piece::Text {
                node,
                range: start..self.original.len(),
            });
        }
        Ok(())
    }

    pub(super) fn structural(&mut self, text: &'static str) -> Result<()> {
        self.append(text)?;
        self.pieces.push(Piece::Structural(text));
        Ok(())
    }

    pub(super) fn transform(
        self,
        callback: &mut impl FnMut(&str) -> Result<String>,
        edits: &mut Edits<'_>,
    ) -> Result<()> {
        if !self
            .pieces
            .iter()
            .any(|piece| matches!(piece, Piece::Text { .. }))
        {
            return Ok(());
        }
        let transformed = callback(&self.original)?;
        if transformed.len() > self.limit {
            return Err(document(
                "transformed paragraph exceeds the text size limit",
            ));
        }
        if transformed == self.original {
            return Ok(());
        }
        if transformed.starts_with(is_mark) {
            return Err(document(
                "transformed text has a mark without a preceding base character",
            ));
        }
        let mut remaining = transformed.as_str();
        for piece in self.pieces {
            match piece {
                Piece::Structural(text) => {
                    let consumed = consume_bases(text, &mut remaining)?;
                    if consumed != text {
                        return Err(document(
                            "transformed text attaches a mark to a structural character",
                        ));
                    }
                }
                Piece::Text { node, range } => {
                    let source = &self.original[range];
                    let after = remaining;
                    for span in spans(self.xml, node) {
                        let (text, span) = span?;
                        let output = consume_bases(text, &mut remaining)?;
                        if output != text {
                            edits.replace(span, output)?;
                        }
                    }
                    // Trimming applies to a whole w:t across CDATA and comments.
                    let output = &after[..after.len() - remaining.len()];
                    if !visible_bases(source).eq(visible_bases(output))
                        && !self.xml.preserves_space(node)
                    {
                        return Err(document(
                            "diacritic replacement would change visible whitespace in Word text",
                        ));
                    }
                }
            }
        }
        if !remaining.is_empty() {
            return Err(document(
                "transformation changed base characters, punctuation, or whitespace",
            ));
        }
        Ok(())
    }
}

fn spans(xml: &ParsedXml, node: NodeId) -> impl Iterator<Item = Result<(&str, &TextSpan)>> {
    xml.children(node).iter().map(|&child| {
        xml.payload(child)
            .ok_or_else(|| document("nested elements inside Word text are unsupported"))
    })
}

fn visible_bases(text: &str) -> impl Iterator<Item = char> + '_ {
    text.trim_matches([' ', '\t', '\r', '\n'])
        .chars()
        .filter(|&ch| !is_mark(ch))
}

// Each base takes its following marks, including when those marks used to
// reside in a different run. The remaining suffix starts at the next base.
fn consume_bases<'a>(text: &str, remaining: &mut &'a str) -> Result<&'a str> {
    let start = *remaining;
    for base in text.chars().filter(|&ch| !is_mark(ch)) {
        let Some(rest) = remaining.strip_prefix(base) else {
            return Err(document(if remaining.is_empty() {
                "transformation removed base characters, punctuation, or whitespace"
            } else {
                "transformation changed base characters, punctuation, or whitespace"
            }));
        };
        *remaining = rest.trim_start_matches(is_mark);
    }
    Ok(&start[..start.len() - remaining.len()])
}
