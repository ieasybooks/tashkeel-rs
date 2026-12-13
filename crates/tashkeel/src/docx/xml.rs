//! Bounded XML parsing and byte-preserving text patches.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::{Limits, document, is_mark};
use crate::Result;

pub(super) const WORD: [&str; 2] = [
    "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    "http://purl.oclc.org/ooxml/wordprocessingml/main",
];
pub(super) const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
const MAX_NAMESPACE_DECLARATION_BYTES: usize = 1024;

pub(super) type NodeId = usize;

#[derive(Default)]
pub(super) struct ParsedXml {
    nodes: Vec<Node>,
    namespaces: HashMap<NodeId, HashMap<String, String>>,
}

// Keep only nodes used by traversal. Untouched bytes, including comments and
// processing instructions, stay in the original buffer between text spans.
struct Node {
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    content: Content,
}

enum Content {
    Element {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Text {
        value: String,
        span: TextSpan,
    },
}

pub(super) struct TextSpan {
    range: Range<usize>,
    cdata: bool,
}

// Bind every edit to its original XML payload. Replacements may arrive out
// of order because nested text boxes are processed before their paragraph.
pub(super) struct Edits<'a> {
    original: &'a [u8],
    patches: Vec<(Range<usize>, String)>,
    remaining: usize,
}

impl<'a> Edits<'a> {
    pub(super) fn new(original: &'a [u8], limits: Limits) -> Self {
        Self {
            original,
            patches: Vec::new(),
            remaining: limits.max_xml_bytes.min(limits.max_part_bytes),
        }
    }

    pub(super) fn replace(&mut self, span: &TextSpan, text: &str) -> Result<()> {
        let replacement = preserve_base_spelling(self.original, span, text)?;
        // Even if all later text shrinks, these bytes must fit.
        self.remaining = self
            .remaining
            .checked_sub(replacement.len())
            .ok_or_else(|| document("edited text exceeds the XML part size limit"))?;
        self.patches.push((span.range.clone(), replacement));
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Option<Vec<u8>>> {
        if self.patches.is_empty() {
            return Ok(None);
        }
        // Count the unchanged ranges separately so a later deletion can
        // offset an earlier addition when the final part still fits.
        self.patches.sort_unstable_by_key(|(range, _)| range.start);
        let mut unchanged = self.original.len();
        let mut edited = 0;
        let mut previous_end = 0;
        for (range, raw) in &self.patches {
            if range.start < previous_end {
                return Err(document("overlapping XML edits"));
            }
            unchanged -= range.len();
            edited += raw.len();
            previous_end = range.end;
        }
        if unchanged > self.remaining {
            return Err(document("edited XML exceeds the XML size limit"));
        }
        let mut result = Vec::with_capacity(unchanged + edited);
        let mut position = 0;
        for (range, raw) in self.patches {
            result.extend_from_slice(&self.original[position..range.start]);
            result.extend_from_slice(raw.as_bytes());
            position = range.end;
        }
        result.extend_from_slice(&self.original[position..]);
        Ok(Some(result))
    }
}

impl ParsedXml {
    pub(super) const ROOT: NodeId = 0;

    fn push(&mut self, parent: Option<NodeId>, content: Content) -> NodeId {
        let id = self.nodes.len();
        if let Some(parent) = parent {
            self.nodes[parent].children.push(id);
        }
        self.nodes.push(Node {
            parent,
            children: Vec::new(),
            content,
        });
        id
    }

    fn push_text(&mut self, parent: Option<NodeId>, bytes: &[u8], span: TextSpan) -> Result<()> {
        if parent.is_none() {
            return Err(document("XML has character data outside its root element"));
        }
        let value = decode_span(bytes, &span)?;
        validate_characters(&value)?;
        self.push(parent, Content::Text { value, span });
        Ok(())
    }

    pub(super) fn children(&self, node: NodeId) -> &[NodeId] {
        &self.nodes[node].children
    }

    pub(super) fn descendants(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut pending = vec![node];
        std::iter::from_fn(move || {
            let next = pending.pop()?;
            pending.extend(self.children(next).iter().rev());
            Some(next)
        })
    }

    pub(super) fn payload(&self, node: NodeId) -> Option<(&str, &TextSpan)> {
        match &self.nodes[node].content {
            Content::Text { value, span } => Some((value, span)),
            Content::Element { .. } => None,
        }
    }

    pub(super) fn name(&self, node: NodeId) -> Option<&str> {
        match &self.nodes[node].content {
            Content::Element { name, .. } => Some(name),
            Content::Text { .. } => None,
        }
    }

    fn attrs(&self, node: NodeId) -> &[(String, String)] {
        match &self.nodes[node].content {
            Content::Element { attrs, .. } => attrs,
            Content::Text { .. } => &[],
        }
    }

    pub(super) fn attr(&self, node: NodeId, key: &str) -> Option<&str> {
        self.attrs(node)
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    pub(super) fn namespace_uri(&self, node: NodeId, prefix: Option<&str>) -> Option<&str> {
        let prefix = prefix.unwrap_or("");
        let mut ancestor = Some(node);
        while let Some(node) = ancestor {
            if let Some(uri) = self
                .namespaces
                .get(&node)
                .and_then(|scope| scope.get(prefix))
            {
                return Some(uri);
            }
            ancestor = self.nodes[node].parent;
        }
        None
    }

    pub(super) fn parse(bytes: &[u8], limits: Limits) -> Result<Self> {
        if bytes.len() > limits.max_xml_bytes {
            return Err(document("XML part exceeds the XML size limit"));
        }
        let utf8 = std::str::from_utf8(bytes)
            .map_err(|_| document("only UTF-8 DOCX XML parts are supported"))?;
        validate_characters(utf8)?;
        // Keep reader positions relative to the original bytes, including the BOM.
        let offset = if utf8.starts_with('\u{feff}') { 3 } else { 0 };
        let mut reader = Reader::from_reader(&bytes[offset..]);
        reader.config_mut().check_comments = true;
        let mut xml = Self::default();
        let mut open = Vec::new();
        let mut pending: Option<Range<usize>> = None;
        let position = |reader: &Reader<&[u8]>| {
            usize::try_from(reader.buffer_position())
                .map(|pos| pos + offset)
                .map_err(|_| document("XML position overflow"))
        };
        for _ in 0..limits.max_xml_events {
            let start = position(&reader)?;
            let event = reader
                .read_event()
                .map_err(|err| document(format!("invalid XML: {err}")))?;
            let end = position(&reader)?;
            let parent = open.last().copied();
            if !matches!(event, Event::Text(_) | Event::GeneralRef(_))
                && let Some(range) = pending.take()
            {
                if bytes[range.clone()].windows(3).any(|bytes| bytes == b"]]>") {
                    return Err(document("forbidden XML sequence ]]> in ordinary text"));
                }
                xml.push_text(
                    parent,
                    bytes,
                    TextSpan {
                        range,
                        cdata: false,
                    },
                )?;
            }
            match event {
                Event::Start(ref element) | Event::Empty(ref element) => {
                    if parent.is_none() && !xml.nodes.is_empty() {
                        return Err(document("XML has multiple root elements"));
                    }
                    if open.len() >= limits.max_xml_depth {
                        return Err(document("XML exceeds the nesting depth limit"));
                    }
                    let content = element_content(element, limits.max_xml_attributes_per_element)?;
                    let id = xml.push(parent, content);
                    if matches!(event, Event::Start(_)) {
                        open.push(id);
                    }
                }
                Event::End(_) => {
                    open.pop()
                        .ok_or_else(|| document("XML has an unmatched closing tag"))?;
                }
                Event::Text(_) | Event::GeneralRef(_) => {
                    if parent.is_none() {
                        if !bytes[start..end].iter().all(u8::is_ascii_whitespace) {
                            return Err(document("XML has text outside its root element"));
                        }
                    } else if start != end {
                        pending.get_or_insert(start..end).end = end;
                    }
                }
                Event::CData(_) => xml.push_text(
                    parent,
                    bytes,
                    TextSpan {
                        range: start + 9..end - 3,
                        cdata: true,
                    },
                )?,
                Event::Decl(decl) if start == offset => validate_declaration(&decl)?,
                Event::Decl(_) => return Err(document("XML declaration is misplaced")),
                Event::DocType(_) => {
                    return Err(document("DTD declarations are forbidden in DOCX XML"));
                }
                Event::Eof => {
                    if !open.is_empty() || xml.nodes.is_empty() {
                        return Err(document("XML has an unclosed or missing root element"));
                    }
                    xml.namespaces = namespace_index(&xml);
                    for id in 0..xml.nodes.len() {
                        validate_namespaces(&xml, id)?;
                    }
                    return Ok(xml);
                }
                Event::PI(pi) => {
                    let target = std::str::from_utf8(pi.target())
                        .map_err(|_| document("invalid XML processing instruction"))?;
                    if target.eq_ignore_ascii_case("xml") || !valid_ncname(target) {
                        return Err(document("invalid XML processing instruction target"));
                    }
                }
                Event::Comment(_) => {}
            }
        }
        Err(document("XML exceeds the event count limit"))
    }
}

fn element_content(element: &quick_xml::events::BytesStart<'_>, limit: usize) -> Result<Content> {
    let utf8 = |raw: &[u8]| {
        std::str::from_utf8(raw)
            .map(str::to_owned)
            .map_err(|_| document("invalid XML name"))
    };
    let mut attrs = Vec::new();
    let mut names = HashSet::new();
    for (index, attribute) in element.attributes().with_checks(false).enumerate() {
        if index >= limit {
            return Err(document("XML element exceeds the attribute count limit"));
        }
        let attribute =
            attribute.map_err(|err| document(format!("invalid XML attribute: {err}")))?;
        if attribute.value.contains(&b'<') {
            return Err(document("literal < in XML attribute"));
        }
        let name = attribute.key.0;
        // Bound inherited namespace values before expanded-name hashing.
        if (name == b"xmlns" || name.starts_with(b"xmlns:"))
            && attribute.value.len() > MAX_NAMESPACE_DECLARATION_BYTES
        {
            return Err(document(
                "XML namespace declaration exceeds the 1024-byte limit",
            ));
        }
        if !names.insert(name) {
            return Err(document("duplicate XML attribute"));
        }
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|err| document(format!("invalid XML attribute value: {err}")))?;
        attrs.push((utf8(name)?, value.into_owned()));
    }
    Ok(Content::Element {
        name: utf8(element.name().as_ref())?,
        attrs,
    })
}

fn validate_declaration(decl: &quick_xml::events::BytesDecl<'_>) -> Result<()> {
    use quick_xml::events::attributes::Attributes;

    // The declaration has a fixed order. Looking up individual attributes
    // would miss duplicates, unknown fields and malformed trailing values.
    let raw = std::str::from_utf8(decl).map_err(|_| document("invalid XML declaration"))?;
    let mut attrs = Attributes::new(raw, "xml".len());
    let mut next = || {
        attrs
            .next()
            .transpose()
            .map_err(|err| document(err.to_string()))
    };
    let version = next()?.ok_or_else(|| document("missing XML version"))?;
    if version.key.0 != b"version" || version.value.as_ref() != b"1.0" {
        return Err(document("only XML version 1.0 is supported"));
    }
    let mut field = next()?;
    if let Some(encoding) = &field
        && encoding.key.0 == b"encoding"
    {
        if !encoding.value.eq_ignore_ascii_case(b"utf-8") {
            return Err(document("only UTF-8 DOCX XML parts are supported"));
        }
        field = next()?;
    }
    if let Some(standalone) = field
        && (standalone.key.0 != b"standalone"
            || !matches!(standalone.value.as_ref(), b"yes" | b"no")
            || next()?.is_some())
    {
        return Err(document("invalid XML declaration"));
    }
    Ok(())
}

fn decode_span(bytes: &[u8], span: &TextSpan) -> Result<String> {
    let raw = std::str::from_utf8(&bytes[span.range.clone()])
        .map_err(|_| document("invalid UTF-8 XML text"))?;
    if span.cdata {
        Ok(raw.to_owned())
    } else {
        quick_xml::escape::unescape(raw)
            .map(std::borrow::Cow::into_owned)
            .map_err(|err| document(format!("invalid XML entity: {err}")))
    }
}

/// Keep each non-mark scalar's original spelling, including entity references
/// and literal CR/LF. Re-escaping whole text nodes would change CR semantics.
fn preserve_base_spelling(bytes: &[u8], span: &TextSpan, text: &str) -> Result<String> {
    let mut raw = std::str::from_utf8(&bytes[span.range.clone()])
        .map_err(|_| document("invalid UTF-8 XML text"))?;
    let mut result = String::new();
    for ch in text.chars() {
        if is_mark(ch) {
            result.push(ch);
            continue;
        }
        loop {
            let (old, spelling) = next_atom(raw, span.cdata)?
                .ok_or_else(|| document("replacement changed XML base characters"))?;
            raw = &raw[spelling.len()..];
            if !is_mark(old) {
                if old != ch {
                    return Err(document("replacement changed XML base characters"));
                }
                result.push_str(spelling);
                break;
            }
        }
    }
    while let Some((ch, spelling)) = next_atom(raw, span.cdata)? {
        if !is_mark(ch) {
            return Err(document("replacement removed XML base characters"));
        }
        raw = &raw[spelling.len()..];
    }
    // Removing a mark between `]]` and `>` can terminate CDATA or create an
    // illegal ordinary text sequence. Refuse rather than change base spelling
    // or split the original CDATA structure to repair the result.
    if result.contains("]]>") {
        return Err(document(
            "diacritic replacement would create the forbidden XML sequence ]]>",
        ));
    }
    Ok(result)
}

fn next_atom(raw: &str, cdata: bool) -> Result<Option<(char, &str)>> {
    let Some(ch) = raw.chars().next() else {
        return Ok(None);
    };
    if ch != '&' || cdata {
        return Ok(Some((ch, &raw[..ch.len_utf8()])));
    }
    let end = raw
        .find(';')
        .ok_or_else(|| document("unterminated XML entity"))?
        + 1;
    let spelling = &raw[..end];
    let decoded = quick_xml::escape::unescape(spelling)
        .map_err(|err| document(format!("invalid XML entity: {err}")))?;
    let mut chars = decoded.chars();
    let ch = chars.next().ok_or_else(|| document("empty XML entity"))?;
    if chars.next().is_some() {
        return Err(document("unsupported XML entity"));
    }
    Ok(Some((ch, spelling)))
}

fn validate_characters(text: &str) -> Result<()> {
    if text.chars().any(|ch| {
        !matches!(ch, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
    }) {
        return Err(document("XML contains a forbidden character"));
    }
    Ok(())
}

fn namespace_index(tree: &ParsedXml) -> HashMap<NodeId, HashMap<String, String>> {
    let mut namespaces = HashMap::new();
    for node in 0..tree.nodes.len() {
        let declarations: HashMap<_, _> = tree
            .attrs(node)
            .iter()
            .filter_map(|(name, uri)| {
                let prefix = if name == "xmlns" {
                    ""
                } else {
                    name.strip_prefix("xmlns:")?
                };
                Some((prefix.to_owned(), uri.clone()))
            })
            .collect();
        if !declarations.is_empty() {
            namespaces.insert(node, declarations);
        }
    }
    namespaces
}

// XML 1.0, productions 4 and 4a, excluding the namespace separator.
// https://www.w3.org/TR/xml/#NT-NameStartChar
fn valid_ncname(name: &str) -> bool {
    fn start(c: char) -> bool {
        matches!(c, 'a'..='z' | 'A'..='Z' | '_'
            | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{2ff}'
            | '\u{370}'..='\u{37d}' | '\u{37f}'..='\u{1fff}' | '\u{200c}'..='\u{200d}'
            | '\u{2070}'..='\u{218f}' | '\u{2c00}'..='\u{2fef}' | '\u{3001}'..='\u{d7ff}'
            | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffd}' | '\u{10000}'..='\u{effff}')
    }
    let mut chars = name.chars();
    chars.next().is_some_and(start) && chars.all(|c| {
        start(c) || matches!(c, '-' | '.' | '0'..='9' | '\u{b7}' | '\u{300}'..='\u{36f}' | '\u{203f}'..='\u{2040}')
    })
}

fn validate_name(name: &str) -> Result<()> {
    let (prefix, local) = split_name(name);
    if !valid_ncname(local) || !prefix.is_none_or(valid_ncname) {
        return Err(document("invalid XML qualified name"));
    }
    Ok(())
}

fn validate_namespaces(xml: &ParsedXml, node: NodeId) -> Result<()> {
    let Some(name) = xml.name(node) else {
        return Ok(());
    };
    validate_name(name)?;
    resolve_name(xml, node, name, true)?;
    let mut names = HashSet::new();
    for (name, value) in xml.attrs(node) {
        validate_characters(value)?;
        validate_name(name)?;
        if name == "xmlns" || name.starts_with("xmlns:") {
            let prefix = name.strip_prefix("xmlns:");
            if prefix == Some("xmlns")
                || value == XMLNS
                || (prefix == Some("xml")) != (value == XML)
                || (prefix.is_some() && value.is_empty())
            {
                return Err(document("invalid XML namespace binding"));
            }
            continue;
        }
        let expanded = resolve_name(xml, node, name, false)?;
        if !names.insert(expanded) {
            return Err(document("XML has duplicate expanded attribute names"));
        }
    }
    Ok(())
}

fn resolve_name<'a>(
    xml: &'a ParsedXml,
    node: NodeId,
    name: &'a str,
    default: bool,
) -> Result<(&'a str, &'a str)> {
    let (prefix, local) = split_name(name);
    let namespace = match prefix {
        Some("xml") => XML,
        Some(prefix) => xml
            .namespace_uri(node, Some(prefix))
            .filter(|uri| !uri.is_empty())
            .ok_or_else(|| document(format!("undeclared XML namespace prefix: {prefix}")))?,
        None if default => xml.namespace_uri(node, None).unwrap_or(""),
        None => "",
    };
    Ok((namespace, local))
}

fn split_name(name: &str) -> (Option<&str>, &str) {
    name.split_once(':')
        .map_or((None, name), |(prefix, local)| (Some(prefix), local))
}

pub(super) fn expanded_name(xml: &ParsedXml, node: NodeId) -> Option<(&str, &str)> {
    let name = xml.name(node)?;
    resolve_name(xml, node, name, true).ok()
}

pub(super) fn is_element(xml: &ParsedXml, node: NodeId, namespace: &str, local: &str) -> bool {
    expanded_name(xml, node) == Some((namespace, local))
}

pub(super) fn is_word(xml: &ParsedXml, node: NodeId, local: &str) -> bool {
    expanded_name(xml, node)
        .is_some_and(|(namespace, name)| WORD.contains(&namespace) && name == local)
}

pub(super) fn word_attr<'a>(xml: &'a ParsedXml, node: NodeId, local: &str) -> Option<&'a str> {
    xml.attrs(node).iter().find_map(|(name, value)| {
        if split_name(name).1 != local {
            return None;
        }
        resolve_name(xml, node, name, false)
            .ok()
            .filter(|(namespace, name)| WORD.contains(namespace) && *name == local)
            .map(|_| value.as_str())
    })
}
