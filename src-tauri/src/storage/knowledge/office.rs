//! Text of Office Open XML files: Word documents, PowerPoint slides with their notes, and Excel
//! sheets. Each is a zip archive of XML parts tied together by relationship files, read here with a
//! small zip reader and XML tokenizer.

use super::decode_entities;
use flate2::read::DeflateDecoder;
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Read;

/// Parts are cut off here, so a small file cannot expand without limit.
const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;
/// Start of the compound file Office wraps password-protected documents in.
const OLE_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

const LOCKED: &str = "文档设置了密码，读不了里面的文字";
const DAMAGED: &str = "文档已损坏，读不了里面的文字";

pub fn docx_text(bytes: &[u8]) -> Result<String, String> {
    let zip = Zip::open(bytes)?;
    let invalid = || "不是有效的 Word 文档".to_string();
    let body = zip.main_part()?.ok_or_else(invalid)?;
    let xml = zip.read(&body)?.ok_or_else(invalid)?;
    let mut out = paragraphs(&xml);
    for rel in zip.relationships(&body)? {
        if matches!(rel.kind.as_str(), "footnotes" | "endnotes") {
            if let Some(notes) = zip.read(&rel.target)? {
                push_block(&mut out, &paragraphs(&notes));
            }
        }
    }
    Ok(out)
}

pub fn pptx_text(bytes: &[u8]) -> Result<String, String> {
    let zip = Zip::open(bytes)?;
    let invalid = || "不是有效的 PowerPoint 演示文稿".to_string();
    let main = zip.main_part()?.ok_or_else(invalid)?;
    let xml = zip.read(&main)?.ok_or_else(invalid)?;
    let rels = zip.relationships(&main)?;
    let mut out = String::new();
    for token in Xml::new(&xml) {
        let Token::Open { name: "sldId", attrs, .. } = token else { continue };
        let Some(slide) = rel_id(attrs).and_then(|id| rels.iter().find(|r| r.id == id)) else { continue };
        let Some(body) = zip.read(&slide.target)? else { continue };
        push_block(&mut out, &paragraphs(&body));
        for rel in zip.relationships(&slide.target)? {
            if rel.kind == "notesSlide" {
                if let Some(notes) = zip.read(&rel.target)? {
                    push_block(&mut out, &paragraphs(&notes));
                }
            }
        }
    }
    Ok(out)
}

pub fn xlsx_text(bytes: &[u8]) -> Result<String, String> {
    let zip = Zip::open(bytes)?;
    let invalid = || "不是有效的 Excel 工作簿".to_string();
    let main = zip.main_part()?.ok_or_else(invalid)?;
    let xml = zip.read(&main)?.ok_or_else(invalid)?;
    let rels = zip.relationships(&main)?;
    let strings = match rels.iter().find(|r| r.kind == "sharedStrings") {
        Some(rel) => zip.read(&rel.target)?.map(|xml| shared_strings(&xml)).unwrap_or_default(),
        None => Vec::new(),
    };
    let mut out = String::new();
    for token in Xml::new(&xml) {
        let Token::Open { name: "sheet", attrs, .. } = token else { continue };
        let Some(sheet) = rel_id(attrs).and_then(|id| rels.iter().find(|r| r.id == id)) else { continue };
        let Some(body) = zip.read(&sheet.target)? else { continue };
        let rows = sheet_rows(&body, &strings);
        if !rows.is_empty() {
            let name = attr(attrs, "name").unwrap_or_default();
            push_block(&mut out, &format!("{name}\n{rows}"));
        }
    }
    Ok(out)
}

fn push_block(out: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(text);
}

/// Text runs of a Word or PowerPoint part, with line breaks between paragraphs and tabs between
/// table cells.
fn paragraphs(xml: &str) -> String {
    let mut out = String::new();
    let mut in_text = false;
    // Tab stops in paragraph settings are `tab` elements too; only those in a run are characters.
    let mut runs = 0usize;
    for token in Xml::new(xml) {
        match token {
            Token::Open { name: "t", empty: false, .. } => in_text = true,
            Token::Open { name: "r", empty: false, .. } => runs += 1,
            Token::Open { name: "tab", .. } if runs > 0 => out.push('\t'),
            Token::Open { name: "br" | "cr", .. } => out.push('\n'),
            Token::Open { .. } => {}
            Token::Close("t") => in_text = false,
            Token::Close("r") => runs = runs.saturating_sub(1),
            Token::Close("p") => out.push('\n'),
            Token::Close("tc") => out.push('\t'),
            Token::Close(_) => {}
            Token::Text(text) => {
                if in_text {
                    out.push_str(&text);
                }
            }
        }
    }
    out
}

/// Entries of the shared string table, without the phonetic guides of East Asian text.
fn shared_strings(xml: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut current = String::new();
    let (mut in_text, mut phonetic) = (false, false);
    for token in Xml::new(xml) {
        match token {
            Token::Open { name: "si", empty, .. } => {
                current.clear();
                if empty {
                    strings.push(String::new());
                }
            }
            Token::Open { name: "t", empty: false, .. } => in_text = true,
            Token::Open { name: "rPh", empty: false, .. } => phonetic = true,
            Token::Open { .. } => {}
            Token::Close("si") => strings.push(std::mem::take(&mut current)),
            Token::Close("t") => in_text = false,
            Token::Close("rPh") => phonetic = false,
            Token::Close(_) => {}
            Token::Text(text) => {
                if in_text && !phonetic {
                    current.push_str(&text);
                }
            }
        }
    }
    strings
}

/// Rows of a worksheet, cells separated by tabs. Booleans and errors say nothing worth finding.
fn sheet_rows(xml: &str, strings: &[String]) -> String {
    let mut out = String::new();
    let mut kind = String::new();
    let mut value = String::new();
    let mut reading = false;
    for token in Xml::new(xml) {
        match token {
            Token::Open { name: "c", attrs, .. } => {
                kind = attr(attrs, "t").unwrap_or_default();
                value.clear();
            }
            Token::Open { name: "v" | "t", empty: false, .. } => reading = true,
            Token::Open { .. } => {}
            Token::Close("v" | "t") => reading = false,
            Token::Close("c") => {
                let text = match kind.as_str() {
                    "s" => value.trim().parse().ok().and_then(|i: usize| strings.get(i)).map_or("", String::as_str),
                    "b" | "e" => "",
                    _ => value.as_str(),
                };
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !text.is_empty() {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\t');
                    }
                    out.push_str(&text);
                }
            }
            Token::Close("row") => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            Token::Close(_) => {}
            Token::Text(text) => {
                if reading {
                    value.push_str(&text);
                }
            }
        }
    }
    out
}

enum Token<'a> {
    /// `name` without its namespace prefix; `attrs` as written.
    Open { name: &'a str, attrs: &'a str, empty: bool },
    Close(&'a str),
    Text(Cow<'a, str>),
}

struct Xml<'a> {
    rest: &'a str,
}

impl<'a> Xml<'a> {
    fn new(xml: &'a str) -> Self {
        Xml { rest: xml }
    }
}

impl<'a> Iterator for Xml<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = self.rest;
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let (text, tail) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
                self.rest = tail;
                let text = if text.contains('&') { Cow::Owned(decode_entities(text)) } else { Cow::Borrowed(text) };
                return Some(Token::Text(text));
            }
            if let Some(after) = rest.strip_prefix("<!--") {
                self.rest = after.find("-->").map_or("", |end| &after[end + 3..]);
                continue;
            }
            if let Some(after) = rest.strip_prefix("<![CDATA[") {
                let (text, tail) = after.split_once("]]>").unwrap_or((after, ""));
                self.rest = tail;
                return Some(Token::Text(Cow::Borrowed(text)));
            }
            let end = tag_end(rest)?;
            let tag = &rest[1..end];
            self.rest = &rest[end + 1..];
            if tag.starts_with(['?', '!']) {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                return Some(Token::Close(local_name(name.trim())));
            }
            let empty = tag.ends_with('/');
            let tag = tag.trim_end_matches('/');
            let (name, attrs) = tag.split_at(tag.find(char::is_whitespace).unwrap_or(tag.len()));
            return Some(Token::Open { name: local_name(name), attrs, empty });
        }
    }
}

/// The `>` that ends a tag; quoted attribute values may hold one.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in tag.bytes().enumerate() {
        match quote {
            None if b == b'>' => return Some(i),
            None if b == b'"' || b == b'\'' => quote = Some(b),
            Some(q) if b == q => quote = None,
            _ => {}
        }
    }
    None
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Attribute name and value pairs, values decoded.
fn attributes(attrs: &str) -> Vec<(&str, String)> {
    let mut pairs = Vec::new();
    let mut rest = attrs;
    while let Some((name, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
        let Some((value, tail)) = after[1..].split_once(quote) else { break };
        pairs.push((name.trim(), decode_entities(value)));
        rest = tail;
    }
    pairs
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    attributes(attrs).into_iter().find(|(n, _)| *n == name).map(|(_, v)| v)
}

/// The relationship an element points to: its prefixed `id`, as in `r:id`; a plain `id` next to it
/// is something else.
fn rel_id(attrs: &str) -> Option<String> {
    attributes(attrs).into_iter().find(|(n, _)| n.contains(':') && local_name(n) == "id").map(|(_, v)| v)
}

struct Rel {
    id: String,
    /// Last segment of the relationship type, such as `notesSlide`.
    kind: String,
    /// Path of the target part in the archive.
    target: String,
}

struct Entry {
    method: usize,
    compressed: usize,
    offset: usize,
}

struct Zip<'a> {
    data: &'a [u8],
    entries: HashMap<String, Entry>,
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    let b = data.get(at..)?.get(..2)?;
    Some(u16::from_le_bytes([b[0], b[1]]) as usize)
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let b = data.get(at..)?.get(..4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

impl<'a> Zip<'a> {
    fn open(data: &'a [u8]) -> Result<Self, String> {
        if data.starts_with(&OLE_SIGNATURE) {
            return Err(LOCKED.to_string());
        }
        let invalid = || "不是有效的 Office 文档".to_string();
        // The directory's end record is 22 bytes, followed by a comment of up to 65535.
        let end = (data.len().saturating_sub(22 + 0xFFFF)..data.len().saturating_sub(21))
            .rev()
            .find(|&i| data[i..].starts_with(b"PK\x05\x06"))
            .ok_or_else(invalid)?;
        let count = u16_at(data, end + 10).ok_or_else(invalid)?;
        let mut at = u32_at(data, end + 16).ok_or_else(invalid)?;
        if count == 0xFFFF || at == 0xFFFF_FFFF {
            return Err("暂不支持 ZIP64 格式的文档".to_string());
        }
        let mut entries = HashMap::with_capacity(count);
        for _ in 0..count {
            if !data.get(at..).is_some_and(|d| d.starts_with(b"PK\x01\x02")) {
                return Err(DAMAGED.to_string());
            }
            let field = |offset: usize| u16_at(data, at + offset).ok_or(DAMAGED);
            let (flags, method) = (field(8)?, field(10)?);
            let (name_len, extra_len, comment_len) = (field(28)?, field(30)?, field(32)?);
            let compressed = u32_at(data, at + 20).ok_or(DAMAGED)?;
            let offset = u32_at(data, at + 42).ok_or(DAMAGED)?;
            let name = data.get(at + 46..).and_then(|d| d.get(..name_len)).ok_or(DAMAGED)?;
            if flags & 1 != 0 {
                return Err(LOCKED.to_string());
            }
            let name = String::from_utf8_lossy(name).replace('\\', "/");
            entries.insert(name.trim_start_matches('/').to_string(), Entry { method, compressed, offset });
            at += 46 + name_len + extra_len + comment_len;
        }
        Ok(Zip { data, entries })
    }

    fn read(&self, name: &str) -> Result<Option<String>, String> {
        let Some(entry) = self.entries.get(name) else { return Ok(None) };
        let local = self.data.get(entry.offset..).filter(|d| d.starts_with(b"PK\x03\x04")).ok_or(DAMAGED)?;
        let start = 30 + u16_at(local, 26).ok_or(DAMAGED)? + u16_at(local, 28).ok_or(DAMAGED)?;
        let raw = local.get(start..).and_then(|d| d.get(..entry.compressed)).ok_or(DAMAGED)?;
        let mut bytes = Vec::new();
        let read = match entry.method {
            0 => raw.take(MAX_PART_BYTES).read_to_end(&mut bytes),
            8 => DeflateDecoder::new(raw).take(MAX_PART_BYTES).read_to_end(&mut bytes),
            _ => return Err("文档使用了不支持的压缩方式".to_string()),
        };
        read.map_err(|_| DAMAGED.to_string())?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    /// The document itself, as the package's own relationships name it.
    fn main_part(&self) -> Result<Option<String>, String> {
        let rels = self.relationships("")?;
        Ok(rels.into_iter().find(|r| r.kind == "officeDocument").map(|r| r.target))
    }

    /// Relationships of a part, or of the whole package for an empty name.
    fn relationships(&self, part: &str) -> Result<Vec<Rel>, String> {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let path = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let Some(xml) = self.read(&path)? else { return Ok(Vec::new()) };
        let mut rels = Vec::new();
        for token in Xml::new(&xml) {
            let Token::Open { name: "Relationship", attrs, .. } = token else { continue };
            if attr(attrs, "TargetMode").as_deref() == Some("External") {
                continue;
            }
            let (Some(id), Some(target)) = (attr(attrs, "Id"), attr(attrs, "Target")) else { continue };
            let kind = attr(attrs, "Type").unwrap_or_default();
            let kind = kind.rsplit('/').next().unwrap_or_default().to_string();
            rels.push(Rel { id, kind, target: resolve_target(dir, &target) });
        }
        Ok(rels)
    }
}

/// Part path of a relationship target, which is relative to the folder of the part it belongs to.
fn resolve_target(dir: &str, target: &str) -> String {
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_string();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            segment => parts.push(segment),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;

    fn zip(entries: &[(&str, &str)], method: u16) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, body) in entries {
            let data = if method == 8 {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(body.as_bytes()).unwrap();
                encoder.finish().unwrap()
            } else {
                body.as_bytes().to_vec()
            };
            let offset = out.len() as u32;
            let header = |signature: &[u8], size: usize| {
                let mut h = signature.to_vec();
                h.extend(method.to_le_bytes());
                h.extend([0; 8]);
                h.extend((size as u32).to_le_bytes());
                h.extend((body.len() as u32).to_le_bytes());
                h.extend((name.len() as u16).to_le_bytes());
                h
            };
            // Sizes sit in the directory, as when the writer streams and adds a data descriptor.
            out.extend(header(b"PK\x03\x04\x14\x00\x08\x00", 0));
            out.extend(0u16.to_le_bytes());
            out.extend(name.bytes());
            out.extend(&data);
            directory.extend(header(b"PK\x01\x02\x14\x00\x14\x00\x08\x00", data.len()));
            directory.extend([0; 12]);
            directory.extend(offset.to_le_bytes());
            directory.extend(name.bytes());
        }
        let start = out.len() as u32;
        let count = entries.len() as u16;
        out.extend(&directory);
        out.extend(b"PK\x05\x06\x00\x00\x00\x00");
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend((directory.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    fn rels(items: &[(&str, &str, &str)]) -> String {
        let items: String = items
            .iter()
            .map(|(id, kind, target)| format!(r#"<Relationship Id="{id}" Type="{OFFICE}/{kind}" Target="{target}"/>"#))
            .collect();
        format!(r#"<?xml version="1.0"?><Relationships>{items}</Relationships>"#)
    }

    #[test]
    fn word_text_keeps_paragraphs_tabs_and_notes() {
        let document = r#"<?xml version="1.0"?><w:document><w:body>
            <w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr>
              <w:r><w:t>会议纪要</w:t></w:r></w:p>
            <w:p><w:r><w:t xml:space="preserve">预算 &amp; </w:t></w:r><w:r><w:t>排期</w:t><w:br/><w:t>第二行</w:t></w:r></w:p>
            <w:p><w:r><w:instrText>PAGEREF _Toc1</w:instrText></w:r><w:r><w:t>见</w:t><w:tab/><w:t>附录</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>负责人</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>小王</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        </w:body></w:document>"#;
        let footnotes = r#"<w:footnotes><w:footnote><w:p><w:r><w:t>脚注内容</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
        // Word on the web names the body document2.xml; only the relationships say so.
        let root = rels(&[("rId1", "officeDocument", "word/document2.xml")]);
        let parts = rels(&[("rId3", "footnotes", "footnotes.xml")]);
        for method in [0, 8] {
            let docx = zip(
                &[
                    ("_rels/.rels", &root),
                    ("word/document2.xml", document),
                    ("word/_rels/document2.xml.rels", &parts),
                    ("word/footnotes.xml", footnotes),
                ],
                method,
            );
            let text = docx_text(&docx).unwrap();
            assert!(text.contains("会议纪要\n预算 & 排期\n第二行\n见\t附录\n"), "{text:?}");
            assert!(text.contains("负责人") && text.contains("小王"));
            assert!(text.ends_with("脚注内容"), "{text:?}");
            assert!(!text.contains("PAGEREF"));
        }
    }

    #[test]
    fn slides_come_in_presentation_order_with_their_notes() {
        let presentation = r#"<p:presentation xmlns:r="r"><p:sldIdLst><p:sldId id="257" r:id="rId3"/><p:sldId id="256" r:id="rId2"/></p:sldIdLst></p:presentation>"#;
        let slide = |text: &str| format!(r#"<p:sld><p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sld>"#);
        let pptx = zip(
            &[
                ("_rels/.rels", &rels(&[("rId1", "officeDocument", "/ppt/presentation.xml")])),
                ("ppt/presentation.xml", presentation),
                (
                    "ppt/_rels/presentation.xml.rels",
                    &rels(&[("rId2", "slide", "slides/slide1.xml"), ("rId3", "slide", "slides/slide2.xml")]),
                ),
                ("ppt/slides/slide1.xml", &slide("最后一页")),
                ("ppt/slides/slide2.xml", &slide("封面")),
                (
                    "ppt/slides/_rels/slide2.xml.rels",
                    &rels(&[("rId1", "notesSlide", "../notesSlides/notesSlide1.xml")]),
                ),
                ("ppt/notesSlides/notesSlide1.xml", &slide("开场先讲背景")),
            ],
            8,
        );
        assert_eq!(pptx_text(&pptx).unwrap(), "封面\n\n开场先讲背景\n\n最后一页");
    }

    #[test]
    fn sheets_join_shared_inline_and_formula_text() {
        let workbook = r#"<workbook><sheets><sheet name="成本 &amp; 预算" sheetId="1" r:id="rId1"/><sheet name="空表" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
        let strings = r#"<sst><si><t>项目</t></si><si><r><t>服务</t></r><r><t>器</t></r><rPh sb="0" eb="1"><t>フ</t></rPh></si><si/></sst>"#;
        let sheet = r#"<worksheet><sheetData>
            <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>金额</t></is></c></row>
            <row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2"><f>1+1</f><v>1200.5</v></c><c r="C2" t="b"><v>1</v></c><c r="D2" t="str"><v>合计
第二行</v></c></row>
            <row r="3"><c r="A3" t="s"><v>2</v></c></row>
        </sheetData></worksheet>"#;
        let xlsx = zip(
            &[
                ("_rels/.rels", &rels(&[("rId1", "officeDocument", "xl/workbook.xml")])),
                ("xl/workbook.xml", workbook),
                (
                    "xl/_rels/workbook.xml.rels",
                    &rels(&[
                        ("rId1", "worksheet", "worksheets/sheet1.xml"),
                        ("rId2", "worksheet", "worksheets/sheet2.xml"),
                        ("rId3", "sharedStrings", "sharedStrings.xml"),
                    ]),
                ),
                ("xl/sharedStrings.xml", strings),
                ("xl/worksheets/sheet1.xml", sheet),
                ("xl/worksheets/sheet2.xml", "<worksheet><sheetData/></worksheet>"),
            ],
            8,
        );
        assert_eq!(xlsx_text(&xlsx).unwrap(), "成本 & 预算\n项目\t金额\n服务器\t1200.5\t合计 第二行");
    }

    #[test]
    fn unreadable_files_say_why() {
        assert!(docx_text(b"plain text").unwrap_err().contains("不是有效的"));
        let mut locked = OLE_SIGNATURE.to_vec();
        locked.extend([0; 600]);
        assert_eq!(docx_text(&locked).unwrap_err(), LOCKED);
        let root = rels(&[("rId1", "officeDocument", "word/document.xml")]);
        let empty = zip(&[("_rels/.rels", &root)], 0);
        assert_eq!(docx_text(&empty).unwrap_err(), "不是有效的 Word 文档");
        let mut encrypted = zip(&[("word/document.xml", "<w:t>secret</w:t>")], 0);
        let directory = encrypted.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        encrypted[directory + 8] |= 1;
        assert_eq!(docx_text(&encrypted).unwrap_err(), LOCKED);
        let mut zip64 = zip(&[("word/document.xml", "<w:t>x</w:t>")], 0);
        let end = zip64.len() - 22;
        zip64[end + 16..end + 20].copy_from_slice(&[0xFF; 4]);
        assert!(docx_text(&zip64).unwrap_err().contains("ZIP64"));
    }

    #[test]
    fn xml_tokens_survive_comments_cdata_and_quoted_brackets() {
        let xml = r#"<!-- <w:t>no</w:t> --><w:p a="x>y"><w:r><w:t><![CDATA[a < b]]></w:t></w:r></w:p>"#;
        assert_eq!(paragraphs(xml), "a < b\n");
        assert_eq!(resolve_target("ppt/slides", "../media/./x.xml"), "ppt/media/x.xml");
        assert_eq!(attr(r#" Id='a' Target="b &amp; c""#, "Target").as_deref(), Some("b & c"));
    }
}
