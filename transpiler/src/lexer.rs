use crate::diag::Diagnostic;

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Ident(String),
    Int(i128),
    TypedInt(i128, String),
    Float(f64),
    TypedFloat(f64, String),
    Char(char),
    Bool(bool),

    Let,
    Var,
    Mut,
    Brw,
    Mov,
    Fn,
    SelfKw,
    Super,
    If,
    Else,
    While,
    For,
    In,
    Break,
    Continue,
    Return,
    Struct,
    Trait,
    Impl,
    Enum,
    Const,
    Destroy,
    Import,
    Pub,
    Inline,
    Some,
    Nil,
    Ok,
    Err,
    As,
    OrElse,
    Defer,
    Match,
    Extern,

    I8,
    I16,
    I32,
    I64,
    Isize,
    U8,
    U16,
    U32,
    U64,
    Usize,
    F32,
    F64,
    BoolTy,
    CharTy,
    StrTy,
    RawPtr,

    Str(String),
    FStr(String),
    RawBody(String),

    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Colon,
    Dot,
    DotDot,
    DotDotEq,
    Arrow,
    FatArrow,
    At,
    Question,
    Eq,
    EqEq,
    Bang,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Plus,
    Minus,
    Star,
    StarStar,
    Slash,
    Percent,
    AndAnd,
    OrOr,
    And,
    Or,
    Caret,
    Shl,
    Shr,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AndEq,
    OrEq,
    CaretEq,
    ShlEq,
    ShrEq,

    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spanned {
    pub token: Token,
    pub line: usize,
    pub col: usize,
    pub offset: usize,
}

pub struct Lexer<'a> {
    file: &'a str,
    src: &'a str,
    pos: usize,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(file: &'a str, src: &'a str) -> Self {
        Self {
            file,
            src,
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    fn err(&self, line: usize, col: usize, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.file, line, col, "E1001", message)
    }

    fn byte(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn peek(&self, offset: usize) -> Option<u8> {
        self.src.as_bytes().get(self.pos + offset).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.byte()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    fn skip_trivia(&mut self) -> Result<(), Diagnostic> {
        loop {
            match self.byte() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => {
                    self.bump();
                }
                Some(b'/') if self.peek(1) == Some(b'/') => {
                    while let Some(b) = self.byte() {
                        if b == b'\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                Some(b'/') if self.peek(1) == Some(b'*') => {
                    let (line, col) = (self.line, self.col);
                    self.bump();
                    self.bump();
                    let mut closed = false;
                    while let Some(b) = self.byte() {
                        if b == b'*' && self.peek(1) == Some(b'/') {
                            self.bump();
                            self.bump();
                            closed = true;
                            break;
                        }
                        self.bump();
                    }
                    if !closed {
                        return Err(self.err(line, col, "unterminated block comment"));
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn number(&mut self, line: usize, col: usize) -> Result<Token, Diagnostic> {
        let start = self.pos;
        if self.byte() == Some(b'0') && matches!(self.peek(1), Some(b'x' | b'X')) {
            self.bump();
            self.bump();
            let mut digits = String::new();
            while let Some(b) = self.byte() {
                if b == b'_' {
                    self.bump();
                } else if b.is_ascii_hexdigit() {
                    digits.push(b as char);
                    self.bump();
                } else {
                    break;
                }
            }
            if digits.is_empty() {
                return Err(self.err(line, col, "invalid hex literal"));
            }
            let val = u64::from_str_radix(&digits, 16)
                .map_err(|_| self.err(line, col, "integer literal out of range"))?
                as i128;
            return match self.read_num_suffix(false, line, col)? {
                Some(ty) => Ok(Token::TypedInt(val, ty)),
                None => Ok(Token::Int(val)),
            };
        }
        if self.byte() == Some(b'0') && matches!(self.peek(1), Some(b'b' | b'B')) {
            self.bump();
            self.bump();
            let mut digits = String::new();
            while let Some(b) = self.byte() {
                if b == b'_' {
                    self.bump();
                } else if matches!(b, b'0' | b'1') {
                    digits.push(b as char);
                    self.bump();
                } else {
                    break;
                }
            }
            if digits.is_empty() {
                return Err(self.err(line, col, "invalid binary literal"));
            }
            let val = u64::from_str_radix(&digits, 2)
                .map_err(|_| self.err(line, col, "integer literal out of range"))?
                as i128;
            return match self.read_num_suffix(false, line, col)? {
                Some(ty) => Ok(Token::TypedInt(val, ty)),
                None => Ok(Token::Int(val)),
            };
        }

        let mut int_buf = String::new();
        while let Some(b) = self.byte() {
            if b == b'_' {
                self.bump();
            } else if b.is_ascii_digit() {
                int_buf.push(b as char);
                self.bump();
            } else {
                break;
            }
        }
        if self.byte() == Some(b'.') && matches!(self.peek(1), Some(b'0'..=b'9')) {
            self.bump();
            let mut frac_buf = String::new();
            while let Some(b) = self.byte() {
                if b == b'_' {
                    self.bump();
                } else if b.is_ascii_digit() {
                    frac_buf.push(b as char);
                    self.bump();
                } else {
                    break;
                }
            }
            let text = format!("{}.{}", int_buf, frac_buf);
            let _ = start;
            match text.parse::<f64>() {
                Ok(v) => match self.read_num_suffix(true, line, col)? {
                    Some(ty) => Ok(Token::TypedFloat(v, ty)),
                    None => Ok(Token::Float(v)),
                },
                Err(_) => Err(self.err(line, col, "invalid float literal")),
            }
        } else {
            match int_buf.parse::<u64>() {
                Ok(v) => match self.read_num_suffix(false, line, col)? {
                    Some(ty) => Ok(Token::TypedInt(v as i128, ty)),
                    None => Ok(Token::Int(v as i128)),
                },
                Err(_) => Err(self.err(line, col, "integer literal out of range")),
            }
        }
    }

    fn read_num_suffix(
        &mut self,
        is_float: bool,
        line: usize,
        col: usize,
    ) -> Result<Option<String>, Diagnostic> {
        let preceded_by_underscore = self.pos > 0 && self.src.as_bytes()[self.pos - 1] == b'_';
        if !preceded_by_underscore {
            return Ok(None);
        }
        if !matches!(self.byte(), Some(b'i' | b'u' | b'f')) {
            return Ok(None);
        }
        let s_start = self.pos;
        while matches!(self.byte(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')) {
            self.bump();
        }
        let suffix = &self.src[s_start..self.pos];
        let is_int_ty = matches!(
            suffix,
            "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64" | "usize"
        );
        let is_float_ty = matches!(suffix, "f32" | "f64");
        if is_float && is_int_ty {
            return Err(self.err(
                line,
                col,
                format!(
                    "float literal cannot have integer suffix '_{}'; use 'as {}' for lossy cast",
                    suffix, suffix
                ),
            ));
        }
        if is_int_ty || is_float_ty {
            Ok(Some(suffix.to_string()))
        } else {
            Err(self.err(line, col, format!("invalid numeric suffix '_{}'", suffix)))
        }
    }

    fn ident_or_keyword(&mut self) -> Token {
        let start = self.pos;
        while matches!(self.byte(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')) {
            self.bump();
        }
        let word = &self.src[start..self.pos];
        match word {
            "let" => Token::Let,
            "var" => Token::Var,
            "mut" => Token::Mut,
            "brw" => Token::Brw,
            "mov" => Token::Mov,
            "fn" => Token::Fn,
            "self" => Token::SelfKw,
            "super" => Token::Super,
            "if" => Token::If,
            "else" => Token::Else,
            "while" => Token::While,
            "for" => Token::For,
            "in" => Token::In,
            "break" => Token::Break,
            "continue" => Token::Continue,
            "return" => Token::Return,
            "struct" => Token::Struct,
            "trait" => Token::Trait,
            "impl" => Token::Impl,
            "enum" => Token::Enum,
            "const" => Token::Const,
            "destroy" => Token::Destroy,
            "import" => Token::Import,
            "pub" => Token::Pub,
            "extern" => Token::Extern,
            "inline" => Token::Inline,
            "some" => Token::Some,
            "nil" => Token::Nil,
            "ok" => Token::Ok,
            "err" => Token::Err,
            "as" => Token::As,
            "orelse" => Token::OrElse,
            "defer" => Token::Defer,
            "match" => Token::Match,
            "true" => Token::Bool(true),
            "false" => Token::Bool(false),
            "i8" => Token::I8,
            "i16" => Token::I16,
            "i32" => Token::I32,
            "i64" => Token::I64,
            "isize" => Token::Isize,
            "u8" => Token::U8,
            "u16" => Token::U16,
            "u32" => Token::U32,
            "u64" => Token::U64,
            "usize" => Token::Usize,
            "f32" => Token::F32,
            "f64" => Token::F64,
            "bool" => Token::BoolTy,
            "char" => Token::CharTy,
            "str" => Token::StrTy,
            "rawptr" => Token::RawPtr,
            _ => Token::Ident(word.to_string()),
        }
    }

    fn char_lit(&mut self, line: usize, col: usize) -> Result<Token, Diagnostic> {
        self.bump(); // opening '
        let ch = match self.src[self.pos..].chars().next() {
            Some('\\') => {
                self.bump();
                match self.bump() {
                    Some(b'n') => '\n',
                    Some(b't') => '\t',
                    Some(b'r') => '\r',
                    Some(b'0') => '\0',
                    Some(b'\\') => '\\',
                    Some(b'\'') => '\'',
                    _ => return Err(self.err(line, col, "invalid char escape")),
                }
            }
            Some(c) => {
                for _ in 0..c.len_utf8() {
                    self.bump();
                }
                c
            }
            None => return Err(self.err(line, col, "unterminated char literal")),
        };
        if self.byte() != Some(b'\'') {
            return Err(self.err(line, col, "unterminated char literal"));
        }
        self.bump();
        Ok(Token::Char(ch))
    }

    fn str_lit(&mut self, line: usize, col: usize) -> Result<Token, Diagnostic> {
        self.bump(); // opening "
        let mut out = String::new();
        loop {
            match self.src[self.pos..].chars().next() {
                None => return Err(self.err(line, col, "unterminated string literal")),
                Some('"') => {
                    self.bump();
                    return Ok(Token::Str(out));
                }
                Some('\\') => {
                    self.bump();
                    let esc = match self.bump() {
                        Some(b'n') => '\n',
                        Some(b't') => '\t',
                        Some(b'r') => '\r',
                        Some(b'0') => '\0',
                        Some(b'\\') => '\\',
                        Some(b'\'') => '\'',
                        Some(b'"') => '"',
                        _ => return Err(self.err(line, col, "invalid string escape")),
                    };
                    out.push(esc);
                }
                Some(c) => {
                    for _ in 0..c.len_utf8() {
                        self.bump();
                    }
                    out.push(c);
                }
            }
        }
    }

    fn punct(&mut self, line: usize, col: usize) -> Result<Token, Diagnostic> {
        let triple = (self.byte(), self.peek(1), self.peek(2));
        let three = match triple {
            (Some(b'.'), Some(b'.'), Some(b'=')) => Some(Token::DotDotEq),
            (Some(b'<'), Some(b'<'), Some(b'=')) => Some(Token::ShlEq),
            (Some(b'>'), Some(b'>'), Some(b'=')) => Some(Token::ShrEq),
            _ => None,
        };
        if let Some(token) = three {
            self.bump();
            self.bump();
            self.bump();
            return Ok(token);
        }
        let pair = (self.byte(), self.peek(1));
        let two = match pair {
            (Some(b'.'), Some(b'.')) => Some(Token::DotDot),
            (Some(b'-'), Some(b'>')) => Some(Token::Arrow),
            (Some(b'='), Some(b'=')) => Some(Token::EqEq),
            (Some(b'='), Some(b'>')) => Some(Token::FatArrow),
            (Some(b'!'), Some(b'=')) => Some(Token::BangEq),
            (Some(b'<'), Some(b'=')) => Some(Token::LtEq),
            (Some(b'>'), Some(b'=')) => Some(Token::GtEq),
            (Some(b'&'), Some(b'&')) => Some(Token::AndAnd),
            (Some(b'|'), Some(b'|')) => Some(Token::OrOr),
            (Some(b'<'), Some(b'<')) => Some(Token::Shl),
            (Some(b'>'), Some(b'>')) => Some(Token::Shr),
            (Some(b'*'), Some(b'*')) => Some(Token::StarStar),
            (Some(b'+'), Some(b'=')) => Some(Token::PlusEq),
            (Some(b'-'), Some(b'=')) => Some(Token::MinusEq),
            (Some(b'*'), Some(b'=')) => Some(Token::StarEq),
            (Some(b'/'), Some(b'=')) => Some(Token::SlashEq),
            (Some(b'%'), Some(b'=')) => Some(Token::PercentEq),
            (Some(b'&'), Some(b'=')) => Some(Token::AndEq),
            (Some(b'|'), Some(b'=')) => Some(Token::OrEq),
            (Some(b'^'), Some(b'=')) => Some(Token::CaretEq),
            _ => None,
        };
        if let Some(token) = two {
            self.bump();
            self.bump();
            return Ok(token);
        }
        let one = match self.byte() {
            Some(b'(') => Token::LParen,
            Some(b')') => Token::RParen,
            Some(b'{') => Token::LBrace,
            Some(b'}') => Token::RBrace,
            Some(b'[') => Token::LBracket,
            Some(b']') => Token::RBracket,
            Some(b';') => Token::Semi,
            Some(b',') => Token::Comma,
            Some(b':') => Token::Colon,
            Some(b'.') => Token::Dot,
            Some(b'@') => Token::At,
            Some(b'?') => Token::Question,
            Some(b'=') => Token::Eq,
            Some(b'!') => Token::Bang,
            Some(b'<') => Token::Lt,
            Some(b'>') => Token::Gt,
            Some(b'+') => Token::Plus,
            Some(b'-') => Token::Minus,
            Some(b'*') => Token::Star,
            Some(b'/') => Token::Slash,
            Some(b'%') => Token::Percent,
            Some(b'&') => Token::And,
            Some(b'|') => Token::Or,
            Some(b'^') => Token::Caret,
            _ => {
                let ch = self.src[self.pos..].chars().next().unwrap();
                return Err(self.err(line, col, format!("unexpected character '{}'", ch)));
            }
        };
        self.bump();
        Ok(one)
    }

    pub fn tokenize(mut self) -> Result<Vec<Spanned>, Diagnostic> {
        let mut out: Vec<Spanned> = Vec::new();
        let mut waiting_for_raw_brace = false;
        let mut raw_paren_depth = 0usize;
        loop {
            self.skip_trivia()?;
            let (line, col, offset) = (self.line, self.col, self.pos);
            if waiting_for_raw_brace && raw_paren_depth == 0 && self.byte() == Some(b'{') {
                let end = scan_raw_block(self.src, self.pos)
                    .ok_or_else(|| self.err(line, col, "unterminated @raw block"))?;
                let body = self.src[self.pos..end].to_string();
                while self.pos < end {
                    self.bump();
                }
                out.push(Spanned {
                    token: Token::RawBody(body),
                    line,
                    col,
                    offset,
                });
                waiting_for_raw_brace = false;
                continue;
            }
            let token = match self.byte() {
                None => Token::Eof,
                Some(b'f') if self.peek(1) == Some(b'"') => {
                    self.bump(); // 'f'
                    match self.str_lit(line, col)? {
                        Token::Str(s) => Token::FStr(s),
                        _ => unreachable!(),
                    }
                }
                Some(b'0'..=b'9') => self.number(line, col)?,
                Some(b'a'..=b'z' | b'A'..=b'Z' | b'_') => self.ident_or_keyword(),
                Some(b'\'') => self.char_lit(line, col)?,
                Some(b'"') => self.str_lit(line, col)?,
                _ => self.punct(line, col)?,
            };
            if waiting_for_raw_brace {
                match token {
                    Token::LParen => raw_paren_depth += 1,
                    Token::RParen => raw_paren_depth = raw_paren_depth.saturating_sub(1),
                    _ => {}
                }
            } else if matches!(token, Token::Ident(ref s) if s == "raw")
                && matches!(out.last().map(|s| &s.token), Some(Token::At))
            {
                waiting_for_raw_brace = true;
                raw_paren_depth = 0;
            }
            let is_eof = token == Token::Eof;
            out.push(Spanned {
                token,
                line,
                col,
                offset,
            });
            if is_eof {
                break;
            }
        }
        Ok(out)
    }
}

/// Scans a balanced `{ ... }` raw C++11 block starting at `open_brace`,
/// ignoring braces inside C++ line/block comments and string/char literals.
/// Returns the byte index immediately after the matching `}`.
#[allow(dead_code)]
pub fn scan_raw_block(src: &str, open_brace: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    if bytes.get(open_brace) != Some(&b'{') {
        return None;
    }
    let mut i = open_brace + 1;
    let mut depth = 1usize;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                let mut closed = false;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return None;
                }
            }
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'\'' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'\'' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => i += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(src: &str) -> Vec<Token> {
        Lexer::new("test.cib", src)
            .tokenize()
            .unwrap()
            .into_iter()
            .map(|s| s.token)
            .collect()
    }

    #[test]
    fn binding_and_number() {
        assert_eq!(
            tokens("let x = 10;"),
            vec![Token::Let, Token::Ident("x".into()), Token::Eq, Token::Int(10), Token::Semi, Token::Eof]
        );
    }

    #[test]
    fn range_and_cast() {
        assert_eq!(
            tokens("for i in 0..n { let y = 1.5 as i32; }"),
            vec![
                Token::For, Token::Ident("i".into()), Token::In,
                Token::Int(0), Token::DotDot, Token::Ident("n".into()),
                Token::LBrace, Token::Let, Token::Ident("y".into()), Token::Eq,
                Token::Float(1.5), Token::As, Token::I32, Token::Semi,
                Token::RBrace, Token::Eof,
            ]
        );
    }

    #[test]
    fn comments_and_copy_attr() {
        assert_eq!(
            tokens("// line\n@copy struct S { /* block */ x: i32 }"),
            vec![
                Token::At, Token::Ident("copy".into()), Token::Struct,
                Token::Ident("S".into()), Token::LBrace,
                Token::Ident("x".into()), Token::Colon, Token::I32,
                Token::RBrace, Token::Eof,
            ]
        );
    }

    #[test]
    fn char_escapes() {
        assert_eq!(
            tokens("'\\n' '\\'' '\\0'"),
            vec![Token::Char('\n'), Token::Char('\''), Token::Char('\0'), Token::Eof]
        );
    }

    #[test]
    fn unterminated_block_comment_is_e1001() {
        let err = Lexer::new("test.cib", "let x = 1; /* oops").tokenize().unwrap_err();
        assert_eq!(err.code, "E1001");
        assert_eq!(err.line, 1);
        assert_eq!(err.col, 12);
    }

    #[test]
    fn new_keywords_types_and_brackets() {
        assert_eq!(
            tokens("import foo; enum E { A } const N: usize = 3; var a: [3]i32; destroy {} inline fn f(x: str, p: rawptr) -> isize {}"),
            vec![
                Token::Import, Token::Ident("foo".into()), Token::Semi,
                Token::Enum, Token::Ident("E".into()), Token::LBrace, Token::Ident("A".into()), Token::RBrace,
                Token::Const, Token::Ident("N".into()), Token::Colon, Token::Usize, Token::Eq, Token::Int(3), Token::Semi,
                Token::Var, Token::Ident("a".into()), Token::Colon, Token::LBracket, Token::Int(3), Token::RBracket, Token::I32, Token::Semi,
                Token::Destroy, Token::LBrace, Token::RBrace,
                Token::Inline, Token::Fn, Token::Ident("f".into()),
                Token::LParen, Token::Ident("x".into()), Token::Colon, Token::StrTy, Token::Comma,
                Token::Ident("p".into()), Token::Colon, Token::RawPtr, Token::RParen,
                Token::Arrow, Token::Isize, Token::LBrace, Token::RBrace, Token::Eof,
            ]
        );
    }

    #[test]
    fn hex_bin_underscore_and_string_literals() {
        assert_eq!(
            tokens("0xFF 0b1010 1_000 \"hi\\n\""),
            vec![
                Token::Int(0xFF),
                Token::Int(0b1010),
                Token::Int(1000),
                Token::Str("hi\n".into()),
                Token::Eof,
            ]
        );
    }

    #[test]
    fn raw_block_scanner_ignores_strings_and_comments() {
        let src = "{ /* } */ // }\nconst char* s = \"}\"; if (1) { } } tail";
        let end = scan_raw_block(src, 0).unwrap();
        assert_eq!(&src[end..], " tail");
    }
}
