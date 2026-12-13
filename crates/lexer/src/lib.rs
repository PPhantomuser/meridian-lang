use meridian_diagnostics::{Diagnostic, DiagnosticCategory, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Identifier(String),
    Number(f64),
    String(String),
    FString(String),
    Let,
    Mut,
    Print,
    If,
    Else,
    Fn,
    While,
    For,
    In,
    Break,
    Continue,
    Async,
    Await,
    Spawn,
    Macro,
    Extern,
    Unsafe,
    Import,
    Struct,
    Enum,
    Impl,
    Trait,
    Match,
    Return,
    As,
    Int(i64),
    True,
    False,
    Equal,
    EqualEqual,
    NotEqual,
    LessThan,
    LessThanEqual,
    GreaterThan,
    GreaterThanEqual,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Semicolon,
    Colon,
    Comma,
    Arrow,
    FatArrow,
    Dot,
    DotDot,
    DotDotEqual,
    Ampersand,
    Pipe,
    Bang,
    Dollar,
    Question,
    DocComment(String),
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Hash,
    EOF,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub struct Lexer<'a> {
    source: &'a str,
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    pub diagnostics: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source,
            chars: source.char_indices().peekable(),
            diagnostics: Vec::new(),
        }
    }

    pub fn next_token(&mut self) -> Token {
        loop {
            self.skip_whitespace();

            let (start, ch) = match self.chars.next() {
                Some(res) => res,
                None => {
                    return Token {
                        kind: TokenKind::EOF,
                        span: Span::new(self.source.len(), self.source.len()),
                    }
                }
            };

            match ch {
                '/' => {
                    if let Some(&(_, '/')) = self.chars.peek() {
                        self.chars.next(); // consume second '/'
                        if let Some(&(_, '/')) = self.chars.peek() {
                            self.chars.next(); // consume third '/'
                            // Four or more slashes (////) is a regular line comment, not a doc comment.
                            if !matches!(self.chars.peek(), Some(&(_, '/'))) {
                                return self.lex_doc_comment(start);
                            }
                        }
                        self.skip_line_comment();
                        continue;
                    } else if let Some(&(_, '*')) = self.chars.peek() {
                        self.skip_block_comment(start);
                        continue;
                    } else {
                        return Token { kind: TokenKind::Slash, span: Span::new(start, start + 1) };
                    }
                }
                '+' => return Token { kind: TokenKind::Plus, span: Span::new(start, start + 1) },
                '-' => {
                    if let Some(&(next_idx, '>')) = self.chars.peek() {
                        self.chars.next();
                        return Token { kind: TokenKind::Arrow, span: Span::new(start, next_idx + 1) };
                    } else {
                        return Token { kind: TokenKind::Minus, span: Span::new(start, start + 1) };
                    }
                }
                '*' => return Token { kind: TokenKind::Star, span: Span::new(start, start + 1) },
                '%' => return Token { kind: TokenKind::Percent, span: Span::new(start, start + 1) },
                ';' => return Token { kind: TokenKind::Semicolon, span: Span::new(start, start + 1) },
                ':' => return Token { kind: TokenKind::Colon, span: Span::new(start, start + 1) },
                ',' => return Token { kind: TokenKind::Comma, span: Span::new(start, start + 1) },
                '{' => return Token { kind: TokenKind::LBrace, span: Span::new(start, start + 1) },
                '}' => return Token { kind: TokenKind::RBrace, span: Span::new(start, start + 1) },
                '(' => return Token { kind: TokenKind::LParen, span: Span::new(start, start + 1) },
                ')' => return Token { kind: TokenKind::RParen, span: Span::new(start, start + 1) },
                '[' => return Token { kind: TokenKind::LBracket, span: Span::new(start, start + 1) },
                ']' => return Token { kind: TokenKind::RBracket, span: Span::new(start, start + 1) },
                '#' => return Token { kind: TokenKind::Hash, span: Span::new(start, start + 1) },
                '&' => return Token { kind: TokenKind::Ampersand, span: Span::new(start, start + 1) },
                '=' => {
                    if let Some(&(next_idx, '=')) = self.chars.peek() {
                        self.chars.next();
                        return Token { kind: TokenKind::EqualEqual, span: Span::new(start, next_idx + 1) };
                    } else if let Some(&(next_idx, '>')) = self.chars.peek() {
                        self.chars.next();
                        return Token { kind: TokenKind::FatArrow, span: Span::new(start, next_idx + 1) };
                    } else {
                        return Token { kind: TokenKind::Equal, span: Span::new(start, start + 1) };
                    }
                }
                '<' => {
                    if let Some(&(next_idx, '=')) = self.chars.peek() {
                        self.chars.next();
                        return Token { kind: TokenKind::LessThanEqual, span: Span::new(start, next_idx + 1) };
                    } else {
                        return Token { kind: TokenKind::LessThan, span: Span::new(start, start + 1) };
                    }
                }
                '>' => {
                    if let Some(&(next_idx, '=')) = self.chars.peek() {
                        self.chars.next();
                        return Token { kind: TokenKind::GreaterThanEqual, span: Span::new(start, next_idx + 1) };
                    } else {
                        return Token { kind: TokenKind::GreaterThan, span: Span::new(start, start + 1) };
                    }
                }
                '!' => {
                    if let Some(&(next_idx, '=')) = self.chars.peek() {
                        self.chars.next();
                        return Token { kind: TokenKind::NotEqual, span: Span::new(start, next_idx + 1) };
                    } else {
                        return Token { kind: TokenKind::Bang, span: Span::new(start, start + 1) };
                    }
                }
                '.' => {
                    if let Some(&(next_idx, '.')) = self.chars.peek() {
                        self.chars.next();
                        if let Some(&(next_next_idx, '=')) = self.chars.peek() {
                            self.chars.next();
                            return Token { kind: TokenKind::DotDotEqual, span: Span::new(start, next_next_idx + 1) };
                        } else {
                            return Token { kind: TokenKind::DotDot, span: Span::new(start, next_idx + 1) };
                        }
                    } else {
                        return Token { kind: TokenKind::Dot, span: Span::new(start, start + 1) };
                    }
                }
                '$' => return Token { kind: TokenKind::Dollar, span: Span::new(start, start + 1) },
                '|' => return Token { kind: TokenKind::Pipe, span: Span::new(start, start + 1) },
                '?' => return Token { kind: TokenKind::Question, span: Span::new(start, start + 1) },
                '"' => return self.lex_string(start),
                'f' if matches!(self.chars.peek(), Some(&(_, '"'))) => {
                    self.chars.next(); // consume '"'
                    let mut tok = self.lex_string(start);
                    if let TokenKind::String(s) = tok.kind {
                        tok.kind = TokenKind::FString(s);
                    }
                    return tok;
                }
                _ if ch.is_ascii_digit() => return self.lex_number(start, ch),
                _ if ch.is_alphabetic() || ch == '_' => return self.lex_identifier(start, ch),
                _ => {
                    let span = Span::new(start, start + ch.len_utf8());
                    self.diagnostics.push(Diagnostic::new(
                        format!("Unexpected character: {}", ch),
                        "MER0001".to_string(),
                        span,
                        DiagnosticCategory::Lexical,
                        None,
                    ));
                    return Token { kind: TokenKind::Error, span };
                }
            }
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(&(_, ch)) = self.chars.peek() {
            if ch.is_whitespace() {
                self.chars.next();
            } else {
                break;
            }
        }
    }

    fn skip_line_comment(&mut self) {
        while let Some(&(_, ch)) = self.chars.peek() {
            if ch == '\n' {
                break;
            }
            self.chars.next();
        }
    }

    fn lex_doc_comment(&mut self, start: usize) -> Token {
        let mut text = String::new();
        let mut end = start + 3; // "///" is 3 bytes

        while let Some(&(idx, ch)) = self.chars.peek() {
            if ch == '\n' {
                break;
            }
            text.push(ch);
            end = idx + ch.len_utf8();
            self.chars.next();
        }

        Token {
            kind: TokenKind::DocComment(text.trim().to_string()),
            span: Span::new(start, end),
        }
    }

    fn skip_block_comment(&mut self, start: usize) {
        self.chars.next(); // consume '*'
        let mut depth = 1;
        let mut end = start + 2;
        while let Some((idx, ch)) = self.chars.next() {
            end = idx + ch.len_utf8();
            if ch == '/' {
                if let Some(&(next_idx, '*')) = self.chars.peek() {
                    self.chars.next();
                    end = next_idx + 1;
                    depth += 1;
                }
            } else if ch == '*' {
                if let Some(&(next_idx, '/')) = self.chars.peek() {
                    self.chars.next();
                    end = next_idx + 1;
                    depth -= 1;
                    if depth == 0 {
                        return;
                    }
                }
            }
        }
        self.diagnostics.push(Diagnostic::new(
            "Unterminated block comment".to_string(),
            "MER0003".to_string(),
            Span::new(start, end),
            DiagnosticCategory::Lexical,
            Some("Add a closing '*/'.".to_string()),
        ));
    }

    fn lex_number(&mut self, start: usize, first: char) -> Token {
        let mut text = String::new();
        text.push(first);
        let mut end = start + first.len_utf8();

        // Check for 0x (hex), 0b (binary), 0o (octal) integer prefixes
        if first == '0' {
            if let Some(&(prefix_idx, prefix)) = self.chars.peek() {
                let radix = match prefix {
                    'x' | 'X' => Some(16),
                    'b' | 'B' => Some(2),
                    'o' | 'O' => Some(8),
                    _ => None,
                };
                if let Some(radix) = radix {
                    self.chars.next();
                    end = prefix_idx + 1;
                    let mut digits = String::new();
                    while let Some(&(idx, ch)) = self.chars.peek() {
                        if ch == '_' {
                            end = idx + 1;
                            self.chars.next();
                        } else if ch.is_digit(radix) {
                            digits.push(ch);
                            end = idx + ch.len_utf8();
                            self.chars.next();
                        } else {
                            break;
                        }
                    }
                    let span = Span::new(start, end);
                    if digits.is_empty() {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Expected digits after '0{}'", prefix),
                            "MER0004".to_string(),
                            span,
                            DiagnosticCategory::Lexical,
                            None,
                        ));
                        return Token { kind: TokenKind::Error, span };
                    }
                    return match i64::from_str_radix(&digits, radix) {
                        Ok(num) => Token { kind: TokenKind::Int(num), span },
                        Err(_) => {
                            self.diagnostics.push(Diagnostic::new(
                                "Integer literal overflows 64-bit signed range".to_string(),
                                "MER0004".to_string(),
                                span,
                                DiagnosticCategory::Lexical,
                                None,
                            ));
                            Token { kind: TokenKind::Error, span }
                        }
                    };
                }
            }
        }

        let mut is_float = false;

        while let Some(&(idx, ch)) = self.chars.peek() {
            if ch.is_ascii_digit() {
                text.push(ch);
                end = idx + ch.len_utf8();
                self.chars.next();
            } else if ch == '_' {
                end = idx + 1;
                self.chars.next();
            } else if ch == '.' && !is_float {
                let mut lookahead = self.chars.clone();
                lookahead.next(); // skip the '.'
                // Only consume '.' as a decimal point if followed by an ASCII digit
                // (preserves `0..10` ranges, `42.abs()` method calls, and `1.2.3`).
                if matches!(lookahead.peek(), Some(&(_, next_ch)) if next_ch.is_ascii_digit()) {
                    text.push(ch);
                    end = idx + ch.len_utf8();
                    self.chars.next();
                    is_float = true;
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        let span = Span::new(start, end);
        if is_float {
            match text.parse::<f64>() {
                Ok(num) if num.is_finite() => Token { kind: TokenKind::Number(num), span },
                _ => {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Invalid or overflowing float literal '{}'", text),
                        "MER0004".to_string(),
                        span,
                        DiagnosticCategory::Lexical,
                        None,
                    ));
                    Token { kind: TokenKind::Error, span }
                }
            }
        } else {
            match text.parse::<i64>() {
                Ok(num) => Token { kind: TokenKind::Int(num), span },
                Err(_) => {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Integer literal '{}' overflows 64-bit signed range", text),
                        "MER0004".to_string(),
                        span,
                        DiagnosticCategory::Lexical,
                        None,
                    ));
                    Token { kind: TokenKind::Error, span }
                }
            }
        }
    }

    fn lex_identifier(&mut self, start: usize, first: char) -> Token {
        let mut text = String::new();
        text.push(first);
        let mut end = start + first.len_utf8();

        while let Some(&(idx, ch)) = self.chars.peek() {
            if ch.is_alphanumeric() || ch == '_' {
                text.push(ch);
                end = idx + ch.len_utf8();
                self.chars.next();
            } else {
                break;
            }
        }

        let kind = match text.as_str() {
            "let" => TokenKind::Let,
            "mut" => TokenKind::Mut,
            "print" => TokenKind::Print,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "fn" => TokenKind::Fn,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "async" => TokenKind::Async,
            "await" => TokenKind::Await,
            "spawn" => TokenKind::Spawn,
            "macro" => TokenKind::Macro,
            "extern" => TokenKind::Extern,
            "unsafe" => TokenKind::Unsafe,
            "import" => TokenKind::Import,
            "struct" => TokenKind::Struct,
            "enum" => TokenKind::Enum,
            "impl" => TokenKind::Impl,
            "trait" => TokenKind::Trait,
            "match" => TokenKind::Match,
            "return" => TokenKind::Return,
            "as" => TokenKind::As,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            _ => TokenKind::Identifier(text),
        };

        Token {
            kind,
            span: Span::new(start, end),
        }
    }

    fn lex_string(&mut self, start: usize) -> Token {
        let mut text = String::new();
        let mut end = start + 1;
        let mut closed = false;

        while let Some((idx, ch)) = self.chars.next() {
            end = idx + ch.len_utf8();
            if ch == '"' {
                closed = true;
                break;
            }
            if ch == '\\' {
                match self.chars.next() {
                    Some((esc_idx, esc)) => {
                        end = esc_idx + esc.len_utf8();
                        match esc {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            'r' => text.push('\r'),
                            '\\' => text.push('\\'),
                            '"' => text.push('"'),
                            '0' => text.push('\0'),
                            other => {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Unknown escape sequence '\\{}'", other),
                                    "MER0005".to_string(),
                                    Span::new(idx, end),
                                    DiagnosticCategory::Lexical,
                                    None,
                                ));
                                text.push(other);
                            }
                        }
                    }
                    None => break,
                }
            } else {
                text.push(ch);
            }
        }

        let span = Span::new(start, end);

        if !closed {
            self.diagnostics.push(Diagnostic::new(
                "Unterminated string literal".to_string(),
                "MER0002".to_string(),
                span,
                DiagnosticCategory::Lexical,
                Some("Add a closing quote '\"'.".to_string()),
            ));
            return Token { kind: TokenKind::Error, span };
        }

        Token {
            kind: TokenKind::String(text),
            span,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lex_let() {
        let mut lexer = Lexer::new("let mut x = 42;");
        assert_eq!(lexer.next_token().kind, TokenKind::Let);
        assert_eq!(lexer.next_token().kind, TokenKind::Mut);
        assert_eq!(lexer.next_token().kind, TokenKind::Identifier("x".to_string()));
        assert_eq!(lexer.next_token().kind, TokenKind::Equal);
        assert_eq!(lexer.next_token().kind, TokenKind::Int(42));
        assert_eq!(lexer.next_token().kind, TokenKind::Semicolon);
        assert_eq!(lexer.next_token().kind, TokenKind::EOF);
        assert!(lexer.diagnostics.is_empty());
    }

    #[test]
    fn test_lex_error() {
        let mut lexer = Lexer::new("@");
        assert_eq!(lexer.next_token().kind, TokenKind::Error);
        assert_eq!(lexer.diagnostics.len(), 1);
        assert_eq!(lexer.diagnostics[0].machine_code, "MER0001");
    }

    #[test]
    fn test_lex_string_escapes_and_errors() {
        let mut lexer = Lexer::new(r#""hello\n\"world\"\t\\""#);
        assert_eq!(
            lexer.next_token().kind,
            TokenKind::String("hello\n\"world\"\t\\".to_string())
        );
        assert!(lexer.diagnostics.is_empty());

        let mut bad = Lexer::new(r#""bad\q""#);
        assert_eq!(bad.next_token().kind, TokenKind::String("badq".to_string()));
        assert_eq!(bad.diagnostics.len(), 1);
        assert_eq!(bad.diagnostics[0].machine_code, "MER0005");

        let mut unclosed = Lexer::new(r#""unclosed\"#);
        assert_eq!(unclosed.next_token().kind, TokenKind::Error);
        assert_eq!(unclosed.diagnostics[0].machine_code, "MER0002");
    }

    #[test]
    fn test_lex_numbers_dots_ranges_and_bases() {
        let mut lexer = Lexer::new("42.abs() 1.2.3 0..10 0..=5 1_000 0xFF 0b1010 0o77");
        assert_eq!(lexer.next_token().kind, TokenKind::Int(42));
        assert_eq!(lexer.next_token().kind, TokenKind::Dot);
        assert_eq!(lexer.next_token().kind, TokenKind::Identifier("abs".to_string()));
        assert_eq!(lexer.next_token().kind, TokenKind::LParen);
        assert_eq!(lexer.next_token().kind, TokenKind::RParen);

        assert_eq!(lexer.next_token().kind, TokenKind::Number(1.2));
        assert_eq!(lexer.next_token().kind, TokenKind::Dot);
        assert_eq!(lexer.next_token().kind, TokenKind::Int(3));

        assert_eq!(lexer.next_token().kind, TokenKind::Int(0));
        assert_eq!(lexer.next_token().kind, TokenKind::DotDot);
        assert_eq!(lexer.next_token().kind, TokenKind::Int(10));

        assert_eq!(lexer.next_token().kind, TokenKind::Int(0));
        assert_eq!(lexer.next_token().kind, TokenKind::DotDotEqual);
        assert_eq!(lexer.next_token().kind, TokenKind::Int(5));

        assert_eq!(lexer.next_token().kind, TokenKind::Int(1000));
        assert_eq!(lexer.next_token().kind, TokenKind::Int(255));
        assert_eq!(lexer.next_token().kind, TokenKind::Int(10));
        assert_eq!(lexer.next_token().kind, TokenKind::Int(63));
        assert_eq!(lexer.next_token().kind, TokenKind::EOF);
        assert!(lexer.diagnostics.is_empty());

        let mut overflow = Lexer::new("999999999999999999999999");
        assert_eq!(overflow.next_token().kind, TokenKind::Error);
        assert_eq!(overflow.diagnostics[0].machine_code, "MER0004");
    }

    #[test]
    fn test_lex_comments_and_doc_comments() {
        let mut lexer = Lexer::new("//// not a doc\n/// real doc\n/* outer /* inner */ */ 1");
        assert_eq!(
            lexer.next_token().kind,
            TokenKind::DocComment("real doc".to_string())
        );
        assert_eq!(lexer.next_token().kind, TokenKind::Int(1));
        assert!(lexer.diagnostics.is_empty());

        let mut unterminated = Lexer::new("/* never closed");
        assert_eq!(unterminated.next_token().kind, TokenKind::EOF);
        assert_eq!(unterminated.diagnostics.len(), 1);
        assert_eq!(unterminated.diagnostics[0].machine_code, "MER0003");

        let many_comments = "// c\n".repeat(5000) + "7";
        let mut deep = Lexer::new(&many_comments);
        assert_eq!(deep.next_token().kind, TokenKind::Int(7));
    }
}
