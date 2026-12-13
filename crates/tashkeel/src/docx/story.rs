//! Traverse the current revision view without flattening the retained XML tree.

use super::xml::{
    self, MC, NodeId, ParsedXml, WORD, expanded_name, is_element, is_word, word_attr,
};
use super::{Limits, document, is_mark};
use crate::Result;

struct Segment<'a> {
    span: Option<&'a xml::TextSpan>,
    text: &'a str,
}

#[derive(Default)]
struct Paragraph<'a> {
    segments: Vec<Segment<'a>>,
    text_elements: Vec<(NodeId, std::ops::Range<usize>)>,
    bytes: usize,
}

struct Walker<'a, F> {
    xml: &'a ParsedXml,
    limits: Limits,
    callback: &'a mut F,
    paragraph: Option<Paragraph<'a>>,
    /// True for the displayed result, false for the field instruction phase.
    fields: Vec<bool>,
    edits: xml::Edits<'a>,
}

pub(super) fn transform(
    xml: &ParsedXml,
    original: &[u8],
    limits: Limits,
    callback: &mut impl FnMut(&str) -> Result<String>,
) -> Result<Option<Vec<u8>>> {
    let mut walker = Walker {
        xml,
        limits,
        callback,
        paragraph: None,
        fields: Vec::new(),
        edits: xml::Edits::new(original, limits),
    };
    walker.walk(ParsedXml::ROOT)?;
    walker.finish_fields()?;
    walker.edits.finish()
}

impl<'a, F: FnMut(&str) -> Result<String>> Walker<'a, F> {
    fn walk(&mut self, node: NodeId) -> Result<()> {
        let Some((namespace, local)) = expanded_name(self.xml, node) else {
            return Ok(());
        };
        if namespace == MC && local == "AlternateContent" {
            let selected = self.alternate(node)?;
            return self.children(selected);
        }
        if !WORD.contains(&namespace) {
            if matches!(
                namespace,
                "http://schemas.openxmlformats.org/officeDocument/2006/math"
                    | "http://purl.oclc.org/ooxml/officeDocument/math"
            ) && matches!(local, "oMath" | "oMathPara")
            {
                return self.segment(None, "\u{fffc}");
            }
            return self.children(node);
        }
        match local {
            // Historical revisions and property snapshots are not current text.
            "del" | "moveFrom" | "delText" | "delInstrText" | "instrText" => Ok(()),
            name if name.ends_with("Pr") || name.ends_with("PrChange") => Ok(()),
            "tr" if self.deleted_property(node, "trPr", "del") => Ok(()),
            "tc" if self.deleted_property(node, "tcPr", "cellDel") => Ok(()),
            "p" => self.paragraph(node),
            "t" => self.text(node),
            "fldChar" => self.field(node),
            "tab" | "ptab" => self.segment(None, "\t"),
            "br" | "cr" => self.segment(None, "\n"),
            "noBreakHyphen" => self.segment(None, "\u{2011}"),
            "softHyphen" => self.segment(None, "\u{00ad}"),
            "sym" | "footnoteReference" | "endnoteReference" | "footnoteRef" | "endnoteRef" => {
                self.segment(None, "\u{fffc}")
            }
            "drawing" | "pict" | "object" => {
                self.segment(None, "\u{fffc}")?;
                self.text_boxes(node)
            }
            "txbxContent" | "footnote" | "endnote" => self.separate_story(node),
            "altChunk" => Err(document(
                "altChunk imported content must be converted to ordinary Word paragraphs before diacritization",
            )),
            "ruby" => Err(document(
                "ruby annotations are unsupported; their base and annotation text cannot share paragraph context",
            )),
            "sdt" => {
                if self.xml.children(node).iter().any(|&child| {
                    is_word(self.xml, child, "sdtPr")
                        && self.xml.descendants(child).any(|property| {
                            is_word(self.xml, property, "dataBinding")
                                || is_word(self.xml, property, "dropDownList")
                                || is_word(self.xml, property, "comboBox")
                                || is_word(self.xml, property, "date")
                        })
                }) {
                    return Err(document(
                        "data-bound, date, and list content controls are unsupported; displayed text may be regenerated",
                    ));
                }
                self.children(node)
            }
            _ => self.children(node),
        }
    }

    fn children(&mut self, node: NodeId) -> Result<()> {
        for &child in self.xml.children(node) {
            self.walk(child)?;
        }
        Ok(())
    }

    fn paragraph(&mut self, node: NodeId) -> Result<()> {
        // Accepting a deleted paragraph mark would merge paragraphs. Refuse
        // instead of silently giving the callback a different current view.
        if self.xml.children(node).iter().any(|&property| {
            is_word(self.xml, property, "pPr")
                && self.xml.children(property).iter().any(|&run| {
                    is_word(self.xml, run, "rPr")
                        && self.xml.children(run).iter().any(|&revision| {
                            is_word(self.xml, revision, "del")
                                || is_word(self.xml, revision, "moveFrom")
                        })
                })
        }) {
            return Err(document(
                "tracked deletion of a paragraph mark is unsupported; accept or reject that revision first",
            ));
        }
        if self.paragraph.is_some() {
            return Err(document(
                "nested paragraphs outside a text box are unsupported",
            ));
        }
        self.paragraph = Some(Paragraph::default());
        self.children(node)?;
        let paragraph = self
            .paragraph
            .take()
            .ok_or_else(|| document("missing paragraph context"))?;
        paragraph.transform(
            self.xml,
            self.callback,
            self.limits.max_paragraph_bytes,
            &mut self.edits,
        )
    }

    fn in_instruction(&self) -> bool {
        self.fields.contains(&false)
    }

    fn text(&mut self, node: NodeId) -> Result<()> {
        if self.in_instruction() {
            return Ok(());
        }
        let paragraph = self
            .paragraph
            .as_mut()
            .ok_or_else(|| document("Word text outside a paragraph is unsupported"))?;
        let start = paragraph.segments.len();
        let children = self.xml.children(node);
        paragraph
            .text_elements
            .push((node, start..start + children.len()));
        for &child in children {
            let (text, span) = self
                .xml
                .payload(child)
                .ok_or_else(|| document("nested elements inside Word text are unsupported"))?;
            self.segment(Some(span), text)?;
        }
        Ok(())
    }

    fn segment(&mut self, span: Option<&'a xml::TextSpan>, text: &'a str) -> Result<()> {
        if self.in_instruction() {
            return Ok(());
        }
        if let Some(paragraph) = &mut self.paragraph {
            paragraph.bytes = paragraph
                .bytes
                .checked_add(text.len())
                .filter(|&bytes| bytes <= self.limits.max_paragraph_bytes)
                .ok_or_else(|| document("paragraph exceeds the text size limit"))?;
            paragraph.segments.push(Segment { span, text });
        }
        Ok(())
    }

    fn field(&mut self, node: NodeId) -> Result<()> {
        match word_attr(self.xml, node, "fldCharType") {
            Some("begin") => {
                if self.fields.len() >= self.limits.max_xml_depth {
                    return Err(document("complex fields exceed the nesting limit"));
                }
                self.fields.push(false);
            }
            Some("separate") => {
                let phase = self
                    .fields
                    .last_mut()
                    .filter(|phase| !**phase)
                    .ok_or_else(|| document("unmatched or repeated complex field separator"))?;
                *phase = true;
            }
            Some("end") => {
                self.fields
                    .pop()
                    .ok_or_else(|| document("unmatched complex field end"))?;
            }
            _ => return Err(document("missing or unknown complex field type")),
        }
        Ok(())
    }

    fn finish_fields(&self) -> Result<()> {
        if self.fields.is_empty() {
            Ok(())
        } else {
            Err(document("unclosed complex field"))
        }
    }

    fn separate_story(&mut self, node: NodeId) -> Result<()> {
        if self.in_instruction() {
            return Ok(());
        }
        let paragraph = self.paragraph.take();
        let fields = std::mem::take(&mut self.fields);
        self.children(node)?;
        self.finish_fields()?;
        self.fields = fields;
        self.paragraph = paragraph;
        Ok(())
    }

    fn text_boxes(&mut self, node: NodeId) -> Result<()> {
        for &child in self.xml.children(node) {
            if is_word(self.xml, child, "txbxContent") {
                self.separate_story(child)?;
            } else if is_element(self.xml, child, MC, "AlternateContent") {
                let selected = self.alternate(child)?;
                self.text_boxes(selected)?;
            } else {
                self.text_boxes(child)?;
            }
        }
        Ok(())
    }

    fn deleted_property(&self, node: NodeId, property: &str, revision: &str) -> bool {
        self.xml.children(node).iter().any(|&child| {
            is_word(self.xml, child, property)
                && self
                    .xml
                    .children(child)
                    .iter()
                    .any(|&item| is_word(self.xml, item, revision))
        })
    }

    fn alternate(&self, node: NodeId) -> Result<NodeId> {
        let mut has_choice = false;
        let mut selected = None;
        let mut fallback = None;
        for &child in self.xml.children(node) {
            if is_element(self.xml, child, MC, "Choice") {
                has_choice = true;
                if fallback.is_some() {
                    return Err(document("AlternateContent Choice follows its Fallback"));
                }
                let requires = self
                    .xml
                    .attr(child, "Requires")
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| document("AlternateContent Choice lacks Requires"))?;
                let mut understood = true;
                for prefix in requires.split_whitespace() {
                    let uri = self.xml.namespace_uri(child, Some(prefix)).ok_or_else(|| {
                        document("AlternateContent Requires uses an undeclared namespace")
                    })?;
                    understood &= supported_choice(uri);
                }
                if selected.is_none() && understood {
                    selected = Some(child);
                }
            } else if is_element(self.xml, child, MC, "Fallback") {
                if fallback.replace(child).is_some() {
                    return Err(document("multiple AlternateContent fallbacks"));
                }
            } else if self.xml.name(child).is_some()
                || self
                    .xml
                    .payload(child)
                    .is_some_and(|(text, _)| !text.trim_ascii().is_empty())
            {
                return Err(document("unexpected AlternateContent child"));
            }
        }
        if !has_choice {
            return Err(document("AlternateContent must have at least one Choice"));
        }
        selected
            .or(fallback)
            .ok_or_else(|| document("AlternateContent has no supported Choice or Fallback"))
    }
}

const XML_SPACE: [char; 4] = [' ', '\t', '\r', '\n'];

fn visible_bases(text: &str) -> impl Iterator<Item = char> + '_ {
    text.trim_matches(XML_SPACE)
        .chars()
        .filter(|&ch| !is_mark(ch))
}

impl Paragraph<'_> {
    fn transform(
        self,
        xml: &ParsedXml,
        callback: &mut impl FnMut(&str) -> Result<String>,
        limit: usize,
        edits: &mut xml::Edits<'_>,
    ) -> Result<()> {
        if !self
            .segments
            .iter()
            .any(|segment| segment.span.is_some() && !segment.text.is_empty())
        {
            return Ok(());
        }
        let original: String = self.segments.iter().map(|segment| segment.text).collect();
        let transformed = callback(&original)?;
        if transformed.len() > limit {
            return Err(document(
                "transformed paragraph exceeds the text size limit",
            ));
        }
        if transformed == original {
            return Ok(());
        }
        let mut bases = self
            .segments
            .iter()
            .enumerate()
            .flat_map(|(index, segment)| {
                segment
                    .text
                    .chars()
                    .filter(|&ch| !is_mark(ch))
                    .map(move |ch| (index, ch))
            });
        let mut outputs = vec![String::new(); self.segments.len()];
        let mut owner: Option<usize> = None;
        for ch in transformed.chars() {
            if is_mark(ch) {
                let index = owner.ok_or_else(|| {
                    document("transformed text has a mark without a preceding base character")
                })?;
                if self.segments[index].span.is_none() {
                    return Err(document(
                        "transformed text attaches a mark to a structural character",
                    ));
                }
                outputs[index].push(ch);
            } else {
                let (index, base) = bases.next().filter(|(_, base)| *base == ch).ok_or_else(
                    || {
                        document(
                            "transformation changed base characters, punctuation, or whitespace",
                        )
                    },
                )?;
                outputs[index].push(base);
                owner = Some(index);
            }
        }
        if bases.next().is_some() {
            return Err(document(
                "transformation removed base characters, punctuation, or whitespace",
            ));
        }
        // Word consumers can trim a whole w:t after its leading mark moves
        // into another run. Comments and CDATA are not trimming boundaries.
        for (node, range) in self.text_elements {
            let segments = &self.segments[range.clone()];
            if !segments.iter().any(|s| s.text.contains(XML_SPACE)) {
                continue;
            }
            let before: String = segments.iter().map(|s| s.text).collect();
            let after = outputs[range].concat();
            if !visible_bases(&before).eq(visible_bases(&after)) && !xml.preserves_space(node) {
                return Err(document(
                    "diacritic replacement would change visible whitespace in Word text",
                ));
            }
        }
        for (segment, output) in self.segments.into_iter().zip(outputs) {
            if let Some(span) = segment.span
                && segment.text != output
            {
                edits.replace(span, &output)?;
            }
        }
        Ok(())
    }
}

/// We can traverse Word text boxes in these drawing containers. Other
/// extensions use their fallback; inactive alternatives are never transformed.
fn supported_choice(namespace: &str) -> bool {
    xml::WORD.contains(&namespace)
        || matches!(
            namespace,
            "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
                | "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"
                | "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
                | "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing"
                | "urn:schemas-microsoft-com:vml"
        )
}
