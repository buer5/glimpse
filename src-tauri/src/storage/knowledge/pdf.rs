//! Text of PDF files. Objects are found by scanning the file, so a damaged cross-reference table
//! does not matter; each page's content stream is then run for its text operators and the strings
//! decoded through the font's ToUnicode map or encoding. Scanned pages hold no text and come out
//! empty; encrypted files are refused.

use super::{decode_utf16, MAX_DOC_CHARS};
use encoding_rs::Encoding;
use flate2::read::{DeflateDecoder, ZlibDecoder};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::ops::Range;
use std::rc::Rc;

/// Streams are cut off here, so a small file cannot expand without limit.
const MAX_STREAM_BYTES: u64 = 64 * 1024 * 1024;
const MAX_NESTING: usize = 64;
const MAX_FORM_DEPTH: usize = 8;
/// Text this many ems after the end of the last piece is a new word, not kerning.
const WORD_GAP: f64 = 0.1;
/// The same where glyph widths are only guessed, so the end of the last piece is off.
const GUESSED_WORD_GAP: f64 = 0.2;

static NULL: Obj = Obj::Null;

pub fn extract(bytes: &[u8]) -> Result<String, String> {
    if !bytes[..bytes.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
        return Err("不是有效的 PDF 文件".to_string());
    }
    let doc = Doc::load(bytes);
    if doc.trailers.iter().any(|(_, trailer)| trailer.get("Encrypt").is_some()) {
        return Err("这个 PDF 设置了加密，读不了里面的文字".to_string());
    }
    let mut reader =
        Reader { doc: &doc, fonts: HashMap::new(), forms: HashSet::new(), out: Writer::default(), last: None };
    let mut text = String::new();
    for (page, resources) in doc.pages() {
        reader.forms.clear();
        reader.last = None;
        reader.run(&doc.contents(page), resources, IDENTITY, 0);
        let page_text = std::mem::take(&mut reader.out).text;
        let page_text = page_text.trim();
        if !page_text.is_empty() {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(page_text);
        }
        // UTF-8 takes at most four bytes a character, so past this the document is full.
        if text.len() >= MAX_DOC_CHARS * 4 {
            break;
        }
    }
    Ok(text)
}

#[derive(Clone, Debug, Default)]
enum Obj {
    #[default]
    Null,
    Num(f64),
    Str(Vec<u8>),
    Name(String),
    Array(Vec<Obj>),
    Dict(Dict),
    Ref(u32),
    /// The dictionary and where the stream's raw bytes are in the file.
    Stream(Dict, Range<usize>),
}

#[derive(Clone, Debug, Default)]
struct Dict(Vec<(String, Obj)>);

impl Dict {
    fn get(&self, key: &str) -> Option<&Obj> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn is(&self, key: &str, name: &str) -> bool {
        matches!(self.get(key), Some(Obj::Name(n)) if n == name)
    }
}

fn is_white(b: u8) -> bool {
    matches!(b, 0 | b'\t' | b'\n' | 0x0C | b'\r' | b' ')
}

fn is_delimiter(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

enum Tok<'a> {
    /// The number and whether it was written without a decimal point.
    Num(f64, bool),
    Str(Vec<u8>),
    Name(String),
    ArrayStart,
    ArrayEnd,
    DictStart,
    DictEnd,
    Word(&'a [u8]),
}

struct Lexer<'a> {
    data: &'a [u8],
    pos: usize,
    /// Whether `12 0 R` is a reference, as in the file body, or three operands, as in content.
    refs: bool,
}

impl<'a> Lexer<'a> {
    fn new(data: &'a [u8], pos: usize, refs: bool) -> Self {
        Lexer { data, pos, refs }
    }

    fn peek(&self, offset: usize) -> Option<u8> {
        self.data.get(self.pos + offset).copied()
    }

    fn next(&mut self) -> Option<Tok<'a>> {
        loop {
            self.skip_space();
            match self.peek(0)? {
                b'(' => return Some(Tok::Str(self.literal())),
                b'<' if self.peek(1) == Some(b'<') => {
                    self.pos += 2;
                    return Some(Tok::DictStart);
                }
                b'<' => return Some(Tok::Str(self.hex())),
                b'>' if self.peek(1) == Some(b'>') => {
                    self.pos += 2;
                    return Some(Tok::DictEnd);
                }
                b'[' => {
                    self.pos += 1;
                    return Some(Tok::ArrayStart);
                }
                b']' => {
                    self.pos += 1;
                    return Some(Tok::ArrayEnd);
                }
                b'/' => return Some(Tok::Name(self.name())),
                // Strays, as a truncated or damaged stream leaves them.
                b')' | b'>' | b'{' | b'}' => self.pos += 1,
                _ => return Some(self.word()),
            }
        }
    }

    fn skip_space(&mut self) {
        while let Some(b) = self.peek(0) {
            if is_white(b) {
                self.pos += 1;
            } else if b == b'%' {
                while self.peek(0).is_some_and(|b| b != b'\n' && b != b'\r') {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn word(&mut self) -> Tok<'a> {
        let start = self.pos;
        while self.peek(0).is_some_and(|b| !is_white(b) && !is_delimiter(b)) {
            self.pos += 1;
        }
        let word = &self.data[start..self.pos];
        let numeric = word.iter().any(u8::is_ascii_digit)
            && word.iter().all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'));
        if !numeric {
            return Tok::Word(word);
        }
        // Writers leave oddities such as `--5`; a wrong number only misplaces some text.
        let value = std::str::from_utf8(word).ok().and_then(|w| w.parse().ok()).unwrap_or(0.0);
        Tok::Num(value, !word.contains(&b'.'))
    }

    fn literal(&mut self) -> Vec<u8> {
        self.pos += 1;
        let mut out = Vec::new();
        let mut depth = 1;
        while let Some(b) = self.peek(0) {
            self.pos += 1;
            match b {
                b'\\' => self.escape(&mut out),
                b'(' => {
                    depth += 1;
                    out.push(b);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(b);
                }
                b'\r' => {
                    out.push(b'\n');
                    if self.peek(0) == Some(b'\n') {
                        self.pos += 1;
                    }
                }
                _ => out.push(b),
            }
        }
        out
    }

    fn escape(&mut self, out: &mut Vec<u8>) {
        let Some(b) = self.peek(0) else { return };
        self.pos += 1;
        match b {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'b' => out.push(0x08),
            b'f' => out.push(0x0C),
            b'0'..=b'7' => {
                let mut value = u32::from(b - b'0');
                for _ in 0..2 {
                    let Some(digit @ b'0'..=b'7') = self.peek(0) else { break };
                    value = value * 8 + u32::from(digit - b'0');
                    self.pos += 1;
                }
                out.push(value as u8);
            }
            // A backslash at a line end continues the string on the next line.
            b'\r' => {
                if self.peek(0) == Some(b'\n') {
                    self.pos += 1;
                }
            }
            b'\n' => {}
            _ => out.push(b),
        }
    }

    fn hex(&mut self) -> Vec<u8> {
        let body = &self.data[self.pos + 1..];
        let len = body.iter().position(|&b| b == b'>').unwrap_or(body.len());
        self.pos = (self.pos + len + 2).min(self.data.len());
        unhex(&body[..len])
    }

    fn name(&mut self) -> String {
        self.pos += 1;
        let mut out = Vec::new();
        while let Some(b) = self.peek(0).filter(|&b| !is_white(b) && !is_delimiter(b)) {
            self.pos += 1;
            let escaped = (b == b'#')
                .then(|| self.data.get(self.pos..self.pos + 2))
                .flatten()
                .filter(|pair| pair.iter().all(u8::is_ascii_hexdigit));
            match escaped {
                Some(pair) => {
                    out.extend(unhex(pair));
                    self.pos += 2;
                }
                None => out.push(b),
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

fn unhex(digits: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = digits.iter().filter_map(|&b| (b as char).to_digit(16)).map(|d| d as u8).collect();
    digits.chunks(2).map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0)).collect()
}

fn parse_obj(lex: &mut Lexer, depth: usize) -> Option<Obj> {
    let tok = lex.next()?;
    build(tok, lex, depth)
}

/// The object a token starts; `None` for a closing bracket or past the nesting limit.
fn build(tok: Tok, lex: &mut Lexer, depth: usize) -> Option<Obj> {
    if depth > MAX_NESTING {
        return None;
    }
    Some(match tok {
        Tok::Num(value, whole) => {
            if whole && lex.refs {
                let at = lex.pos;
                if matches!(lex.next(), Some(Tok::Num(_, true))) && matches!(lex.next(), Some(Tok::Word(b"R"))) {
                    return Some(Obj::Ref(value as u32));
                }
                lex.pos = at;
            }
            Obj::Num(value)
        }
        Tok::Str(bytes) => Obj::Str(bytes),
        Tok::Name(name) => Obj::Name(name),
        Tok::ArrayStart => {
            let mut items = Vec::new();
            while let Some(tok) = lex.next() {
                match tok {
                    Tok::ArrayEnd => break,
                    Tok::DictEnd => {}
                    tok => items.extend(build(tok, lex, depth + 1)),
                }
            }
            Obj::Array(items)
        }
        Tok::DictStart => {
            let mut entries = Vec::new();
            while let Some(tok) = lex.next() {
                let key = match tok {
                    Tok::DictEnd => break,
                    Tok::Name(key) => key,
                    _ => continue,
                };
                match lex.next() {
                    None | Some(Tok::DictEnd) => break,
                    Some(tok) => entries.push((key, build(tok, lex, depth + 1).unwrap_or_default())),
                }
            }
            Obj::Dict(Dict(entries))
        }
        Tok::ArrayEnd | Tok::DictEnd => return None,
        Tok::Word(_) => Obj::Null,
    })
}

fn find(data: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|i| from + i)
}

/// The digits before `end`, with whitespace in between, and where they start.
fn digits_before(data: &[u8], end: usize) -> Option<(u32, usize)> {
    let stop = data[..end].iter().rposition(|&b| !is_white(b))? + 1;
    if stop == end {
        return None;
    }
    let start = data[..stop].iter().rposition(|b| !b.is_ascii_digit()).map_or(0, |i| i + 1);
    let number = std::str::from_utf8(&data[start..stop]).ok()?.parse().ok()?;
    Some((number, start))
}

/// Number of the object whose `obj` keyword is at `at`, and where its header starts.
fn object_header(data: &[u8], at: usize) -> Option<(u32, usize)> {
    if data.get(at + 3).is_some_and(|&b| !is_white(b) && !is_delimiter(b)) {
        return None;
    }
    let (_, generation) = digits_before(data, at)?;
    let (number, start) = digits_before(data, generation)?;
    let bounded = start == 0 || is_white(data[start - 1]) || is_delimiter(data[start - 1]);
    bounded.then_some((number, start))
}

/// Raw bytes of the stream whose keyword ends at `from`. A direct length is trusted only when
/// `endstream` follows it; otherwise the keyword itself ends the data.
fn stream_range(data: &[u8], from: usize, dict: &Dict) -> Range<usize> {
    let mut start = from;
    while data.get(start) == Some(&b' ') {
        start += 1;
    }
    if data.get(start) == Some(&b'\r') {
        start += 1;
    }
    if data.get(start) == Some(&b'\n') {
        start += 1;
    }
    if let Some(Obj::Num(length)) = dict.get("Length") {
        let end = start.saturating_add(*length as usize);
        let tail = data.get(end..).map(|t| t.iter().position(|&b| !is_white(b)).map_or(&[][..], |i| &t[i..]));
        if tail.is_some_and(|t| t.starts_with(b"endstream")) {
            return start..end;
        }
    }
    let mut end = find(data, b"endstream", start).unwrap_or(data.len());
    if end > start && data[end - 1] == b'\n' {
        end -= 1;
    }
    if end > start && data[end - 1] == b'\r' {
        end -= 1;
    }
    start..end
}

struct Doc<'a> {
    data: &'a [u8],
    /// Objects by number, with the file position each was found at. Updates append new versions of
    /// an object, so the copy found last is the current one.
    objects: HashMap<u32, (usize, Obj)>,
    /// Trailer dictionaries in file order, including those of cross-reference streams.
    trailers: Vec<(usize, Dict)>,
}

impl<'a> Doc<'a> {
    fn load(data: &'a [u8]) -> Self {
        let mut doc = Doc { data, objects: HashMap::new(), trailers: Vec::new() };
        let mut pos = 0;
        while let Some(at) = find(data, b"obj", pos) {
            pos = at + 3;
            let Some((number, start)) = object_header(data, at) else { continue };
            let mut lex = Lexer::new(data, at + 3, true);
            let Some(obj) = parse_obj(&mut lex, 0) else { continue };
            pos = lex.pos;
            let obj = match obj {
                Obj::Dict(dict) if matches!(lex.next(), Some(Tok::Word(b"stream"))) => {
                    let range = stream_range(data, lex.pos, &dict);
                    pos = range.end;
                    if dict.is("Type", "XRef") {
                        doc.trailers.push((start, dict.clone()));
                    }
                    Obj::Stream(dict, range)
                }
                obj => obj,
            };
            doc.insert(number, start, obj);
        }
        pos = 0;
        while let Some(at) = find(data, b"trailer", pos) {
            let mut lex = Lexer::new(data, at + 7, true);
            if let Some(Obj::Dict(dict)) = parse_obj(&mut lex, 0) {
                doc.trailers.push((at, dict));
            }
            pos = lex.pos;
        }
        doc.trailers.sort_by_key(|(at, _)| *at);
        doc.unpack_object_streams();
        doc
    }

    fn insert(&mut self, number: u32, at: usize, obj: Obj) {
        if self.objects.get(&number).map_or(true, |(known, _)| *known <= at) {
            self.objects.insert(number, (at, obj));
        }
    }

    /// Object streams hold numbered objects compressed together; each counts as found where its
    /// stream was.
    fn unpack_object_streams(&mut self) {
        let streams: Vec<(usize, Dict, Range<usize>)> = self
            .objects
            .values()
            .filter_map(|(at, obj)| match obj {
                Obj::Stream(dict, range) if dict.is("Type", "ObjStm") => Some((*at, dict.clone(), range.clone())),
                _ => None,
            })
            .collect();
        for (at, dict, range) in streams {
            let Some(data) = self.decode(&dict, range) else { continue };
            let (Obj::Num(count), Obj::Num(first)) = (self.value(&dict, "N"), self.value(&dict, "First")) else {
                continue;
            };
            let (count, first) = (*count as usize, *first as usize);
            let mut header = Lexer::new(&data, 0, false);
            let mut index = Vec::new();
            while index.len() < count {
                let (Some(Tok::Num(number, true)), Some(Tok::Num(offset, true))) = (header.next(), header.next()) else {
                    break;
                };
                index.push((number as u32, first.saturating_add(offset as usize)));
            }
            for (number, offset) in index {
                if let Some(obj) = parse_obj(&mut Lexer::new(&data, offset, true), 0) {
                    self.insert(number, at, obj);
                }
            }
        }
    }

    fn resolve<'s>(&'s self, obj: &'s Obj) -> &'s Obj {
        let mut obj = obj;
        // A chain of references is at most a few long; a loop of them is damage.
        for _ in 0..16 {
            let Obj::Ref(number) = obj else { return obj };
            obj = self.objects.get(number).map_or(&NULL, |(_, obj)| obj);
        }
        &NULL
    }

    fn value<'s>(&'s self, dict: &'s Dict, key: &str) -> &'s Obj {
        dict.get(key).map_or(&NULL, |obj| self.resolve(obj))
    }

    fn dict<'s>(&'s self, obj: &'s Obj) -> Option<&'s Dict> {
        match self.resolve(obj) {
            Obj::Dict(dict) | Obj::Stream(dict, _) => Some(dict),
            _ => None,
        }
    }

    /// Decoded bytes of a stream; `None` when it uses a filter that never holds text.
    fn decode(&self, dict: &Dict, range: Range<usize>) -> Option<Vec<u8>> {
        let mut data = self.data.get(range)?.to_vec();
        let filters: Vec<&Obj> = match self.value(dict, "Filter") {
            Obj::Array(filters) => filters.iter().map(|f| self.resolve(f)).collect(),
            filter => vec![filter],
        };
        for filter in filters {
            data = match filter {
                Obj::Null => data,
                Obj::Name(name) => match name.as_str() {
                    "FlateDecode" | "Fl" => inflate(&data)?,
                    "ASCIIHexDecode" | "AHx" => unhex(data.split(|&b| b == b'>').next().unwrap_or_default()),
                    "ASCII85Decode" | "A85" => ascii85(&data),
                    _ => return None,
                },
                _ => return None,
            };
        }
        Some(data)
    }

    /// Pages in reading order, each with the resources it uses, which a page may inherit.
    fn pages(&self) -> Vec<(&Dict, Option<&Dict>)> {
        let mut pages = Vec::new();
        let root = self
            .trailers
            .iter()
            .rev()
            .find_map(|(_, trailer)| self.dict(trailer.get("Root")?))
            .or_else(|| self.latest("Catalog"));
        if let Some(tree) = root.and_then(|root| root.get("Pages")) {
            self.walk(tree, None, &mut pages, &mut HashSet::new(), 0);
        }
        if pages.is_empty() {
            let mut loose: Vec<(u32, &Dict)> = self
                .objects
                .iter()
                .filter_map(|(number, (_, obj))| match obj {
                    Obj::Dict(dict) if dict.is("Type", "Page") => Some((*number, dict)),
                    _ => None,
                })
                .collect();
            loose.sort_by_key(|(number, _)| *number);
            pages = loose.into_iter().map(|(_, page)| (page, self.dict(self.value(page, "Resources")))).collect();
        }
        pages
    }

    fn latest(&self, kind: &str) -> Option<&Dict> {
        self.objects
            .values()
            .filter_map(|(at, obj)| match obj {
                Obj::Dict(dict) if dict.is("Type", kind) => Some((at, dict)),
                _ => None,
            })
            .max_by_key(|(at, _)| **at)
            .map(|(_, dict)| dict)
    }

    fn walk<'s>(
        &'s self,
        node: &'s Obj,
        inherited: Option<&'s Dict>,
        pages: &mut Vec<(&'s Dict, Option<&'s Dict>)>,
        seen: &mut HashSet<u32>,
        depth: usize,
    ) {
        if depth > MAX_NESTING {
            return;
        }
        if let Obj::Ref(number) = node {
            if !seen.insert(*number) {
                return;
            }
        }
        let Some(dict) = self.dict(node) else { return };
        let resources = self.dict(self.value(dict, "Resources")).or(inherited);
        match self.value(dict, "Kids") {
            Obj::Array(kids) => {
                for kid in kids {
                    self.walk(kid, resources, pages, seen, depth + 1);
                }
            }
            _ => pages.push((dict, resources)),
        }
    }

    /// A page's content, whose streams read as one with whitespace between them.
    fn contents(&self, page: &Dict) -> Vec<u8> {
        let content = self.value(page, "Contents");
        let parts: Vec<&Obj> = match content {
            Obj::Array(parts) => parts.iter().map(|part| self.resolve(part)).collect(),
            part => vec![part],
        };
        let mut out = Vec::new();
        for part in parts {
            if let Obj::Stream(dict, range) = part {
                out.extend(self.decode(dict, range.clone()).unwrap_or_default());
                out.push(b'\n');
            }
        }
        out
    }
}

/// Damaged data keeps what came before the damage; some writers leave out the zlib header.
fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let zlib = ZlibDecoder::new(data).take(MAX_STREAM_BYTES).read_to_end(&mut out);
    if zlib.is_err() && out.is_empty() {
        DeflateDecoder::new(data).take(MAX_STREAM_BYTES).read_to_end(&mut out).ok()?;
    }
    Some(out)
}

fn ascii85(data: &[u8]) -> Vec<u8> {
    let bytes = |group: &[u32]| group.iter().fold(0u32, |v, d| v.wrapping_mul(85).wrapping_add(*d)).to_be_bytes();
    let mut out = Vec::new();
    let mut group = Vec::with_capacity(5);
    for &b in data {
        match b {
            b'~' => break,
            b'z' if group.is_empty() => out.extend([0; 4]),
            b'!'..=b'u' => group.push(u32::from(b - b'!')),
            _ => {}
        }
        if group.len() == 5 {
            out.extend(bytes(&group));
            group.clear();
        }
    }
    if group.len() > 1 {
        let kept = group.len() - 1;
        group.resize(5, 84);
        out.extend(&bytes(&group)[..kept]);
    }
    out
}

#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
enum Gap {
    #[default]
    None,
    Space,
    Line,
}

/// Joins shown strings with the widest gap seen since the last one. Chinese and Japanese need no
/// space where the layout moves between characters.
#[derive(Default)]
struct Writer {
    text: String,
    gap: Gap,
}

impl Writer {
    fn gap(&mut self, gap: Gap) {
        if gap > self.gap {
            self.gap = gap;
        }
    }

    fn push(&mut self, text: &str) {
        let Some(first) = text.chars().next() else { return };
        if let Some(last) = self.text.chars().next_back() {
            match self.gap {
                Gap::Line if last != '\n' => self.text.push('\n'),
                Gap::Space if !last.is_whitespace() && !first.is_whitespace() && !(is_cjk(last) && is_cjk(first)) => {
                    self.text.push(' ')
                }
                _ => {}
            }
        }
        self.gap = Gap::None;
        self.text.push_str(text);
    }
}

/// Affine transform `[a b c d e f]`, applied to row vectors as in the PDF specification.
type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` applied first, then `n`.
fn multiply(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn moved(tx: f64, ty: f64, m: &Matrix) -> Matrix {
    multiply(&[1.0, 0.0, 0.0, 1.0, tx, ty], m)
}

fn number(args: &[Obj], index: usize) -> f64 {
    match args.get(index) {
        Some(Obj::Num(value)) => *value,
        _ => 0.0,
    }
}

fn matrix(args: &[Obj]) -> Option<Matrix> {
    let first = args.len().checked_sub(6)?;
    let mut matrix = IDENTITY;
    for (i, value) in matrix.iter_mut().enumerate() {
        *value = number(args, first + i);
    }
    Some(matrix)
}

/// State that `q` saves and `Q` restores.
#[derive(Clone)]
struct Graphics {
    ctm: Matrix,
    font: Option<Rc<Font>>,
    size: f64,
    char_space: f64,
    word_space: f64,
    /// Horizontal scaling, 1 for normal width.
    stretch: f64,
    leading: f64,
}

/// The last piece of text shown, where it started and ended on the page, and how tall it is.
struct Placed {
    start: (f64, f64),
    end: (f64, f64),
    height: f64,
    text: String,
}

struct Reader<'d> {
    doc: &'d Doc<'d>,
    fonts: HashMap<u32, Rc<Font>>,
    /// Forms already drawn on this page.
    forms: HashSet<u32>,
    out: Writer,
    last: Option<Placed>,
}

impl<'d> Reader<'d> {
    /// Runs a content stream, writing the text it shows.
    fn run(&mut self, content: &[u8], resources: Option<&'d Dict>, ctm: Matrix, depth: usize) {
        let mut lex = Lexer::new(content, 0, false);
        let mut args: Vec<Obj> = Vec::new();
        let mut g =
            Graphics { ctm, font: None, size: 0.0, char_space: 0.0, word_space: 0.0, stretch: 1.0, leading: 0.0 };
        let mut saved: Vec<Graphics> = Vec::new();
        // The pen's matrix and that of the start of its line.
        let (mut pen, mut line) = (IDENTITY, IDENTITY);
        while let Some(tok) = lex.next() {
            let Tok::Word(operator) = tok else {
                if args.len() < 4096 {
                    args.extend(build(tok, &mut lex, 0));
                }
                continue;
            };
            match operator {
                b"BT" => {
                    pen = IDENTITY;
                    line = IDENTITY;
                }
                b"Tf" => {
                    if let Some(Obj::Name(name)) = args.first() {
                        g.font = self.font(resources, name);
                    }
                    g.size = number(&args, 1);
                }
                b"Tc" => g.char_space = number(&args, 0),
                b"Tw" => g.word_space = number(&args, 0),
                b"Tz" => g.stretch = number(&args, 0) / 100.0,
                b"TL" => g.leading = number(&args, 0),
                b"Td" | b"TD" => {
                    if operator == b"TD" {
                        g.leading = -number(&args, 1);
                    }
                    line = moved(number(&args, 0), number(&args, 1), &line);
                    pen = line;
                }
                b"Tm" => {
                    if let Some(placed) = matrix(&args) {
                        line = placed;
                        pen = placed;
                    }
                }
                b"T*" => self.next_line(&g, &mut line, &mut pen),
                b"Tj" => self.show(&g, &mut pen, args.last()),
                b"'" | b"\"" => {
                    if operator == b"\"" {
                        g.word_space = number(&args, 0);
                        g.char_space = number(&args, 1);
                    }
                    self.next_line(&g, &mut line, &mut pen);
                    self.show(&g, &mut pen, args.last());
                }
                b"TJ" => {
                    if let Some(Obj::Array(items)) = args.last() {
                        for item in items {
                            match item {
                                Obj::Num(back) => pen = moved(-back / 1000.0 * g.size * g.stretch, 0.0, &pen),
                                item => self.show(&g, &mut pen, Some(item)),
                            }
                        }
                    }
                }
                b"cm" => {
                    if let Some(m) = matrix(&args) {
                        g.ctm = multiply(&m, &g.ctm);
                    }
                }
                b"q" => {
                    if saved.len() < 256 {
                        saved.push(g.clone());
                    }
                }
                b"Q" => {
                    if let Some(state) = saved.pop() {
                        g = state;
                    }
                }
                b"Do" => {
                    if let Some(Obj::Name(name)) = args.first() {
                        self.draw(resources, name, &g.ctm, depth);
                    }
                }
                b"BI" => skip_inline_image(&mut lex),
                _ => {}
            }
            args.clear();
        }
    }

    fn next_line(&mut self, g: &Graphics, line: &mut Matrix, pen: &mut Matrix) {
        *line = moved(0.0, -g.leading, line);
        *pen = *line;
        self.out.gap(Gap::Line);
    }

    /// Shows a string at the pen and moves the pen past it. The gap to the last piece of text
    /// comes from where both sit on the page, whatever operators put them there.
    fn show(&mut self, g: &Graphics, pen: &mut Matrix, arg: Option<&Obj>) {
        let Some(Obj::Str(bytes)) = arg else { return };
        let (shown, word_gap) = match &g.font {
            Some(font) => (font.read(bytes), if font.guessed { GUESSED_WORD_GAP } else { WORD_GAP }),
            None => (Font::plain(bytes), GUESSED_WORD_GAP),
        };
        let spacing = shown.codes as f64 * g.char_space + shown.spaces as f64 * g.word_space;
        let advance = (shown.width / 1000.0 * g.size + spacing) * g.stretch;
        let at = multiply(pen, &g.ctm);
        *pen = moved(advance, 0.0, pen);
        let after = multiply(pen, &g.ctm);

        let start = (at[4], at[5]);
        let along_line = at[0].hypot(at[1]);
        let em = (g.size * g.stretch * along_line).abs().max(0.5);
        let height = (g.size * at[2].hypot(at[3])).abs().max(0.5);
        if let Some(last) = &self.last {
            // Fake bold draws the same string again, a hair to the side.
            let offset = (start.0 - last.start.0).hypot(start.1 - last.start.1);
            if offset < 0.1 * em && last.text == shown.text && !shown.text.trim().is_empty() {
                return;
            }
            let (dx, dy) = (start.0 - last.end.0, start.1 - last.end.1);
            let (ux, uy) = if along_line > 0.0 { (at[0] / along_line, at[1] / along_line) } else { (1.0, 0.0) };
            let along = dx * ux + dy * uy;
            let across = (dy * ux - dx * uy).abs();
            if across > 0.5 * height.max(last.height) || along < -em {
                self.out.gap(Gap::Line);
            } else if along > word_gap * em {
                self.out.gap(Gap::Space);
            }
        }
        self.out.push(&shown.text);
        self.last = Some(Placed { start, end: (after[4], after[5]), height, text: shown.text });
    }

    fn font(&mut self, resources: Option<&'d Dict>, name: &str) -> Option<Rc<Font>> {
        let entry = self.doc.dict(resources?.get("Font")?)?.get(name)?;
        let number = match entry {
            Obj::Ref(number) => Some(*number),
            _ => None,
        };
        if let Some(font) = number.and_then(|n| self.fonts.get(&n)) {
            return Some(font.clone());
        }
        let font = Rc::new(Font::load(self.doc, self.doc.dict(entry)?));
        if let Some(number) = number {
            self.fonts.insert(number, font.clone());
        }
        Some(font)
    }

    /// Draws a form: content of its own, such as a page merged in from another file. One drawn many
    /// times on a page is read once.
    fn draw(&mut self, resources: Option<&'d Dict>, name: &str, ctm: &Matrix, depth: usize) {
        if depth >= MAX_FORM_DEPTH {
            return;
        }
        let doc = self.doc;
        let Some(entry) = resources.and_then(|r| doc.dict(r.get("XObject")?)).and_then(|forms| forms.get(name)) else {
            return;
        };
        if let Obj::Ref(number) = entry {
            if !self.forms.insert(*number) {
                return;
            }
        }
        let Obj::Stream(dict, range) = doc.resolve(entry) else { return };
        if !dict.is("Subtype", "Form") {
            return;
        }
        let Some(content) = doc.decode(dict, range.clone()) else { return };
        let own = doc.dict(doc.value(dict, "Resources"));
        let placed = match doc.value(dict, "Matrix") {
            Obj::Array(items) => {
                let items: Vec<Obj> = items.iter().map(|item| doc.resolve(item).clone()).collect();
                matrix(&items).unwrap_or(IDENTITY)
            }
            _ => IDENTITY,
        };
        self.run(&content, own.or(resources), multiply(&placed, ctm), depth + 1);
    }
}

/// Skips an inline image: its dictionary up to `ID`, then raw data up to an `EI` on its own.
fn skip_inline_image(lex: &mut Lexer) {
    loop {
        match lex.next() {
            Some(Tok::Word(b"ID")) => break,
            None => return,
            _ => {}
        }
    }
    let data = lex.data;
    let mut at = lex.pos + 1;
    while at + 1 < data.len() {
        let alone = is_white(data[at - 1]) && data.get(at + 2).map_or(true, |&b| is_white(b) || is_delimiter(b));
        if alone && &data[at..at + 2] == b"EI" {
            lex.pos = at + 2;
            return;
        }
        at += 1;
    }
    lex.pos = data.len();
}

enum Target {
    /// UTF-16 of the range's first code; each code after it adds one to the last unit.
    First(Vec<u16>),
    Each(Vec<String>),
}

/// How a composite font's codes read without a ToUnicode map: its encoding is a standard one.
enum Charset {
    Utf16,
    Legacy(&'static Encoding),
}

impl Charset {
    fn codespace(&self) -> Vec<(usize, u32, u32)> {
        match self {
            Charset::Utf16 => vec![(2, 0, 0xFFFF)],
            // Half-width katakana take one byte, between the two-byte blocks.
            Charset::Legacy(charset) if *charset == encoding_rs::SHIFT_JIS => {
                vec![(1, 0, 0x80), (1, 0xA0, 0xDF), (2, 0x8140, 0x9FFC), (2, 0xE040, 0xFCFC)]
            }
            Charset::Legacy(_) => vec![(1, 0, 0x80), (2, 0x8140, 0xFEFE)],
        }
    }
}

/// A decoded string with the sum of its glyph widths in thousandths of an em, and how many codes
/// and one-byte spaces it has, which letter and word spacing add to.
#[derive(Default)]
struct Shown {
    text: String,
    width: f64,
    codes: usize,
    spaces: usize,
}

impl Shown {
    fn add(&mut self, width: f64, space: bool) {
        self.width += width;
        self.codes += 1;
        self.spaces += usize::from(space);
    }
}

#[derive(Default)]
struct Font {
    /// Codes are read from a composite font's codespace, or one byte each.
    composite: bool,
    /// Byte length, first and last code of each codespace range.
    codespace: Vec<(usize, u32, u32)>,
    chars: HashMap<u32, String>,
    ranges: Vec<(u32, u32, Target)>,
    charset: Option<Charset>,
    /// Text and width of each byte of a simple font, by its encoding.
    bytes: Vec<(String, f64)>,
    /// The font lists no widths of its own.
    guessed: bool,
    /// Glyph widths of a composite font by code, for encodings that use the glyph number as code.
    widths: HashMap<u32, f64>,
    width_ranges: Vec<(u32, u32, f64)>,
    default_width: f64,
}

impl Font {
    fn load(doc: &Doc, dict: &Dict) -> Self {
        let mut font = Font { composite: dict.is("Subtype", "Type0"), ..Font::default() };
        if let Obj::Stream(map, range) = doc.value(dict, "ToUnicode") {
            font.read_map(&doc.decode(map, range.clone()).unwrap_or_default());
        }
        let encoding = doc.value(dict, "Encoding");
        if !font.composite {
            font.bytes = simple_codes(doc, dict, encoding);
            font.guessed = !matches!(doc.value(dict, "Widths"), Obj::Array(_));
            return font;
        }
        font.default_width = 1000.0;
        match encoding {
            Obj::Name(name) if !name.starts_with("Identity") => {
                font.charset = standard_charset(name);
                if font.codespace.is_empty() {
                    font.codespace = font.charset.as_ref().map(Charset::codespace).unwrap_or_default();
                }
            }
            encoding => {
                font.codespace = match encoding {
                    Obj::Stream(map, range) => {
                        let mut own = Font::default();
                        own.read_map(&doc.decode(map, range.clone()).unwrap_or_default());
                        own.codespace
                    }
                    _ => Vec::new(),
                };
                if font.codespace.is_empty() {
                    font.codespace.push((2, 0, 0xFFFF));
                }
                font.read_widths(doc, dict);
            }
        }
        font
    }

    /// Reads the glyph widths of a composite font's only descendant: `first [w …]` or `first last w`.
    fn read_widths(&mut self, doc: &Doc, dict: &Dict) {
        let Obj::Array(descendants) = doc.value(dict, "DescendantFonts") else { return };
        let Some(descendant) = descendants.first().and_then(|font| doc.dict(font)) else { return };
        if let Obj::Num(width) = doc.value(descendant, "DW") {
            self.default_width = *width;
        }
        let Obj::Array(items) = doc.value(descendant, "W") else { return };
        let mut items = items.iter().map(|item| doc.resolve(item));
        while let Some(Obj::Num(first)) = items.next() {
            let first = *first as u32;
            match items.next() {
                Some(Obj::Array(widths)) => {
                    for (i, width) in widths.iter().enumerate() {
                        if let Obj::Num(width) = doc.resolve(width) {
                            self.widths.insert(first.saturating_add(i as u32), *width);
                        }
                    }
                }
                Some(Obj::Num(last)) => {
                    if let Some(Obj::Num(width)) = items.next() {
                        self.width_ranges.push((first, *last as u32, *width));
                    }
                }
                _ => break,
            }
        }
    }

    /// Reads the code ranges and mappings of a CMap.
    fn read_map(&mut self, map: &[u8]) {
        let mut lex = Lexer::new(map, 0, false);
        let mut args: Vec<Obj> = Vec::new();
        while let Some(tok) = lex.next() {
            let Tok::Word(operator) = tok else {
                args.extend(build(tok, &mut lex, 0));
                continue;
            };
            match operator {
                b"endcodespacerange" => {
                    for pair in args.chunks_exact(2) {
                        if let (Obj::Str(first), Obj::Str(last)) = (&pair[0], &pair[1]) {
                            self.codespace.push((first.len(), code(first), code(last)));
                        }
                    }
                }
                b"endbfchar" => {
                    for pair in args.chunks_exact(2) {
                        if let (Obj::Str(from), Some(to)) = (&pair[0], mapped_text(&pair[1])) {
                            self.chars.insert(code(from), to);
                        }
                    }
                }
                b"endbfrange" => {
                    for triple in args.chunks_exact(3) {
                        let (Obj::Str(first), Obj::Str(last)) = (&triple[0], &triple[1]) else { continue };
                        let target = match &triple[2] {
                            Obj::Str(to) => Target::First(utf16_units(to)),
                            Obj::Array(to) => Target::Each(to.iter().map(|t| mapped_text(t).unwrap_or_default()).collect()),
                            _ => continue,
                        };
                        self.ranges.push((code(first), code(last), target));
                    }
                }
                _ => {}
            }
            args.clear();
        }
    }

    fn lookup(&self, code: u32) -> Option<String> {
        if let Some(text) = self.chars.get(&code) {
            return Some(text.clone());
        }
        let (first, _, target) = self.ranges.iter().find(|(first, last, _)| (*first..=*last).contains(&code))?;
        let offset = code - first;
        match target {
            Target::First(units) => {
                let mut units = units.clone();
                let last = units.last_mut()?;
                *last = last.wrapping_add(offset as u16);
                Some(String::from_utf16_lossy(&units))
            }
            Target::Each(texts) => texts.get(offset as usize).cloned(),
        }
    }

    fn read(&self, bytes: &[u8]) -> Shown {
        let mut shown = Shown::default();
        if !self.composite {
            for &b in bytes {
                let (text, width) = &self.bytes[usize::from(b)];
                match self.lookup(u32::from(b)) {
                    Some(mapped) => shown.text.push_str(&mapped),
                    None => shown.text.push_str(text),
                }
                shown.add(*width, b == b' ');
            }
            return shown;
        }
        let mapped = !self.chars.is_empty() || !self.ranges.is_empty();
        let mut rest = bytes;
        while !rest.is_empty() {
            let (head, tail) = rest.split_at(self.code_len(rest));
            if mapped {
                shown.text.extend(self.lookup(code(head)));
            }
            shown.add(self.width(head), head == b" ");
            rest = tail;
        }
        if !mapped {
            // Without a map, only a standard encoding says what the codes mean.
            shown.text = match self.charset {
                Some(Charset::Utf16) => decode_utf16(bytes, true),
                Some(Charset::Legacy(charset)) => charset.decode_without_bom_handling(bytes).0.into_owned(),
                None => String::new(),
            };
        }
        shown
    }

    /// A string shown without any font, as damaged files do.
    fn plain(bytes: &[u8]) -> Shown {
        let mut shown = Shown::default();
        shown.text = encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned();
        for &b in bytes {
            shown.add(helvetica_width(&char::from(b).to_string()), b == b' ');
        }
        shown
    }

    fn width(&self, head: &[u8]) -> f64 {
        if self.charset.is_some() {
            // The glyph tables of these encodings are not at hand: letters are half as wide as
            // Chinese characters.
            return if head.len() == 1 || code(head) < 0x80 { 500.0 } else { self.default_width };
        }
        let glyph = code(head);
        let range = || self.width_ranges.iter().find(|(first, last, _)| (*first..=*last).contains(&glyph));
        self.widths.get(&glyph).copied().or_else(|| range().map(|r| r.2)).unwrap_or(self.default_width)
    }

    fn code_len(&self, rest: &[u8]) -> usize {
        for len in 1..=rest.len().min(4) {
            let code = code(&rest[..len]);
            if self.codespace.iter().any(|&(size, first, last)| size == len && (first..=last).contains(&code)) {
                return len;
            }
        }
        let shortest = self.codespace.iter().map(|&(size, _, _)| size).min().unwrap_or(2);
        shortest.clamp(1, rest.len())
    }
}

fn code(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |code, &b| code << 8 | u32::from(b))
}

fn utf16_units(bytes: &[u8]) -> Vec<u16> {
    match bytes {
        [single] => vec![u16::from(*single)],
        bytes => bytes.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect(),
    }
}

fn mapped_text(obj: &Obj) -> Option<String> {
    match obj {
        Obj::Str(bytes) => Some(String::from_utf16_lossy(&utf16_units(bytes))),
        Obj::Name(name) => glyph_text(name),
        _ => None,
    }
}

/// Predefined encodings of Chinese, Japanese and Korean fonts that are not embedded.
fn standard_charset(name: &str) -> Option<Charset> {
    if name.contains("UCS2") || name.contains("UTF16") {
        return Some(Charset::Utf16);
    }
    let charset = if name.contains("UTF8") {
        encoding_rs::UTF_8
    } else if name.starts_with("GBK2K") {
        encoding_rs::GB18030
    } else if name.starts_with("GB") {
        encoding_rs::GBK
    } else if name.contains("B5") {
        encoding_rs::BIG5
    } else if name.contains("RKSJ") {
        encoding_rs::SHIFT_JIS
    } else if name.starts_with("KSC") {
        encoding_rs::EUC_KR
    } else {
        return None;
    };
    Some(Charset::Legacy(charset))
}

/// Text of each byte of a simple font: a standard encoding with the font's own differences.
fn simple_encoding(doc: &Doc, encoding: &Obj) -> Vec<String> {
    let (base, differences) = match encoding {
        Obj::Dict(dict) => (doc.value(dict, "BaseEncoding"), doc.value(dict, "Differences")),
        other => (other, &NULL),
    };
    let charset = match base {
        Obj::Name(name) if name == "MacRomanEncoding" => encoding_rs::MACINTOSH,
        _ => encoding_rs::WINDOWS_1252,
    };
    let mut codes: Vec<String> = (0..=u8::MAX)
        .map(|b| if b < 0x20 { String::new() } else { charset.decode_without_bom_handling(&[b]).0.into_owned() })
        .collect();
    if let Obj::Array(items) = differences {
        let mut code = 0;
        for item in items {
            match doc.resolve(item) {
                Obj::Num(value) => code = *value as usize,
                Obj::Name(name) => {
                    if let Some(slot) = codes.get_mut(code) {
                        *slot = glyph_text(name).unwrap_or_default();
                    }
                    code += 1;
                }
                _ => {}
            }
        }
    }
    codes
}

/// Text and width of each byte of a simple font. Only the standard fonts may leave widths out;
/// Helvetica's come close for them and for codes outside the list.
fn simple_codes(doc: &Doc, dict: &Dict, encoding: &Obj) -> Vec<(String, f64)> {
    let fixed = matches!(doc.value(dict, "BaseFont"), Obj::Name(name) if name.contains("Courier"));
    let guess = |text: &str| if fixed { 600.0 } else { helvetica_width(text) };
    let listed: &[Obj] = match doc.value(dict, "Widths") {
        Obj::Array(widths) => widths,
        _ => &[],
    };
    let first = match doc.value(dict, "FirstChar") {
        Obj::Num(first) => *first as usize,
        _ => 0,
    };
    // Type 3 glyphs have a space of their own in place of thousandths of an em.
    let unit = match doc.value(dict, "FontMatrix") {
        Obj::Array(matrix) if dict.is("Subtype", "Type3") => match matrix.first().map(|a| doc.resolve(a)) {
            Some(Obj::Num(a)) => a * 1000.0,
            _ => 1.0,
        },
        _ => 1.0,
    };
    let codes = simple_encoding(doc, encoding).into_iter().enumerate();
    codes
        .map(|(code, text)| {
            let width = code.checked_sub(first).and_then(|i| listed.get(i)).map(|w| doc.resolve(w));
            let width = match width {
                Some(Obj::Num(width)) => width * unit,
                _ => guess(&text),
            };
            (text, width)
        })
        .collect()
}

/// Widths of Helvetica's printable ASCII characters, from the space on.
const HELVETICA_WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833,
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556,
    556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334,
    260, 334, 584,
];

fn helvetica_width(text: &str) -> f64 {
    let index = text.chars().next().and_then(|c| (c as usize).checked_sub(0x20));
    index.and_then(|i| HELVETICA_WIDTHS.get(i)).map_or(556.0, |&w| f64::from(w))
}

/// Text of a glyph by its name: letters name themselves, `uni4E2D` spells out code units.
fn glyph_text(name: &str) -> Option<String> {
    // `a.sc` is a small capital form of `a`; `.notdef` is no character.
    let name = name.split('.').next().filter(|n| !n.is_empty())?;
    if name.len() == 1 && name.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(name.to_string());
    }
    if let Some(hex) = name.strip_prefix("uni").filter(|h| h.len() >= 4 && h.len() % 4 == 0) {
        if hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(String::from_utf16_lossy(&utf16_units(&unhex(hex.as_bytes()))));
        }
    }
    if let Some(hex) = name.strip_prefix('u').filter(|h| (4..=6).contains(&h.len())) {
        if let Some(c) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
            return Some(c.to_string());
        }
    }
    GLYPHS.iter().find(|(glyph, _)| *glyph == name).map(|(_, text)| text.to_string())
}

const GLYPHS: &[(&str, &str)] = &[
    ("space", " "), ("nbspace", " "), ("exclam", "!"), ("quotedbl", "\""), ("numbersign", "#"), ("dollar", "$"),
    ("percent", "%"), ("ampersand", "&"), ("quotesingle", "'"), ("quoteright", "’"), ("quoteleft", "‘"),
    ("parenleft", "("), ("parenright", ")"), ("asterisk", "*"), ("plus", "+"), ("comma", ","), ("hyphen", "-"),
    ("minus", "-"), ("period", "."), ("slash", "/"), ("zero", "0"), ("one", "1"), ("two", "2"), ("three", "3"),
    ("four", "4"), ("five", "5"), ("six", "6"), ("seven", "7"), ("eight", "8"), ("nine", "9"), ("colon", ":"),
    ("semicolon", ";"), ("less", "<"), ("equal", "="), ("greater", ">"), ("question", "?"), ("at", "@"),
    ("bracketleft", "["), ("backslash", "\\"), ("bracketright", "]"), ("asciicircum", "^"), ("underscore", "_"),
    ("grave", "`"), ("braceleft", "{"), ("bar", "|"), ("braceright", "}"), ("asciitilde", "~"),
    ("quotedblleft", "“"), ("quotedblright", "”"), ("endash", "–"), ("emdash", "—"), ("bullet", "•"),
    ("ellipsis", "…"), ("periodcentered", "·"), ("degree", "°"), ("section", "§"), ("copyright", "©"),
    ("registered", "®"), ("trademark", "™"), ("multiply", "×"), ("ff", "ff"), ("fi", "fi"), ("fl", "fl"),
    ("ffi", "ffi"), ("ffl", "ffl"),
];

/// Han, kana and fullwidth forms: scripts written without spaces between words.
fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x2E80..=0x2FDF
            | 0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3100..=0x312F
            | 0x31A0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFFEF
            | 0x20000..=0x3FFFF
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;

    fn pdf(objects: &[(u32, Vec<u8>)], trailer: &str) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        for (number, body) in objects {
            out.extend(format!("{number} 0 obj\n").bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        out.extend(format!("trailer\n<< {trailer} >>\n%%EOF\n").bytes());
        out
    }

    fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut out = format!("<< {dict} /Length {} >>\nstream\r\n", data.len()).into_bytes();
        out.extend(data);
        out.extend(b"\nendstream");
        out
    }

    fn deflated(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).unwrap();
        stream(&format!("{dict} /Filter /FlateDecode"), &encoder.finish().unwrap())
    }

    /// One page showing `content` with the fonts and other resources given.
    fn one_page(content: Vec<u8>, resources: &str, extra: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut objects = vec![
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>".to_vec()),
            (3, format!("<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << {resources} >> >>").into_bytes()),
            (4, content),
        ];
        objects.extend_from_slice(extra);
        pdf(&objects, "/Root 1 0 R")
    }

    const HELVETICA: &str = "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >>";

    fn shown(content: &str) -> String {
        extract(&one_page(deflated("", content.as_bytes()), HELVETICA, &[])).unwrap()
    }

    #[test]
    fn lines_and_words_follow_the_layout() {
        assert_eq!(shown("BT /F1 12 Tf 72 700 Td (First line) Tj 0 -14 Td (Second line) Tj ET"), "First line\nSecond line");
        assert_eq!(shown("BT /F1 12 Tf 72 700 Td (Hello) Tj ET BT /F1 12 Tf 140 700 Td (World) Tj ET"), "Hello World");
        // A superscript touches what it belongs to.
        assert_eq!(shown("BT /F1 12 Tf 1 0 0 1 72 700 Tm (x) Tj /F1 8 Tf 1 0 0 1 78 704 Tm (2) Tj ET"), "x2");
        assert_eq!(shown("BT /F1 12 Tf 72 700 Td [(Hel) 15 (lo) -250 (wor) -20 (ld)] TJ T* (Next) Tj ET"), "Hello world\nNext");
        assert_eq!(shown("BT /F1 10 Tf 14 TL (one) ' (two) ' 0 0 (three) \" ET"), "one\ntwo\nthree");
        assert_eq!(shown(r"BT /F1 12 Tf (a\(b\)c\101\\ \
d) Tj ET"), r"a(b)cA\ d");
    }

    #[test]
    fn gaps_come_from_where_text_ends() {
        // Word places the pieces of a word one by one, each where the last ended, with spaces shown.
        let pieces = "BT /F1 1 Tf 10 0 0 10 72 700 Tm (U) Tj 0.722 0 Td (ninstall) Tj ( ) Tj 3.4 0 Td (device) Tj ET";
        assert_eq!(shown(pieces), "Uninstall device");
        // A narrow space of 0.15 em still separates words when the font lists its widths.
        let narrow = "<< /Subtype /Type1 /FirstChar 32 /LastChar 126 /Widths [200 200 200 200 200 200 200 200 200 200 200 200                       200 200 200 200 200 200 200 200 200 200 200 200 200 200 200 200 200 200 200 200 200 500 500 500] >>";
        let words = deflated("", b"BT /F1 10 Tf 72 700 Td [(AB) -150 (CB) -80 (A)] TJ ET");
        let text = extract(&one_page(words, &format!("/Font << /F1 {narrow} >>"), &[])).unwrap();
        assert_eq!(text, "AB CBA");
        // Letter spacing is part of the line, not a gap after every letter.
        assert_eq!(shown("BT /F1 12 Tf 3 Tc 72 700 Td (WIDE) Tj 43.3 0 Td (R) Tj ET"), "WIDER");
        assert_eq!(shown("BT /F1 12 Tf 72 700 Td (Title) Tj ET BT /F1 12 Tf 72.3 700 Td (Title) Tj ET"), "Title");
        assert_eq!(shown("BT /F1 12 Tf 300 700 Td (Right) Tj ET BT /F1 12 Tf 72 700 Td (Left) Tj ET"), "Right\nLeft");
        let placed = "q 1 0 0 1 72 700 cm BT /F1 12 Tf (One) Tj ET Q q 1 0 0 1 72 686 cm BT /F1 12 Tf (Two) Tj ET Q";
        assert_eq!(shown(placed), "One\nTwo");
        // Up the page, as along a table's edge.
        assert_eq!(shown("BT /F1 12 Tf 0 1 -1 0 72 100 Tm (Up) Tj 25 0 Td (wards) Tj 0 -14 Td (next) Tj ET"), "Up wards\nnext");
    }

    #[test]
    fn inline_images_do_not_leak_into_text() {
        let mut content = b"BT /F1 12 Tf (before) Tj ET q BI /W 2 /H 1 /CS /G /BPC 8 ID ".to_vec();
        content.extend(b"\x12EI(Tj\xff\x00 EI Q BT /F1 12 Tf 0 -20 Td (after) Tj ET");
        let text = extract(&one_page(deflated("", &content), HELVETICA, &[])).unwrap();
        assert_eq!(text, "before\nafter");
    }

    #[test]
    fn composite_fonts_read_through_their_unicode_map() {
        let map = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap
            1 begincodespacerange <0000> <FFFF> endcodespacerange
            2 beginbfchar <0001> <4F60> <0002> <597D> endbfchar
            2 beginbfrange <0010> <0012> <4E00> <0020> <0021> [<0066006C> <D83DDE00>] endbfrange
            endcmap end end";
        let extra = [
            (5, b"<< /Type /Font /Subtype /Type0 /Encoding /Identity-H /DescendantFonts [6 0 R] /ToUnicode 7 0 R >>".to_vec()),
            (6, b"<< /Type /Font /Subtype /CIDFontType2 >>".to_vec()),
            (7, deflated("", map)),
        ];
        let content = b"BT /F1 12 Tf 72 700 Td <00010002> Tj 30 0 Td <0011> Tj 0 -14 Td [<0020> -400 <0021>] TJ ET";
        let text = extract(&one_page(stream("", content), "/Font << /F1 5 0 R >>", &extra)).unwrap();
        // No space between Chinese characters the layout places one by one; one around Latin text.
        assert_eq!(text, "你好丁\nfl 😀");
    }

    #[test]
    fn fonts_without_a_map_use_their_encoding() {
        let extra = [
            (5, b"<< /Type /Font /Subtype /TrueType /Encoding << /Differences [65 /quoteright /uni4E2D /T_h] >> >>".to_vec()),
            (6, b"<< /Type /Font /Subtype /Type0 /Encoding /GBK-EUC-H >>".to_vec()),
            (7, b"<< /Type /Font /Subtype /Type0 /Encoding /UniGB-UCS2-H >>".to_vec()),
            (8, b"<< /Type /Font /Subtype /Type0 /Encoding /Identity-H >>".to_vec()),
        ];
        let gbk = encoding_rs::GBK.encode("中文GBK").0;
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02X}")).collect::<String>();
        let ucs2: Vec<u8> = "统一码".encode_utf16().flat_map(u16::to_be_bytes).collect();
        let content = format!(
            "BT /F1 12 Tf (ABxC\\222) Tj 0 -14 Td /F2 12 Tf <{}> Tj 0 -14 Td /F3 12 Tf <{}> Tj /F4 12 Tf <0041> Tj ET",
            hex(&gbk),
            hex(&ucs2),
        );
        let fonts = "/Font << /F1 5 0 R /F2 6 0 R /F3 7 0 R /F4 8 0 R >>";
        let text = extract(&one_page(stream("", content.as_bytes()), fonts, &extra)).unwrap();
        assert_eq!(text, "’中x’\n中文GBK\n统一码");
    }

    #[test]
    fn objects_in_object_streams_and_forms_are_found() {
        let page = "<< /Type /Page /Contents [8 0 R] /Resources << /XObject << /Fm0 9 0 R >> /Font << /F1 6 0 R >> >> >>";
        let pages = "<< /Type /Pages /Kids [3 0 R] >>";
        let font = "<< /Type /Font /Subtype /Type1 >>";
        let packed = format!("2 0 3 {} 6 {} {pages} {page} {font}", pages.len() + 1, pages.len() + page.len() + 2);
        let first = packed.find(pages).unwrap();
        let objects = [
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (7, deflated(&format!("/Type /ObjStm /N 3 /First {first}"), packed.as_bytes())),
            (8, stream("", b"BT /F1 12 Tf (Page text) Tj ET q 1 0 0 1 0 0 cm /Fm0 Do Q /Fm0 Do")),
            (9, deflated("/Type /XObject /Subtype /Form", b"BT /F1 12 Tf 0 -20 Td (Form text) Tj ET")),
            // Cross-reference streams carry the trailer keys.
            (10, deflated("/Type /XRef /Root 1 0 R /W [1 2 1]", &[0; 8])),
        ];
        let mut file = pdf(&objects, "");
        // An appended update replaces the page's content.
        file.extend(b"8 0 obj\n");
        file.extend(stream("", b"BT /F1 12 Tf (Updated text) Tj ET /Fm0 Do"));
        file.extend(b"\nendobj\n");
        assert_eq!(extract(&file).unwrap(), "Updated text\nForm text");
    }

    #[test]
    fn wrong_lengths_and_lost_trees_still_give_text() {
        let content = b"BT /F1 12 Tf (Recovered) Tj ET";
        let mut body = b"<< /Length 3 >> stream\n".to_vec();
        body.extend(content);
        body.extend(b"\r\nendstream");
        let objects = [
            (3, b"<< /Type /Page /Contents 4 0 R /Resources << /Font << /F1 << /Subtype /Type1 >> >> >> >>".to_vec()),
            (4, body),
            (5, b"<< /Type /Page /Contents 6 0 R >>".to_vec()),
            (6, stream("/Filter [/ASCII85Decode /FlateDecode]", &ascii85_encode(content))),
        ];
        assert_eq!(extract(&pdf(&objects, "")).unwrap(), "Recovered\n\nRecovered");
    }

    /// Enough of an encoder to check the decoder: whole groups plus the padded last one.
    fn ascii85_encode(data: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).unwrap();
        let data = encoder.finish().unwrap();
        let mut out = Vec::new();
        for chunk in data.chunks(4) {
            let mut word = [0; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            let mut value = u32::from_be_bytes(word);
            let mut digits = [0; 5];
            for digit in digits.iter_mut().rev() {
                *digit = (value % 85) as u8 + b'!';
                value /= 85;
            }
            if chunk.len() == 4 && digits == [b'!'; 5] {
                out.push(b'z');
            } else {
                out.extend(&digits[..chunk.len() + 1]);
            }
        }
        out.extend(b"~>");
        out
    }

    #[test]
    fn encrypted_and_foreign_files_are_refused() {
        let file = pdf(&[(1, b"<< /Type /Catalog >>".to_vec())], "/Root 1 0 R /Encrypt 5 0 R");
        assert!(extract(&file).unwrap_err().contains("加密"));
        assert!(extract(b"<html>not a pdf</html>").unwrap_err().contains("不是有效的 PDF"));
        // A scan without text is a valid document with nothing to index.
        assert_eq!(extract(&one_page(stream("", b"q 612 0 0 792 0 0 cm /Im0 Do Q"), "", &[])).unwrap(), "");
    }
}
