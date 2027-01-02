//! Bounded PDF text extraction (anti PDF bomb).
//!
//! `lopdf` and `pdf_extract` inflate streams without any limit, some of them while the file is
//! still loading. Everything they would inflate is therefore measured first, with a decoder that
//! stops at the limit, and only then handed over:
//! 1. cross-reference streams, which are read before anything else;
//! 2. object streams, through the filter `lopdf` calls right before it inflates them;
//! 3. page contents and the forms they draw, counted as often as they are used;
//! 4. every other compressed stream (fonts, character maps).

use crate::error::JsfsError;
use pdf_extract::content::Content;
use pdf_extract::{
    output_doc, Dictionary, Document, MediaBox, Object, ObjectId, OutputDev, OutputError,
    PlainTextOutput, Reader, Stream, Transform,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::time::{Duration, Instant};

const MIB: usize = 1024 * 1024;

/// Everything one PDF may inflate to, images excluded (the text reader never decodes those).
pub const MAX_PDF_DECOMPRESSED_BYTES: usize = 256 * MIB;
/// One page, one form or one object stream.
pub const MAX_PDF_CONTENT_BYTES: usize = 16 * MIB;
/// One embedded font or character map.
const MAX_PDF_RESOURCE_BYTES: usize = 64 * MIB;
/// One cross-reference stream: about a million objects.
const MAX_PDF_XREF_BYTES: usize = 8 * MIB;
const MAX_PDF_TEXT_BYTES: usize = 32 * MIB;
const MAX_XREF_SECTIONS: usize = 200;
const MAX_FORM_DEPTH: usize = 24;
const MAX_NESTING: usize = 2000;
/// `lopdf` rejects strings with more nested parentheses itself.
const MAX_STRING_NESTING: usize = 101;
const MAX_EXTRACT_TIME: Duration = Duration::from_secs(60);
/// The PDF parser is recursive; this leaves ample room for `MAX_NESTING` levels.
const PARSER_STACK_BYTES: usize = 64 * MIB;

fn unsafe_pdf(reason: &str) -> JsfsError {
    JsfsError::UnsafeDocument(format!(
        "Berkas PDF ditolak demi keamanan: {reason}. Coba simpan ulang PDF dari aplikasi asalnya atau unggah berkas .docx asli."
    ))
}

fn too_large() -> JsfsError {
    unsafe_pdf("hasil dekompresinya melebihi batas ukuran")
}

fn broken(err: impl std::fmt::Display) -> JsfsError {
    JsfsError::Document(format!("Gagal membaca PDF: {err}"))
}

/// Extract the text of a PDF. A file that would inflate, nest or run beyond the limits is
/// refused with `JsfsError::UnsafeDocument`.
pub fn extract_text(bytes: &[u8]) -> Result<String, JsfsError> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("jsfs-pdf".to_string())
            .stack_size(PARSER_STACK_BYTES)
            .spawn_scoped(scope, || {
                crate::error::catch_handled(|| extract_text_inner(bytes))
            })
            .map_err(JsfsError::Io)?
            .join()
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                Err(JsfsError::Document(
                    "Berkas .pdf rusak atau tidak dapat diproses (parser berhenti tak terduga)."
                        .to_string(),
                ))
            })
    })
}

fn extract_text_inner(bytes: &[u8]) -> Result<String, JsfsError> {
    check_objects_after(bytes, b"obj")?;
    check_objects_after(bytes, b"trailer")?;
    check_xref_sections(bytes)?;

    LOADING.with_borrow_mut(|l| *l = Loading::default());
    let loaded = Reader {
        buffer: bytes,
        document: Document::new(),
    }
    .read(Some(check_object_stream));
    let loading = LOADING.take();
    if let Some(refused) = loading.refused {
        return Err(refused);
    }
    let mut doc = loaded.map_err(broken)?;
    if doc.is_encrypted() {
        doc.decrypt("").map_err(broken)?;
    }

    let deadline = Instant::now() + MAX_EXTRACT_TIME;
    check_document(&doc, loading.budget, deadline)?;

    let mut text = String::new();
    let mut output = BoundedOutput {
        inner: PlainTextOutput::new(&mut text),
        left: MAX_PDF_TEXT_BYTES,
        deadline,
        refused: false,
    };
    let result = output_doc(&doc, &mut output);
    if output.refused {
        return Err(unsafe_pdf("teksnya terlalu panjang untuk dibaca"));
    }
    result.map_err(broken)?;
    Ok(text.trim().to_string())
}

/// What is left of `MAX_PDF_DECOMPRESSED_BYTES`.
struct Budget(usize);

impl Default for Budget {
    fn default() -> Self {
        Self(MAX_PDF_DECOMPRESSED_BYTES)
    }
}

impl Budget {
    fn spend(&mut self, bytes: usize) -> Result<(), JsfsError> {
        // A floor per stream also bounds files that use millions of tiny ones.
        self.0 = self.0.checked_sub(bytes.max(256)).ok_or_else(too_large)?;
        Ok(())
    }
}

/// A buffer that fails instead of growing past its limit.
struct LimitedBuf {
    data: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl Write for LimitedBuf {
    fn write(&mut self, chunk: &[u8]) -> std::io::Result<usize> {
        if self.data.len() + chunk.len() > self.limit {
            self.exceeded = true;
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.data.extend_from_slice(chunk);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn is_image(stream: &Stream) -> bool {
    stream
        .dict
        .get(b"Subtype")
        .and_then(Object::as_name_str)
        .is_ok_and(|s| s == "Image")
}

/// Run the filters of `stream` like `lopdf` does, but stop once a step passes `limit`.
/// Returns what `lopdf` would work with; a damaged stream keeps its readable part.
fn decode_bounded(stream: &Stream, limit: usize) -> Result<Vec<u8>, JsfsError> {
    let raw = || {
        if stream.content.len() > limit {
            Err(too_large())
        } else {
            Ok(stream.content.clone())
        }
    };
    let Ok(filters) = stream.filters() else {
        return raw();
    };
    if is_image(stream) {
        return raw();
    }
    let params = stream
        .dict
        .get(b"DecodeParms")
        .and_then(Object::as_dict)
        .ok();
    check_row_size(params, limit)?;

    let mut input: Option<Vec<u8>> = None;
    for filter in &filters {
        let data = input.as_deref().unwrap_or(&stream.content);
        let mut out = LimitedBuf {
            data: Vec::new(),
            limit,
            exceeded: false,
        };
        match filter.as_str() {
            "FlateDecode" => {
                let _ = std::io::copy(&mut flate2::read::ZlibDecoder::new(data), &mut out);
            }
            "LZWDecode" => {
                let early = params
                    .and_then(|p| p.get(b"EarlyChange").ok())
                    .and_then(|p| p.as_i64().ok())
                    .is_none_or(|v| v != 0);
                let msb = weezl::BitOrder::Msb;
                let mut decoder = if early {
                    weezl::decode::Decoder::with_tiff_size_switch(msb, 8)
                } else {
                    weezl::decode::Decoder::new(msb, 8)
                };
                let _ = decoder.into_stream(&mut out).decode_all(data);
            }
            "ASCII85Decode" => {
                // Grows four times at most, so the original decoder is safe on a bounded input.
                let mut dict = Dictionary::new();
                dict.set("Filter", "ASCII85Decode");
                let decoded = Stream::new(dict, data.to_vec())
                    .decompressed_content()
                    .map_err(broken)?;
                let _ = out.write_all(&decoded);
            }
            // `lopdf` gives up here and the raw bytes are used.
            _ => return raw(),
        }
        if out.exceeded {
            return Err(too_large());
        }
        input = Some(out.data);
    }
    Ok(input.unwrap_or_default())
}

/// The predictor allocates one row up front, sized by numbers in the file.
fn check_row_size(params: Option<&Dictionary>, limit: usize) -> Result<(), JsfsError> {
    let Some(params) = params else { return Ok(()) };
    let mut row: i64 = 1;
    for key in ["Columns", "Colors", "BitsPerComponent"] {
        let value = params
            .get(key.as_bytes())
            .and_then(Object::as_i64)
            .unwrap_or(1)
            .max(1);
        row = row.saturating_mul(value);
    }
    if row > limit as i64 {
        return Err(too_large());
    }
    Ok(())
}

/// Walk over the PDF object at `pos` like the parser would and return where it ends. Deeply nested
/// arrays or dictionaries would overflow the stack of the recursive parser, so they are refused.
fn scan_object(bytes: &[u8], mut pos: usize) -> Result<usize, JsfsError> {
    let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0c);
    let is_regular = |b: &u8| !is_space(b) && !b"()<>[]{}/%".contains(b);
    let run = |from: usize, accept: &dyn Fn(&u8) -> bool| {
        from + bytes[from..].iter().take_while(|b| accept(b)).count()
    };
    let mut depth = 0usize;
    while let Some(&byte) = bytes.get(pos) {
        let doubled = bytes.get(pos + 1) == Some(&byte);
        match byte {
            b'%' => pos = run(pos, &|b| !matches!(b, b'\r' | b'\n')),
            b'(' => match string_end(bytes, pos) {
                Some(end) => pos = end,
                None => return Ok(pos + 1),
            },
            b'[' => {
                depth += 1;
                pos += 1;
            }
            b'<' if doubled => {
                depth += 1;
                pos += 2;
            }
            b'<' => pos = run(pos + 1, &|b| b.is_ascii_hexdigit() || is_space(b)) + 1,
            b']' => {
                depth = depth.saturating_sub(1);
                pos += 1;
            }
            b'>' if doubled => {
                depth = depth.saturating_sub(1);
                pos += 2;
            }
            b'/' => pos = run(pos + 1, &is_regular),
            _ if is_space(&byte) => {
                pos += 1;
                continue;
            }
            _ if is_regular(&byte) => {
                let end = run(pos, &is_regular);
                let token = &bytes[pos..end];
                let number = token
                    .iter()
                    .all(|b| b.is_ascii_digit() || b"+-.".contains(b));
                if !number && !matches!(token, b"R" | b"null" | b"true" | b"false") {
                    return Ok(end);
                }
                pos = end;
            }
            _ => return Ok(pos + 1),
        }
        if depth > MAX_NESTING {
            return Err(unsafe_pdf("strukturnya bertingkat terlalu dalam"));
        }
        if depth == 0 && byte != b'%' {
            break;
        }
    }
    Ok(pos)
}

/// End of the literal string at `pos`, or `None` if `lopdf` would not accept it.
fn string_end(bytes: &[u8], mut pos: usize) -> Option<usize> {
    let mut depth = 0usize;
    loop {
        match bytes.get(pos)? {
            b'\\' => pos += 1,
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        pos += 1;
        if depth == 0 {
            return Some(pos);
        }
        if depth > MAX_STRING_NESTING {
            return None;
        }
    }
}

/// Every place behind `keyword` where an object may start.
fn check_objects_after(bytes: &[u8], keyword: &[u8]) -> Result<(), JsfsError> {
    let mut from = 0;
    while let Some(at) = find(&bytes[from..], keyword) {
        from += at + keyword.len();
        scan_object(bytes, from)?;
    }
    Ok(())
}

/// Page contents are a sequence of objects and operators, with binary data between `ID` and `EI`.
fn check_content_nesting(content: &[u8]) -> Result<(), JsfsError> {
    let mut pos = 0;
    while pos < content.len() {
        pos = scan_object(content, pos)?;
    }
    check_objects_after(content, b"EI")
}

// ---- Cross-reference sections -------------------------------------------------------------

thread_local! {
    static CAPTURED: RefCell<Option<Object>> = const { RefCell::new(None) };
    static LOADING: RefCell<Loading> = RefCell::new(Loading::default());
}

#[derive(Default)]
struct Loading {
    budget: Budget,
    refused: Option<JsfsError>,
}

fn capture(_id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)> {
    CAPTURED.set(Some(std::mem::replace(object, Object::Null)));
    None
}

/// Parse the object at the start of `body` with the parser of `lopdf`, without inflating it.
/// `body` is wrapped into a minimal file of which it is the only object.
fn parse_lone_object(prefix: &[u8], body: &[u8]) -> Option<Object> {
    const HEADER: &[u8] = b"%PDF-1.5\n";
    let mut file = Vec::with_capacity(body.len() + 256);
    file.extend_from_slice(HEADER);
    file.extend_from_slice(prefix);
    file.extend_from_slice(body);
    let xref = file.len() + 1;
    let tail = format!(
        "\nxref\n0 2\n0000000000 65535 f \n{:010} 00000 n \ntrailer\n<</Size 2>>\nstartxref\n{xref}\n%%EOF\n",
        HEADER.len()
    );
    file.extend_from_slice(tail.as_bytes());
    CAPTURED.set(None);
    let _ = Reader {
        buffer: &file,
        document: Document::new(),
    }
    .read(Some(capture));
    CAPTURED.take()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Follow `startxref`, `/Prev` and `/XRefStm` and measure every cross-reference stream.
fn check_xref_sections(bytes: &[u8]) -> Result<(), JsfsError> {
    let keyword = b"startxref";
    let tail_start = bytes.len().saturating_sub(4096);
    let Some(pos) = bytes[tail_start..]
        .windows(keyword.len())
        .rposition(|w| w == keyword)
    else {
        return Err(broken("startxref tidak ditemukan"));
    };
    let digits: String = bytes[tail_start + pos + keyword.len()..]
        .iter()
        .skip_while(|b| b.is_ascii_whitespace() || **b == b'+')
        .take_while(|b| b.is_ascii_digit())
        .map(|b| *b as char)
        .collect();

    let mut pending: Vec<i64> = digits.parse().into_iter().collect();
    let mut seen = HashSet::new();
    while let Some(offset) = pending.pop() {
        if !seen.insert(offset) {
            continue;
        }
        if seen.len() > MAX_XREF_SECTIONS {
            return Err(unsafe_pdf("daftar objeknya terlalu banyak"));
        }
        // An offset outside the file is an error that `lopdf` reports itself.
        let Some(section) = usize::try_from(offset).ok().and_then(|o| bytes.get(o..)) else {
            continue;
        };
        let dict = if section.starts_with(b"xref") {
            // Nothing but digits comes before the trailer of a table.
            let Some(at) = find(section, b"trailer") else {
                continue;
            };
            let body = &section[at + b"trailer".len()..];
            let body = &body[..body.len().min(64 * 1024)];
            match parse_lone_object(b"1 0 obj\n", body) {
                Some(Object::Dictionary(dict)) => dict,
                Some(Object::Stream(stream)) => stream.dict,
                _ if body.len() == 64 * 1024 => {
                    return Err(unsafe_pdf("trailer-nya terlalu besar"));
                }
                _ => continue,
            }
        } else {
            match parse_lone_object(b"", section) {
                Some(Object::Stream(stream)) => {
                    check_xref_stream(&stream)?;
                    stream.dict
                }
                _ => continue,
            }
        };
        for key in ["Prev", "XRefStm"] {
            pending.extend(dict.get(key.as_bytes()).and_then(Object::as_i64).ok());
        }
    }
    Ok(())
}

fn check_xref_stream(stream: &Stream) -> Result<(), JsfsError> {
    decode_bounded(stream, MAX_PDF_XREF_BYTES)?;
    if let Ok(widths) = stream.dict.get(b"W").and_then(Object::as_array) {
        let widths: Vec<i64> = widths.iter().filter_map(|w| w.as_i64().ok()).collect();
        // Entries without any bytes would be counted up to `/Index`, whatever the file size.
        if widths.iter().any(|w| *w > 8) || widths.iter().take(3).all(|w| *w <= 0) {
            return Err(unsafe_pdf("daftar objeknya tidak wajar"));
        }
    }
    Ok(())
}

// ---- Object streams -----------------------------------------------------------------------

/// Called by `lopdf` for every object, before it inflates object streams. Runs on the calling
/// thread because `pdf-extract` builds `lopdf` without its `rayon` feature.
fn check_object_stream(id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)> {
    LOADING.with_borrow_mut(|loading| {
        if loading.refused.is_some() {
            return None;
        }
        if let Object::Stream(stream) = object {
            if stream.dict.type_is(b"ObjStm") {
                if let Err(err) = check_object_stream_inner(stream, &mut loading.budget) {
                    loading.refused = Some(err);
                    return None;
                }
            }
        }
        // `lopdf` goes on with `object` itself for everything that has an entry of its own, which
        // includes all streams, and with the returned copy for the members of object streams.
        let copy = match object {
            Object::Stream(_) => Object::Null,
            other => other.clone(),
        };
        Some((id, copy))
    })
}

fn check_object_stream_inner(stream: &Stream, budget: &mut Budget) -> Result<(), JsfsError> {
    let data = decode_bounded(stream, MAX_PDF_CONTENT_BYTES)?;
    budget.spend(data.len())?;
    // Many entries that share one offset would parse the same object over and over.
    let first = stream
        .dict
        .get(b"First")
        .and_then(Object::as_i64)
        .ok()
        .and_then(|f| usize::try_from(f).ok())
        .unwrap_or(0);
    let index = data
        .get(..first)
        .and_then(|i| std::str::from_utf8(i).ok())
        .unwrap_or("");
    let mut offsets = HashSet::new();
    let mut repeated = 0usize;
    for offset in index.split_whitespace().skip(1).step_by(2) {
        repeated += usize::from(!offsets.insert(offset));
        if let Ok(offset) = offset.parse::<u32>() {
            scan_object(&data, first + offset as usize)?;
        }
    }
    if repeated > 64 {
        return Err(unsafe_pdf("objeknya dirujuk berulang-ulang"));
    }
    Ok(())
}

// ---- Loaded document ----------------------------------------------------------------------

fn check_document(doc: &Document, mut budget: Budget, deadline: Instant) -> Result<(), JsfsError> {
    let mut walk = Walk {
        doc,
        budget: &mut budget,
        draws: HashMap::new(),
        deadline,
    };
    let mut drawn = HashSet::new();
    for page_id in doc.get_pages().into_values() {
        let mut content = Vec::new();
        for id in doc.get_page_contents(page_id) {
            let Ok(Object::Stream(stream)) = doc.get_object(id) else {
                continue;
            };
            drawn.insert(id);
            let data = walk.read(stream)?;
            // `pdf_extract` joins all parts of a page, and a page may list one part many times.
            if content.len() + data.len() > MAX_PDF_CONTENT_BYTES {
                return Err(too_large());
            }
            content.extend_from_slice(&data);
        }
        let resources = inherited_resources(doc, page_id);
        walk.content(&content, resources, 0)?;
    }
    for (id, object) in &doc.objects {
        let Object::Stream(stream) = object else {
            continue;
        };
        if !drawn.contains(id) && !is_image(stream) && stream.filters().is_ok() {
            let len = decode_bounded(stream, MAX_PDF_RESOURCE_BYTES)?.len();
            budget.spend(len)?;
        }
    }
    Ok(())
}

fn deref<'a>(doc: &'a Document, mut object: &'a Object) -> Option<&'a Object> {
    for _ in 0..32 {
        let Object::Reference(id) = object else {
            return Some(object);
        };
        object = doc.objects.get(id)?;
    }
    None
}

fn dict_entry<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    deref(doc, dict.get(key).ok()?)
}

fn inherited_resources(doc: &Document, page_id: ObjectId) -> Option<&Dictionary> {
    let mut node = doc.get_dictionary(page_id).ok()?;
    for _ in 0..MAX_NESTING {
        if let Some(Object::Dictionary(found)) = dict_entry(doc, node, b"Resources") {
            return Some(found);
        }
        let Some(Object::Dictionary(parent)) = dict_entry(doc, node, b"Parent") else {
            return None;
        };
        node = parent;
    }
    None
}

/// Follows the forms that a page draws the way `pdf_extract` does: recursively, inflating a form
/// every time it is drawn. A form that draws itself would otherwise never end.
struct Walk<'a, 'b> {
    doc: &'a Document,
    budget: &'b mut Budget,
    /// Whether a stream draws anything, by address, so shared logos are scanned once.
    draws: HashMap<*const Stream, bool>,
    deadline: Instant,
}

impl<'a> Walk<'a, '_> {
    fn read(&mut self, stream: &Stream) -> Result<Vec<u8>, JsfsError> {
        // `pdf_extract` reads the raw bytes of an image when a page draws it.
        if is_image(stream) {
            self.budget.spend(0)?;
            return Ok(stream.content.clone());
        }
        let len = decode_bounded(stream, MAX_PDF_CONTENT_BYTES)?.len();
        self.budget.spend(len)?;
        Ok(stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone()))
    }

    fn content(
        &mut self,
        content: &[u8],
        resources: Option<&'a Dictionary>,
        depth: usize,
    ) -> Result<(), JsfsError> {
        if depth > MAX_FORM_DEPTH {
            return Err(unsafe_pdf("formulirnya saling memanggil tanpa henti"));
        }
        if Instant::now() > self.deadline {
            return Err(unsafe_pdf("pemrosesannya terlalu lama"));
        }
        check_content_nesting(content)?;
        let Some(Object::Dictionary(xobjects)) =
            resources.and_then(|r| dict_entry(self.doc, r, b"XObject"))
        else {
            return Ok(());
        };
        if find(content, b"Do").is_none() {
            return Ok(());
        }
        let Ok(parsed) = Content::decode(content) else {
            return Ok(());
        };
        for operation in parsed.operations.iter().filter(|o| o.operator == "Do") {
            let Some(Object::Stream(form)) = operation
                .operands
                .first()
                .and_then(|name| name.as_name().ok())
                .and_then(|name| dict_entry(self.doc, xobjects, name))
            else {
                continue;
            };
            // Forms without drawing calls were scanned the first time already.
            if self.draws.get(&std::ptr::from_ref(form)) == Some(&false) {
                let size = if is_image(form) {
                    0
                } else {
                    form.content.len()
                };
                self.budget.spend(size)?;
                continue;
            }
            let data = self.read(form)?;
            let draws = find(&data, b"Do").is_some();
            self.draws.insert(form, draws);
            if !draws {
                check_content_nesting(&data)?;
            } else {
                let inner = match dict_entry(self.doc, &form.dict, b"Resources") {
                    Some(Object::Dictionary(own)) => Some(own),
                    _ => resources,
                };
                self.content(&data, inner, depth + 1)?;
            }
        }
        Ok(())
    }
}

/// Plain text output that stops at a size and time limit: a character map may turn every byte
/// of a page into a long string.
struct BoundedOutput<O> {
    inner: O,
    left: usize,
    deadline: Instant,
    refused: bool,
}

impl<O> BoundedOutput<O> {
    fn refuse(&mut self) -> Result<(), OutputError> {
        self.refused = true;
        Err(OutputError::IoError(
            std::io::ErrorKind::FileTooLarge.into(),
        ))
    }
}

impl<O: OutputDev> OutputDev for BoundedOutput<O> {
    fn begin_page(
        &mut self,
        page_num: u32,
        media_box: &MediaBox,
        art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        if Instant::now() > self.deadline {
            return self.refuse();
        }
        self.inner.begin_page(page_num, media_box, art_box)
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        self.inner.end_page()
    }

    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        spacing: f64,
        font_size: f64,
        char: &str,
    ) -> Result<(), OutputError> {
        // The output adds at most a few line breaks or spaces per character.
        let Some(left) = self.left.checked_sub(char.len() + 1) else {
            return self.refuse();
        };
        self.left = left;
        self.inner
            .output_character(trm, width, spacing, font_size, char)
    }

    fn begin_word(&mut self) -> Result<(), OutputError> {
        self.inner.begin_word()
    }

    fn end_word(&mut self) -> Result<(), OutputError> {
        self.inner.end_word()
    }

    fn end_line(&mut self) -> Result<(), OutputError> {
        self.inner.end_line()
    }
}

/// Small PDF files for the tests, here and in `doc_matcher`.
#[cfg(test)]
pub(crate) mod samples {
    use super::*;

    pub fn deflate(data: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    pub fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut out = format!("<<{dict}/Length {}>>stream\n", data.len()).into_bytes();
        out.extend_from_slice(data);
        out.extend_from_slice(b"\nendstream");
        out
    }

    /// Number the objects from 1 and add a cross-reference table.
    pub fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"%PDF-1.5\n".to_vec();
        let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for (i, body) in objects.iter().enumerate() {
            table.push_str(&format!("{:010} 00000 n \n", out.len()));
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let start = out.len();
        out.extend_from_slice(table.as_bytes());
        out.extend_from_slice(
            format!(
                "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    /// One page whose `/Contents` is `contents`, a font F1 and an XObject X0 (object 6).
    pub fn one_page(contents: &str, content: Vec<u8>, xobject: Vec<u8>) -> Vec<u8> {
        pdf(&[
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 595 842]>>".to_vec(),
            format!(
                "<</Type/Page/Parent 2 0 R/Contents {contents}/Resources<</Font<</F1 5 0 R>>/XObject<</X0 6 0 R>>>>>>"
            )
            .into_bytes(),
            content,
            b"<</Type/Font/Subtype/Type1/BaseFont/Courier/Encoding/WinAnsiEncoding>>".to_vec(),
            xobject,
        ])
    }

    pub fn text_page(text: &str) -> Vec<u8> {
        let body = format!("BT /F1 12 Tf 100 600 Td ({text}) Tj ET");
        one_page(
            "4 0 R",
            stream("/Filter/FlateDecode", &deflate(body.as_bytes())),
            stream("/Subtype/Form/Filter/FlateDecode", &deflate(b"q Q")),
        )
    }

    /// A few dozen KB that inflate to just over the limit of one page.
    pub fn page_bomb() -> Vec<u8> {
        let data = deflate(&vec![b' '; MAX_PDF_CONTENT_BYTES + 1]);
        one_page(
            "4 0 R",
            stream("/Filter/FlateDecode", &data),
            b"null".to_vec(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::samples::*;
    use super::*;

    fn assert_refused(pdf: &[u8], what: &str) {
        match extract_text(pdf) {
            Err(JsfsError::UnsafeDocument(_)) => {}
            other => panic!("{what}: expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn normal_pdf_is_read_like_before() {
        let pdf = text_page("Biaya publikasi artikel Rp 750.000");
        let text = extract_text(&pdf).unwrap();
        assert!(text.contains("750.000"), "{text}");
        let unguarded = pdf_extract::extract_text_from_mem(&pdf).unwrap();
        assert_eq!(text, unguarded.trim());
    }

    #[test]
    fn page_content_bomb_is_refused() {
        let bomb = page_bomb();
        assert!(bomb.len() < 64 * 1024, "bomb must be tiny: {}", bomb.len());
        assert_refused(&bomb, "page bomb");
    }

    #[test]
    fn chained_filters_are_bounded_at_every_step() {
        // 16 MB of zeros deflated twice shrinks to a few hundred bytes.
        let twice = deflate(&deflate(&vec![0u8; MAX_PDF_CONTENT_BYTES + 1]));
        assert!(twice.len() < 4096);
        let content = stream("/Filter[/FlateDecode/FlateDecode]", &twice);
        assert_refused(&one_page("4 0 R", content, b"null".to_vec()), "chain");
    }

    #[test]
    fn lzw_bomb_is_refused() {
        let data = weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
            .encode(&vec![b' '; MAX_PDF_CONTENT_BYTES + 1])
            .unwrap();
        let content = stream("/Filter/LZWDecode", &data);
        assert_refused(&one_page("4 0 R", content, b"null".to_vec()), "lzw");
    }

    #[test]
    fn page_that_repeats_one_stream_is_refused() {
        let data = deflate(&vec![b' '; MAX_PDF_CONTENT_BYTES / 4]);
        let content = stream("/Filter/FlateDecode", &data);
        let repeated = format!("[{}]", "4 0 R ".repeat(500));
        assert_refused(&one_page(&repeated, content, b"null".to_vec()), "repeat");
    }

    #[test]
    fn object_stream_bomb_is_refused_while_loading() {
        let data = deflate(&vec![b' '; MAX_PDF_CONTENT_BYTES + 1]);
        let objstm = stream("/Type/ObjStm/N 1/First 4/Filter/FlateDecode", &data);
        let page = stream("", b"q Q");
        assert_refused(&one_page("4 0 R", page, objstm), "object stream");
    }

    #[test]
    fn form_that_draws_itself_is_refused() {
        let form = stream("/Subtype/Form", b"/X0 Do");
        let page = stream("", b"/X0 Do");
        assert_refused(&one_page("4 0 R", page, form), "recursive form");
    }

    #[test]
    fn form_text_is_still_read() {
        let form = stream(
            "/Subtype/Form/Resources<</Font<</F1 5 0 R>>>>",
            b"BT /F1 12 Tf 100 600 Td (Author fee) Tj ET",
        );
        let pdf = one_page("4 0 R", stream("", b"/X0 Do"), form);
        assert!(extract_text(&pdf).unwrap().contains("Author fee"));
    }

    #[test]
    fn deep_nesting_is_refused_without_a_stack_overflow() {
        let deep = vec![b'['; 200_000];
        let page = stream("", b"q Q");
        assert_refused(&one_page("4 0 R", page, deep), "nesting");

        // The same inside an object stream, a page, and behind a string or a name.
        for unit in ["[", "[(a)", "<</A", "[true ", "[%x\n"] {
            let nested = unit.repeat(50_000);
            let objstm = stream(
                "/Type/ObjStm/N 1/First 4",
                format!("9 0 {nested}").as_bytes(),
            );
            let page = stream("", b"q Q");
            assert_refused(&one_page("4 0 R", page, objstm), unit);
            let page = stream("/Filter/FlateDecode", &deflate(nested.as_bytes()));
            assert_refused(&one_page("4 0 R", page, b"null".to_vec()), unit);
        }

        // Brackets in text and in binary data do not nest.
        let text = "([[[[<<<<) Tj ".repeat(2000);
        let page = stream("", format!("BT /F1 12 Tf 10 600 Td {text} ET").as_bytes());
        let image = stream("/Subtype/Image", &b"[<<\x80\xff(".repeat(9000));
        assert!(extract_text(&one_page("4 0 R", page, image)).is_ok());

        // Just below the limit the parser itself has to cope.
        let mut ok = vec![b'['; MAX_NESTING - 10];
        ok.extend(vec![b']'; MAX_NESTING - 10]);
        let page = stream("", b"q Q");
        assert!(extract_text(&one_page("4 0 R", page, ok)).is_ok());
    }

    fn with_xref_stream(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut out = b"%PDF-1.5\n".to_vec();
        let start = out.len();
        out.extend_from_slice(b"1 0 obj\n");
        out.extend_from_slice(&stream(dict, data));
        out.extend_from_slice(format!("\nendobj\nstartxref\n{start}\n%%EOF\n").as_bytes());
        out
    }

    #[test]
    fn xref_stream_bombs_are_refused() {
        let data = deflate(&vec![0u8; MAX_PDF_XREF_BYTES + 1]);
        let big = with_xref_stream("/Type/XRef/Size 2/W[1 2 1]/Filter/FlateDecode", &data);
        assert_refused(&big, "xref stream");
        // Zero-width entries never run out of data.
        let endless = with_xref_stream("/Type/XRef/Size 2/W[0 0 0]/Index[0 4000000000]", b"");
        assert_refused(&endless, "endless xref");
        let wide = with_xref_stream("/Type/XRef/Size 2/W[1 99999999999 1]", b"abc");
        assert_refused(&wide, "wide xref");
        let row = with_xref_stream(
            "/Type/XRef/Size 2/W[1 2 1]/Filter/FlateDecode/DecodeParms<</Predictor 12/Columns 99999999999>>",
            &deflate(b"abc"),
        );
        assert_refused(&row, "predictor row");
    }

    #[test]
    fn xref_stream_behind_prev_is_measured_too() {
        let mut out = b"%PDF-1.5\n".to_vec();
        let bomb_at = out.len();
        out.extend_from_slice(b"1 0 obj\n");
        let data = deflate(&vec![0u8; MAX_PDF_XREF_BYTES + 1]);
        out.extend_from_slice(&stream(
            "/Type/XRef/Size 2/W[1 2 1]/Filter/FlateDecode",
            &data,
        ));
        out.extend_from_slice(b"\nendobj\n");
        let table_at = out.len();
        out.extend_from_slice(
            format!(
                "xref\n0 1\n0000000000 65535 f \ntrailer\n<</Size 2/Prev {bomb_at}>>\nstartxref\n{table_at}\n%%EOF\n"
            )
            .as_bytes(),
        );
        assert_refused(&out, "xref behind /Prev");
    }

    #[test]
    fn images_do_not_count_as_decompressed_text() {
        // 20 MB of pixels: normal for a scanned page, and never inflated by the text reader.
        let pixels = deflate(&vec![0u8; 20 * MIB]);
        let image = stream("/Subtype/Image/Filter/FlateDecode", &pixels);
        let page = stream("", b"BT /F1 12 Tf 100 600 Td (Halaman pindai) Tj ET");
        let text = extract_text(&one_page("4 0 R", page, image)).unwrap();
        assert!(text.contains("Halaman pindai"));
    }

    #[test]
    fn broken_files_fail_without_a_refusal() {
        for junk in [&b""[..], b"%PDF-1.4 mock", b"not a pdf at all"] {
            assert!(matches!(extract_text(junk), Err(JsfsError::Document(_))));
        }
    }
}
