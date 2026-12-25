use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};

use crate::ast::{Item, Program, Span};
use crate::check::optional::OptionalChecker;
use crate::check::ownership::OwnershipChecker;
use crate::check::realtime::RealtimeChecker;
use crate::check::types::TypeChecker;
use crate::diag::{Diagnostic, Severity};
use crate::fmt;
use crate::lexer::Lexer;
use crate::parser::Parser;

// ── Minimal JSON value / parser / serializer (zero external crates) ─────────

#[derive(Debug, Clone)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(HashMap<String, Json>),
}

impl Json {
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Num(n) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(m) => m.get(key),
            _ => None,
        }
    }

    fn get_path(&self, keys: &[&str]) -> Option<&Json> {
        let mut cur = self;
        for k in keys {
            cur = cur.get(k)?;
        }
        Some(cur)
    }

    fn encode(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    fn write_to(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => {
                if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
                    out.push_str(&format!("{}", *n as i64));
                } else {
                    out.push_str(&format!("{}", n));
                }
            }
            Json::Str(s) => {
                out.push('"');
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Json::Arr(items) => {
                out.push('[');
                for (i, it) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    it.write_to(out);
                }
                out.push(']');
            }
            Json::Obj(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    Json::Str(k.clone()).write_to(out);
                    out.push(':');
                    v.write_to(out);
                }
                out.push('}');
            }
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn parse(&mut self) -> Option<Json> {
        self.skip_ws();
        let b = *self.bytes.get(self.pos)?;
        match b {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(Json::Str),
            b't' => self.expect_lit(b"true").map(|_| Json::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| Json::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| Json::Null),
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => None,
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Option<()> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Some(())
        } else {
            None
        }
    }

    fn parse_str(&mut self) -> Option<String> {
        if *self.bytes.get(self.pos)? != b'"' {
            return None;
        }
        self.pos += 1;
        let mut s = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Some(s);
            }
            if b == b'\\' {
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => s.push('"'),
                    b'\\' => s.push('\\'),
                    b'/' => s.push('/'),
                    b'b' => s.push('\x08'),
                    b'f' => s.push('\x0c'),
                    b'n' => s.push('\n'),
                    b'r' => s.push('\r'),
                    b't' => s.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return None;
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4]).ok()?;
                        self.pos += 4;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        if let Some(ch) = char::from_u32(code) {
                            s.push(ch);
                        }
                    }
                    _ => return None,
                }
            } else {
                // Handle UTF-8 bytes properly
                let start = self.pos - 1;
                if b < 0x80 {
                    s.push(b as char);
                } else {
                    let width = if b & 0xE0 == 0xC0 {
                        2
                    } else if b & 0xF0 == 0xE0 {
                        3
                    } else {
                        4
                    };
                    let end = start + width;
                    if end > self.bytes.len() {
                        return None;
                    }
                    let ch = std::str::from_utf8(&self.bytes[start..end]).ok()?;
                    s.push_str(ch);
                    self.pos = end;
                }
            }
        }
        None
    }

    fn parse_num(&mut self) -> Option<Json> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-' => self.pos += 1,
                _ => break,
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        let n = s.parse::<f64>().ok()?;
        Some(Json::Num(n))
    }

    fn parse_arr(&mut self) -> Option<Json> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Some(Json::Arr(items));
        }
        loop {
            items.push(self.parse()?);
            self.skip_ws();
            match *self.bytes.get(self.pos)? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(Json::Arr(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_obj(&mut self) -> Option<Json> {
        self.pos += 1;
        let mut map = HashMap::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Some(Json::Obj(map));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if *self.bytes.get(self.pos)? != b':' {
                return None;
            }
            self.pos += 1;
            let v = self.parse()?;
            map.insert(k, v);
            self.skip_ws();
            match *self.bytes.get(self.pos)? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(Json::Obj(map));
                }
                _ => return None,
            }
        }
    }
}

fn json_obj(pairs: Vec<(&str, Json)>) -> Json {
    let mut m = HashMap::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    Json::Obj(m)
}

// ── LSP transport ───────────────────────────────────────────────────────────

fn read_lsp_message(reader: &mut BufReader<io::StdinLock<'_>>) -> Option<String> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_length = rest.trim().parse::<usize>().ok();
        }
    }
    let len = content_length?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn write_lsp_message(stdout: &mut io::StdoutLock<'_>, payload: &Json) {
    let body = payload.encode();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let _ = stdout.write_all(header.as_bytes());
    let _ = stdout.write_all(body.as_bytes());
    let _ = stdout.flush();
}

// ── Cibal analysis helpers ──────────────────────────────────────────────────

fn uri_to_filename(uri: &str) -> String {
    uri.strip_prefix("file://").unwrap_or(uri).to_string()
}

struct SymbolInfo {
    name: String,
    kind: u64, // LSP CompletionItemKind
    detail: String,
    span: Span,
}

fn collect_symbols(prog: &Program) -> Vec<SymbolInfo> {
    let mut out = Vec::new();
    for item in &prog.items {
        match item {
            Item::Fn(f) => {
                let prefix = match (f.is_pub, f.is_realtime) {
                    (true, true) => "pub @realtime fn ",
                    (true, false) => "pub fn ",
                    (false, true) => "@realtime fn ",
                    (false, false) => "fn ",
                };
                out.push(SymbolInfo {
                    name: f.name.clone(),
                    kind: 3, // Function
                    detail: format!("{}{}({})", prefix, f.name, f.params.len()),
                    span: f.span,
                });
            }
            Item::Struct(s) => {
                out.push(SymbolInfo {
                    name: s.name.clone(),
                    kind: 22, // Struct
                    detail: format!(
                        "{}{}struct {}",
                        if s.is_pub { "pub " } else { "" },
                        if s.is_copy { "@copy " } else { "" },
                        s.name
                    ),
                    span: s.span,
                });
            }
            Item::Enum(e) => {
                out.push(SymbolInfo {
                    name: e.name.clone(),
                    kind: 13, // Enum
                    detail: format!("{}enum {}", if e.is_pub { "pub " } else { "" }, e.name),
                    span: e.span,
                });
            }
            Item::Trait(t) => {
                out.push(SymbolInfo {
                    name: t.name.clone(),
                    kind: 8, // Interface
                    detail: format!("{}trait {}", if t.is_pub { "pub " } else { "" }, t.name),
                    span: t.span,
                });
            }
            Item::Const(c) => {
                out.push(SymbolInfo {
                    name: c.name.clone(),
                    kind: 21, // Constant
                    detail: format!("{}const {}", if c.is_pub { "pub " } else { "" }, c.name),
                    span: c.span,
                });
            }
            _ => {}
        }
    }
    out
}

fn check_document(file: &str, src: &str) -> (Vec<Diagnostic>, Option<Program>) {
    let tokens = match Lexer::new(file, src).tokenize() {
        Ok(t) => t,
        Err(d) => return (vec![d], None),
    };
    let prog = match Parser::new(file, src, tokens).parse_program() {
        Ok(p) => p,
        Err(d) => return (vec![d], None),
    };

    let mut diags = Vec::new();
    let mut tc = TypeChecker::new(file);
    if let Err(d) = tc.check_program(&prog) {
        diags.push(d);
        return (diags, Some(prog));
    }
    diags.extend(tc.take_warnings());

    let mut oc = OwnershipChecker::new(file);
    if let Err(d) = oc.check_program(&prog) {
        diags.push(d);
        return (diags, Some(prog));
    }

    let mut opt = OptionalChecker::new(file);
    if let Err(d) = opt.check_program(&prog) {
        diags.push(d);
        return (diags, Some(prog));
    }

    let mut rt = RealtimeChecker::new(file);
    if let Err(d) = rt.check_program(&prog) {
        diags.push(d);
        return (diags, Some(prog));
    }

    (diags, Some(prog))
}

fn diag_to_lsp(d: &Diagnostic) -> Json {
    let line0 = d.line.saturating_sub(1) as f64;
    let col0 = d.col.saturating_sub(1) as f64;
    let sev = match d.severity {
        Severity::Error => 1.0,
        Severity::Warning => 2.0,
    };
    let msg = if let Some(hint) = d.help_hint() {
        format!("{} (help: {})", d.message, hint)
    } else {
        d.message.clone()
    };
    json_obj(vec![
        (
            "range",
            json_obj(vec![
                (
                    "start",
                    json_obj(vec![("line", Json::Num(line0)), ("character", Json::Num(col0))]),
                ),
                (
                    "end",
                    json_obj(vec![
                        ("line", Json::Num(line0)),
                        ("character", Json::Num(col0 + 1.0)),
                    ]),
                ),
            ]),
        ),
        ("severity", Json::Num(sev)),
        ("code", Json::Str(d.code.to_string())),
        ("source", Json::Str("cibal".into())),
        ("message", Json::Str(msg)),
    ])
}

fn word_at(src: &str, line0: usize, col0: usize) -> Option<String> {
    let line = src.lines().nth(line0)?;
    let bytes = line.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let idx = col0.min(bytes.len().saturating_sub(1));
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = idx;
    if !is_ident(bytes[start]) && start > 0 && is_ident(bytes[start - 1]) {
        start -= 1;
    }
    if !is_ident(bytes[start]) {
        return None;
    }
    let mut end = start;
    while start > 0 && is_ident(bytes[start - 1]) {
        start -= 1;
    }
    while end < bytes.len() && is_ident(bytes[end]) {
        end += 1;
    }
    std::str::from_utf8(&bytes[start..end])
        .ok()
        .map(|s| s.to_string())
}

fn build_completions(prog: Option<&Program>) -> Vec<Json> {
    let keywords = [
        "fn", "let", "var", "brw", "mut", "mov", "struct", "enum", "trait", "impl", "for", "while",
        "if", "else", "match", "return", "break", "continue", "defer", "orelse", "import", "pub",
        "as", "in", "where", "const", "test", "assert", "some", "nil", "ok", "err", "true", "false",
    ];
    let types = [
        "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str",
        "usize", "isize", "String", "Vec", "Span", "Result",
    ];
    let attrs = ["@realtime", "@copy", "@raw", "@link", "@cfg"];

    let mut items = Vec::new();
    for k in keywords {
        items.push(json_obj(vec![
            ("label", Json::Str(k.into())),
            ("kind", Json::Num(14.0)), // Keyword
        ]));
    }
    for t in types {
        items.push(json_obj(vec![
            ("label", Json::Str(t.into())),
            ("kind", Json::Num(7.0)), // Class/Type
        ]));
    }
    for a in attrs {
        items.push(json_obj(vec![
            ("label", Json::Str(a.into())),
            ("kind", Json::Num(14.0)),
        ]));
    }
    if let Some(p) = prog {
        for sym in collect_symbols(p) {
            items.push(json_obj(vec![
                ("label", Json::Str(sym.name)),
                ("kind", Json::Num(sym.kind as f64)),
                ("detail", Json::Str(sym.detail)),
            ]));
        }
    }
    items
}

fn publish_diagnostics(stdout: &mut io::StdoutLock<'_>, uri: &str, diags: &[Diagnostic]) {
    let notif = json_obj(vec![
        ("jsonrpc", Json::Str("2.0".into())),
        ("method", Json::Str("textDocument/publishDiagnostics".into())),
        (
            "params",
            json_obj(vec![
                ("uri", Json::Str(uri.to_string())),
                ("diagnostics", Json::Arr(diags.iter().map(diag_to_lsp).collect())),
            ]),
        ),
    ]);
    write_lsp_message(stdout, &notif);
}

pub fn run_lsp_server() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    let mut docs: HashMap<String, String> = HashMap::new();
    let mut asts: HashMap<String, Program> = HashMap::new();
    let mut shutdown_requested = false;

    while let Some(raw) = read_lsp_message(&mut reader) {
        let Some(msg) = JsonParser::new(&raw).parse() else {
            continue;
        };
        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let id = msg.get("id").cloned();

        match method {
            "initialize" => {
                if let Some(req_id) = id {
                    let result = json_obj(vec![
                        (
                            "capabilities",
                            json_obj(vec![
                                ("textDocumentSync", Json::Num(1.0)),
                                ("documentFormattingProvider", Json::Bool(true)),
                                ("hoverProvider", Json::Bool(true)),
                                ("definitionProvider", Json::Bool(true)),
                                (
                                    "completionProvider",
                                    json_obj(vec![(
                                        "triggerCharacters",
                                        Json::Arr(vec![
                                            Json::Str(".".into()),
                                            Json::Str("@".into()),
                                        ]),
                                    )]),
                                ),
                            ]),
                        ),
                        (
                            "serverInfo",
                            json_obj(vec![
                                ("name", Json::Str("cibal-lsp".into())),
                                ("version", Json::Str("0.2.0".into())),
                            ]),
                        ),
                    ]);
                    write_lsp_message(
                        &mut writer,
                        &json_obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", req_id),
                            ("result", result),
                        ]),
                    );
                }
            }
            "initialized" => {}
            "shutdown" => {
                shutdown_requested = true;
                if let Some(req_id) = id {
                    write_lsp_message(
                        &mut writer,
                        &json_obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", req_id),
                            ("result", Json::Null),
                        ]),
                    );
                }
            }
            "exit" => {
                std::process::exit(if shutdown_requested { 0 } else { 1 });
            }
            "textDocument/didOpen" => {
                if let (Some(uri), Some(text)) = (
                    msg.get_path(&["params", "textDocument", "uri"]).and_then(Json::as_str),
                    msg.get_path(&["params", "textDocument", "text"]).and_then(Json::as_str),
                ) {
                    let file = uri_to_filename(uri);
                    let (diags, prog) = check_document(&file, text);
                    docs.insert(uri.to_string(), text.to_string());
                    if let Some(p) = prog {
                        asts.insert(uri.to_string(), p);
                    }
                    publish_diagnostics(&mut writer, uri, &diags);
                }
            }
            "textDocument/didChange" => {
                if let Some(uri) = msg
                    .get_path(&["params", "textDocument", "uri"])
                    .and_then(Json::as_str)
                {
                    if let Some(Json::Arr(changes)) = msg.get_path(&["params", "contentChanges"]) {
                        if let Some(text) = changes
                            .last()
                            .and_then(|c| c.get("text"))
                            .and_then(Json::as_str)
                        {
                            let file = uri_to_filename(uri);
                            let (diags, prog) = check_document(&file, text);
                            docs.insert(uri.to_string(), text.to_string());
                            if let Some(p) = prog {
                                asts.insert(uri.to_string(), p);
                            }
                            publish_diagnostics(&mut writer, uri, &diags);
                        }
                    }
                }
            }
            "textDocument/didSave" => {
                if let Some(uri) = msg
                    .get_path(&["params", "textDocument", "uri"])
                    .and_then(Json::as_str)
                {
                    if let Some(text) = docs.get(uri) {
                        let file = uri_to_filename(uri);
                        let (diags, prog) = check_document(&file, text);
                        if let Some(p) = prog {
                            asts.insert(uri.to_string(), p);
                        }
                        publish_diagnostics(&mut writer, uri, &diags);
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = msg
                    .get_path(&["params", "textDocument", "uri"])
                    .and_then(Json::as_str)
                {
                    docs.remove(uri);
                    asts.remove(uri);
                    publish_diagnostics(&mut writer, uri, &[]);
                }
            }
            "textDocument/formatting" => {
                if let Some(req_id) = id {
                    let result = msg
                        .get_path(&["params", "textDocument", "uri"])
                        .and_then(Json::as_str)
                        .and_then(|uri| docs.get(uri))
                        .map(|text| {
                            let formatted = fmt::format_cibal(text);
                            let end_line = text.lines().count() as f64;
                            Json::Arr(vec![json_obj(vec![
                                (
                                    "range",
                                    json_obj(vec![
                                        (
                                            "start",
                                            json_obj(vec![
                                                ("line", Json::Num(0.0)),
                                                ("character", Json::Num(0.0)),
                                            ]),
                                        ),
                                        (
                                            "end",
                                            json_obj(vec![
                                                ("line", Json::Num(end_line + 1.0)),
                                                ("character", Json::Num(0.0)),
                                            ]),
                                        ),
                                    ]),
                                ),
                                ("newText", Json::Str(formatted)),
                            ])])
                        })
                        .unwrap_or(Json::Null);
                    write_lsp_message(
                        &mut writer,
                        &json_obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", req_id),
                            ("result", result),
                        ]),
                    );
                }
            }
            "textDocument/hover" => {
                if let Some(req_id) = id {
                    let mut result = Json::Null;
                    if let (Some(uri), Some(line), Some(col)) = (
                        msg.get_path(&["params", "textDocument", "uri"]).and_then(Json::as_str),
                        msg.get_path(&["params", "position", "line"]).and_then(Json::as_u64),
                        msg.get_path(&["params", "position", "character"]).and_then(Json::as_u64),
                    ) {
                        if let (Some(text), Some(prog)) = (docs.get(uri), asts.get(uri)) {
                            if let Some(w) = word_at(text, line as usize, col as usize) {
                                if let Some(sym) = collect_symbols(prog).into_iter().find(|s| s.name == w) {
                                    result = json_obj(vec![(
                                        "contents",
                                        json_obj(vec![
                                            ("kind", Json::Str("markdown".into())),
                                            ("value", Json::Str(format!("```cibal\n{}\n```", sym.detail))),
                                        ]),
                                    )]);
                                }
                            }
                        }
                    }
                    write_lsp_message(
                        &mut writer,
                        &json_obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", req_id),
                            ("result", result),
                        ]),
                    );
                }
            }
            "textDocument/definition" => {
                if let Some(req_id) = id {
                    let mut result = Json::Null;
                    if let (Some(uri), Some(line), Some(col)) = (
                        msg.get_path(&["params", "textDocument", "uri"]).and_then(Json::as_str),
                        msg.get_path(&["params", "position", "line"]).and_then(Json::as_u64),
                        msg.get_path(&["params", "position", "character"]).and_then(Json::as_u64),
                    ) {
                        if let (Some(text), Some(prog)) = (docs.get(uri), asts.get(uri)) {
                            if let Some(w) = word_at(text, line as usize, col as usize) {
                                if let Some(sym) = collect_symbols(prog).into_iter().find(|s| s.name == w) {
                                    let l0 = sym.span.line.saturating_sub(1) as f64;
                                    let c0 = sym.span.col.saturating_sub(1) as f64;
                                    result = json_obj(vec![
                                        ("uri", Json::Str(uri.to_string())),
                                        (
                                            "range",
                                            json_obj(vec![
                                                (
                                                    "start",
                                                    json_obj(vec![
                                                        ("line", Json::Num(l0)),
                                                        ("character", Json::Num(c0)),
                                                    ]),
                                                ),
                                                (
                                                    "end",
                                                    json_obj(vec![
                                                        ("line", Json::Num(l0)),
                                                        ("character", Json::Num(c0 + w.len() as f64)),
                                                    ]),
                                                ),
                                            ]),
                                        ),
                                    ]);
                                }
                            }
                        }
                    }
                    write_lsp_message(
                        &mut writer,
                        &json_obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", req_id),
                            ("result", result),
                        ]),
                    );
                }
            }
            "textDocument/completion" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .get_path(&["params", "textDocument", "uri"])
                        .and_then(Json::as_str);
                    let prog = uri.and_then(|u| asts.get(u));
                    let result = Json::Arr(build_completions(prog));
                    write_lsp_message(
                        &mut writer,
                        &json_obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", req_id),
                            ("result", result),
                        ]),
                    );
                }
            }
            _ => {
                if let Some(req_id) = id {
                    write_lsp_message(
                        &mut writer,
                        &json_obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", req_id),
                            ("result", Json::Null),
                        ]),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_json_roundtrip_and_diagnostics() {
        let parsed = JsonParser::new(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .parse()
            .unwrap();
        assert_eq!(parsed.get("method").and_then(Json::as_str), Some("initialize"));
        assert_eq!(parsed.get("id").and_then(Json::as_u64), Some(1));

        let ok_src = "@realtime fn gain(x: f32) -> f32 { return x * 0.5; }\nfn main() -> i32 { return 0; }\n";
        let (diags, prog) = check_document("ok.cib", ok_src);
        assert!(diags.is_empty(), "expected no diagnostics, got {:?}", diags);
        let syms = collect_symbols(prog.as_ref().unwrap());
        assert!(syms.iter().any(|s| s.name == "gain" && s.detail.contains("@realtime")));

        let bad_src = "fn main() -> i32 { var v: Vec<i32> = Vec.new(); let s = v.as_span(); v.push(1); return s.len() as i32; }\n";
        let (bad_diags, _) = check_document("bad.cib", bad_src);
        assert_eq!(bad_diags.len(), 1);
        assert_eq!(bad_diags[0].code, "E3008");
        assert_eq!(word_at(ok_src, 0, 14).as_deref(), Some("gain"));
    }
}
