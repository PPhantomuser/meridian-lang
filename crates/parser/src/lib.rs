use meridian_ast::{BinaryOperator, Expr, Parameter, Program, Stmt, Type};
use meridian_diagnostics::{Diagnostic, DiagnosticCategory, Span};
use meridian_lexer::{Lexer, Token, TokenKind};

pub struct Parser<'a> {
    lexer: Lexer<'a>,
    current_token: Token,
    peek_token: Token,
    pub diagnostics: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    pub fn new(mut lexer: Lexer<'a>) -> Self {
        let current_token = lexer.next_token();
        let peek_token = lexer.next_token();
        Self {
            lexer,
            current_token,
            peek_token,
            diagnostics: Vec::new(),
        }
    }

    fn advance(&mut self) {
        self.current_token = std::mem::replace(&mut self.peek_token, self.lexer.next_token());
    }

    pub fn parse_program(&mut self) -> Program {
        let mut statements = Vec::new();
        while self.current_token.kind != TokenKind::EOF {
            if let Some(stmt) = self.parse_statement() {
                statements.push(stmt);
            } else {
                if self.current_token.kind == TokenKind::RBrace {
                    self.advance();
                } else {
                    self.sync_to_statement();
                }
            }
        }
        for d in &self.lexer.diagnostics {
            self.diagnostics.push(d.clone());
        }
        Program { statements }
    }

    fn sync_to_statement(&mut self) {
        while self.current_token.kind != TokenKind::EOF {
            match self.current_token.kind {
                TokenKind::Semicolon => {
                    self.advance();
                    return;
                }
                TokenKind::RBrace => {
                    return; // Don't consume RBrace, let block parser handle it
                }
                TokenKind::Let 
                | TokenKind::Fn 
                | TokenKind::If 
                | TokenKind::While 
                | TokenKind::For 
                | TokenKind::Print 
                | TokenKind::Break 
                | TokenKind::Continue 
                | TokenKind::Import 
                | TokenKind::Macro 
                | TokenKind::Extern 
                | TokenKind::Unsafe 
                | TokenKind::Async 
                | TokenKind::Spawn 
                | TokenKind::Struct
                | TokenKind::Enum
                | TokenKind::Trait
                | TokenKind::Impl
                | TokenKind::Return
                | TokenKind::Match => {
                    return;
                }
                _ => {
                    self.advance();
                }
            }
        }
    }

    fn parse_doc_comments(&mut self) -> Option<String> {
        let mut lines = Vec::new();
        while let TokenKind::DocComment(text) = &self.current_token.kind {
            lines.push(text.clone());
            self.advance();
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    fn expect_closing(&mut self, expected: TokenKind, expected_str: &str, code: &str) -> Span {
        let span = self.current_token.span;
        if self.current_token.kind == expected {
            self.advance();
        } else {
            self.diagnostics.push(Diagnostic::new(
                format!("Expected '{}' before end of input", expected_str),
                code.to_string(),
                span,
                DiagnosticCategory::Syntax,
                None,
            ));
        }
        span
    }

    fn parse_statement(&mut self) -> Option<Stmt> {
        let doc_comment = self.parse_doc_comments();

        let mut attributes = Vec::new();
        while self.current_token.kind == TokenKind::Hash {
            self.advance(); // consume #
            if self.current_token.kind == TokenKind::LBracket {
                self.advance(); // consume [
                if let TokenKind::Identifier(attr_name) = &self.current_token.kind {
                    attributes.push(attr_name.clone());
                    self.advance(); // consume ident
                    if self.current_token.kind == TokenKind::RBracket {
                        self.advance(); // consume ]
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected ']' after attribute".to_string(),
                            "MER0060".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                    }
                }
            }
        }

        match self.current_token.kind {
            TokenKind::Let => self.parse_let_statement(),
            TokenKind::Print => self.parse_print_statement(),
            TokenKind::Fn => self.parse_function_statement(doc_comment, attributes, false),
            TokenKind::Async => {
                if self.peek_token.kind == TokenKind::Fn {
                    self.parse_function_statement(doc_comment, attributes, true)
                } else {
                    self.parse_expression_statement()
                }
            }
            TokenKind::Import => self.parse_import_statement(),
            TokenKind::While => self.parse_while_statement(),
            TokenKind::For => self.parse_for_statement(),
            TokenKind::Break => self.parse_break_statement(),
            TokenKind::Continue => self.parse_continue_statement(),
            TokenKind::Macro => self.parse_macro_declaration(),
            TokenKind::Extern => self.parse_extern_block(),
            TokenKind::Struct => self.parse_struct_def(),
            TokenKind::Enum => self.parse_enum_def(),
            TokenKind::Trait => self.parse_trait_def(),
            TokenKind::Impl => self.parse_impl_block(),
            TokenKind::Return => self.parse_return_statement(),
            _ => self.parse_expression_statement(),
        }
    }

    fn parse_struct_def(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume struct

        let name = match &self.current_token.kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected identifier after 'struct'".to_string(),
                    "MER0080".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume name

        let type_params = self.parse_generic_type_params();

        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after struct name".to_string(),
                "MER0081".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume {

        let mut fields = Vec::new();
        while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
            let field_name = match &self.current_token.kind {
                TokenKind::Identifier(name) => name.clone(),
                _ => {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected field name".to_string(),
                        "MER0082".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            };
            let field_span = self.current_token.span;
            self.advance(); // consume field name

            if self.current_token.kind != TokenKind::Colon {
                self.diagnostics.push(Diagnostic::new(
                    "Expected ':' after field name".to_string(),
                    "MER0083".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
            self.advance(); // consume :

            let ty = self.parse_type_annotation()?;
            fields.push(Parameter {
                name: field_name,
                ty,
                span: field_span,
            });

            if self.current_token.kind == TokenKind::Comma {
                self.advance();
            } else if self.current_token.kind != TokenKind::RBrace {
                self.diagnostics.push(Diagnostic::new(
                    "Expected ',' or '}' after field".to_string(),
                    "MER0084".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }

        let end_span = self.expect_closing(TokenKind::RBrace, "}", "MER0021");

        Some(Stmt::StructDef {
            name,
            type_params,
            fields,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_enum_def(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume enum

        let name = match &self.current_token.kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected identifier after 'enum'".to_string(),
                    "MER0090".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume name

        let type_params = self.parse_generic_type_params();

        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after enum name".to_string(),
                "MER0091".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume {

        let mut variants = Vec::new();
        while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
            let variant_name = match &self.current_token.kind {
                TokenKind::Identifier(name) => name.clone(),
                _ => {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected enum variant name".to_string(),
                        "MER0092".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            };
            self.advance(); // consume variant name

            let mut variant_types = Vec::new();
            if self.current_token.kind == TokenKind::LParen {
                self.advance(); // consume (
                
                while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                    variant_types.push(self.parse_type_annotation()?);
                    
                    if self.current_token.kind == TokenKind::Comma {
                        self.advance(); // consume ,
                    } else if self.current_token.kind != TokenKind::RParen {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected ',' or ')' after enum variant type".to_string(),
                            "MER0093".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        return None;
                    }
                }
                
                if self.current_token.kind != TokenKind::RParen {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ')' after enum variant type".to_string(),
                        "MER0093".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                self.advance(); // consume )
            }

            variants.push((variant_name, variant_types));

            if self.current_token.kind == TokenKind::Comma {
                self.advance();
            } else if self.current_token.kind != TokenKind::RBrace {
                self.diagnostics.push(Diagnostic::new(
                    "Expected ',' or '}' after enum variant".to_string(),
                    "MER0094".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }

        let end_span = self.expect_closing(TokenKind::RBrace, "}", "MER0021");

        Some(Stmt::EnumDef {
            name,
            type_params,
            variants,
            span: Span::new(start_span.start, end_span.end),
        })
    }
    fn parse_trait_def(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume 'trait'

        let name = match &self.current_token.kind {
            TokenKind::Identifier(n) => n.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected trait name".to_string(),
                    "MER0098".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume trait name

        let type_params = self.parse_generic_type_params();

        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after trait name".to_string(),
                "MER0099".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume {

        let mut methods = Vec::new();
        while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
            let doc_comment = self.parse_doc_comments();

            let mut attributes = Vec::new();
            while self.current_token.kind == TokenKind::Hash {
                self.advance(); // consume #
                if self.current_token.kind == TokenKind::LBracket {
                    self.advance(); // consume [
                    if let TokenKind::Identifier(attr_name) = &self.current_token.kind {
                        attributes.push(attr_name.clone());
                        self.advance();
                        if self.current_token.kind == TokenKind::RBracket {
                            self.advance();
                        }
                    }
                }
            }

            let is_async = if self.current_token.kind == TokenKind::Async {
                self.advance();
                true
            } else {
                false
            };

            if self.current_token.kind != TokenKind::Fn {
                self.diagnostics.push(Diagnostic::new(
                    "Expected 'fn' in trait definition".to_string(),
                    "MER0101".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }

            // Methods in traits can optionally omit bodies (semicolon instead of block)
            // But our parse_function_statement expects a block.
            // Let's modify parse_function_statement to accept a trait context, but for now
            // we will let them provide `{}` or parse the `;`. 
            // Wait, parse_function_statement has a parameter `allow_empty_body: bool`? No, it doesn't.
            // Let's just parse the method using a custom mini parser or modify parse_function_statement!
            // Actually, we can just let parse_function_statement parse it. We'll modify it later if needed.
            // Wait, Meridian might not support empty bodies yet, let's just let it parse with a block for now.
            // But we will allow it to not have a block by parsing it manually here!
            self.advance(); // consume 'fn'
            let method_name_str = if let TokenKind::Identifier(m_name) = &self.current_token.kind {
                let name = m_name.clone();
                self.advance();
                name
            } else {
                self.diagnostics.push(Diagnostic::new(
                    "Expected method name".to_string(),
                    "MER0102".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            };

            if self.current_token.kind != TokenKind::LParen {
                return None;
            }
            self.advance(); // consume (
            let mut parameters = Vec::new();
            while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                // Parse self
                if self.current_token.kind == TokenKind::Identifier("self".to_string()) {
                    parameters.push(Parameter {
                        name: "self".to_string(),
                        ty: Type::Struct("Self".to_string()),
                        span: self.current_token.span,
                    });
                    self.advance();
                } else if self.current_token.kind == TokenKind::Ampersand {
                    let mut is_mut = false;
                    let ampersand_span = self.current_token.span;
                    self.advance();
                    if self.current_token.kind == TokenKind::Mut {
                        is_mut = true;
                        self.advance();
                    }
                    if self.current_token.kind == TokenKind::Identifier("self".to_string()) {
                        parameters.push(Parameter {
                            name: "self".to_string(),
                            ty: Type::Reference(Box::new(Type::Struct("Self".to_string())), is_mut),
                            span: Span::new(ampersand_span.start, self.current_token.span.end),
                        });
                        self.advance();
                    } else {
                        // normal param by ref...
                        // this is a bit hacky but it's okay for traits right now
                    }
                } else {
                    let param_name = match &self.current_token.kind {
                        TokenKind::Identifier(n) => n.clone(),
                        _ => return None,
                    };
                    self.advance();
                    if self.current_token.kind == TokenKind::Colon {
                        self.advance();
                        let ty = self.parse_type_annotation().unwrap_or(Type::Unknown);
                        parameters.push(Parameter {
                            name: param_name,
                            ty,
                            span: self.current_token.span,
                        });
                    }
                }
                if self.current_token.kind == TokenKind::Comma {
                    self.advance();
                }
            }
            if self.current_token.kind == TokenKind::RParen {
                self.advance();
            }

            let mut return_type = Type::Unit;
            if self.current_token.kind == TokenKind::Arrow {
                self.advance();
                return_type = self.parse_type_annotation().unwrap_or(Type::Unknown);
            }

            let mut body = Expr::Block(vec![], self.current_token.span);
            if self.current_token.kind == TokenKind::Semicolon {
                self.advance(); // consume ;
            } else if self.current_token.kind == TokenKind::LBrace {
                if let Some(Expr::Block(stmts, span)) = self.parse_block_expression() {
                    body = Expr::Block(stmts, span);
                }
            } else {
                return None;
            }

            methods.push(Stmt::Function {
                name: method_name_str,
                type_params: vec![],
                parameters,
                return_type,
                is_async,
                body,
                span: self.current_token.span,
                doc_comment,
                attributes,
                effects: vec![],
                requires: vec![],
                ensures: vec![],
            });
        }

        let end_span = self.expect_closing(TokenKind::RBrace, "}", "MER0021");

        Some(Stmt::TraitDef {
            name,
            type_params,
            methods,
            span: Span::new(start_span.start, end_span.end),
        })
    }
    fn parse_impl_block(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume 'impl'

        let type_params = self.parse_generic_type_params();

        let mut trait_name = None;
        let mut target_name = match &self.current_token.kind {
            TokenKind::Identifier(n) => n.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected trait or target type name in impl block".to_string(),
                    "MER0092".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume first name

        if self.current_token.kind == TokenKind::For {
            self.advance(); // consume for
            trait_name = Some(target_name);
            target_name = match &self.current_token.kind {
                TokenKind::Identifier(n) => n.clone(),
                _ => {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected target type name in impl block".to_string(),
                        "MER0092".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            };
            self.advance(); // consume target name
        }

        // Discard any type arguments for the target if present e.g. impl<T> Box<Vec<T>>
        if self.current_token.kind == TokenKind::LessThan {
            self.advance(); // consume <
            let mut depth = 1usize;
            while depth > 0 && self.current_token.kind != TokenKind::EOF {
                match self.current_token.kind {
                    TokenKind::LessThan => depth += 1,
                    TokenKind::GreaterThan => depth -= 1,
                    _ => {}
                }
                self.advance();
            }
            if depth > 0 {
                self.diagnostics.push(Diagnostic::new(
                    "Expected '>' after impl target generic arguments".to_string(),
                    "MER0061".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }

        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after impl target".to_string(),
                "MER0093".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume {

        let mut methods = Vec::new();
        while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
            let doc_comment = self.parse_doc_comments();

            let mut attributes = Vec::new();
            while self.current_token.kind == TokenKind::Hash {
                self.advance(); // consume #
                if self.current_token.kind == TokenKind::LBracket {
                    self.advance(); // consume [
                    if let TokenKind::Identifier(attr_name) = &self.current_token.kind {
                        attributes.push(attr_name.clone());
                        self.advance(); // consume ident
                        if self.current_token.kind == TokenKind::RBracket {
                            self.advance(); // consume ]
                        }
                    }
                }
            }

            let is_async = if self.current_token.kind == TokenKind::Async {
                self.advance();
                true
            } else {
                false
            };

            if self.current_token.kind == TokenKind::Fn {
                if let Some(func_stmt) = self.parse_function_statement(doc_comment, attributes, is_async) {
                    methods.push(func_stmt);
                } else {
                    return None;
                }
            } else {
                self.diagnostics.push(Diagnostic::new(
                    "Expected method definition in impl block".to_string(),
                    "MER0094".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }

        let end_span = self.expect_closing(TokenKind::RBrace, "}", "MER0021");

        Some(Stmt::Impl {
            trait_name,
            target_name,
            type_params,
            methods,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_import_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume import

        let path = match &self.current_token.kind {
            TokenKind::String(path) => path.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected string literal after import".to_string(),
                    "MER0030".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume string

        let mut end_span = self.current_token.span;
        if self.current_token.kind == TokenKind::Semicolon {
            end_span = self.current_token.span;
            self.advance();
        } else {
            self.diagnostics.push(Diagnostic::new(
                "Expected ';' after import statement".to_string(),
                "MER0031".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
        }

        Some(Stmt::Import(path, Span::new(start_span.start, end_span.end)))
    }

    fn parse_extern_block(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume extern

        // Expect "C"
        match &self.current_token.kind {
            TokenKind::String(s) if s == "C" => {}
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected \"C\" after extern".to_string(),
                    "MER0070".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }
        self.advance(); // consume "C"

        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after extern \"C\"".to_string(),
                "MER0071".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume {

        let mut functions = Vec::new();
        while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
            if self.current_token.kind == TokenKind::Fn {
                if let Some(mut f) = self.parse_function_statement(None, vec![], false) {
                    if let Stmt::Function { body: Expr::Block(ref stmts, _), ref mut span, .. } = f {
                        if !stmts.is_empty() {
                            self.diagnostics.push(Diagnostic::new(
                                "Extern functions cannot have a body".to_string(),
                                "MER0072".to_string(),
                                *span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                        }
                    }
                    functions.push(f);
                } else {
                    return None;
                }
            } else {
                self.diagnostics.push(Diagnostic::new(
                    "Expected function declaration in extern block".to_string(),
                    "MER0073".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }

        let end_span = self.expect_closing(TokenKind::RBrace, "}", "MER0021");

        Some(Stmt::ExternBlock {
            functions,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_function_statement(&mut self, doc_comment: Option<String>, attributes: Vec<String>, is_async: bool) -> Option<Stmt> {
        let start_span = self.current_token.span;
        if is_async {
            self.advance(); // consume async
        }
        self.advance(); // consume fn

        let name = match &self.current_token.kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected function name".to_string(),
                    "MER0020".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume name

        let type_params = self.parse_generic_type_params();

        if self.current_token.kind != TokenKind::LParen {
            self.diagnostics.push(Diagnostic::new(
                "Expected '(' after function name".to_string(),
                "MER0021".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume (

        let mut parameters = Vec::new();
        while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
            let param_span_start = self.current_token.span.start;
            
            let mut is_ref = false;
            let mut is_mut = false;
            
            if self.current_token.kind == TokenKind::Ampersand {
                is_ref = true;
                self.advance();
                if self.current_token.kind == TokenKind::Mut {
                    is_mut = true;
                    self.advance();
                }
            }
            
            let param_name = match &self.current_token.kind {
                TokenKind::Identifier(name) => name.clone(),
                _ => {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected parameter name".to_string(),
                        "MER0022".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            };
            self.advance(); // consume param name

            let param_type = if param_name == "self" {
                let mut ty = Type::Struct("Self".to_string());
                if is_ref {
                    ty = Type::Reference(Box::new(ty), is_mut);
                }
                ty
            } else {
                if is_ref {
                    self.diagnostics.push(Diagnostic::new(
                        "Unexpected '&' before parameter name (only allowed for 'self')".to_string(),
                        "MER0023".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }

                if self.current_token.kind != TokenKind::Colon {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ':' after parameter name".to_string(),
                        "MER0023".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                self.advance(); // consume :
                self.parse_type_annotation()?
            };
            
            parameters.push(Parameter {
                name: param_name,
                ty: param_type,
                span: Span::new(param_span_start, self.current_token.span.end),
            });

            if self.current_token.kind == TokenKind::Comma {
                self.advance();
            } else if self.current_token.kind != TokenKind::RParen {
                self.diagnostics.push(Diagnostic::new(
                    "Expected ',' or ')' in parameter list".to_string(),
                    "MER0024".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }

        if self.current_token.kind != TokenKind::RParen {
            self.diagnostics.push(Diagnostic::new(
                "Expected ')' after parameters".to_string(),
                "MER0025".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume )

        let mut return_type = Type::Unit;
        if self.current_token.kind == TokenKind::Arrow {
            self.advance(); // consume ->
            return_type = self.parse_type_annotation()?;
        }

        // Optional opt-in effect annotations: !fs !net !run !ffi
        let mut effects = Vec::new();
        while self.current_token.kind == TokenKind::Bang {
            self.advance(); // consume '!'
            if let TokenKind::Identifier(eff) = &self.current_token.kind {
                effects.push(eff.clone());
                self.advance();
                if self.current_token.kind == TokenKind::Comma {
                    self.advance();
                }
            } else {
                self.diagnostics.push(Diagnostic::new(
                    "Expected effect name (fs, net, run, ffi) after '!'".to_string(),
                    "MER0026".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                break;
            }
        }

        // Optional lightweight contracts: requires <expr> / ensures <expr>
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        loop {
            match &self.current_token.kind {
                TokenKind::Identifier(kw) if kw == "requires" => {
                    self.advance();
                    if let Some(expr) = self.parse_expression_impl(0, false) {
                        requires.push(expr);
                    }
                }
                TokenKind::Identifier(kw) if kw == "ensures" => {
                    self.advance();
                    if let Some(expr) = self.parse_expression_impl(0, false) {
                        ensures.push(expr);
                    }
                }
                _ => break,
            }
        }

        let mut body = Expr::Block(vec![], Span::new(start_span.start, self.current_token.span.end)); // empty block for extern
        if self.current_token.kind == TokenKind::LBrace {
            body = self.parse_block_expression()?;
        } else if self.current_token.kind == TokenKind::Semicolon {
            self.advance(); // consume ; for extern function declarations
        } else {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' or ';' after function signature".to_string(),
                "MER0026".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            body = Expr::Error(self.current_token.span);
        }

        let end_span = body.span();

        Some(Stmt::Function {
            name,
            type_params,
            parameters,
            return_type,
            is_async,
            body,
            span: Span::new(start_span.start, end_span.end),
            doc_comment,
            attributes,
            effects,
            requires,
            ensures,
        })
    }

    fn parse_macro_declaration(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume macro

        let name = match &self.current_token.kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected macro name".to_string(),
                    "MER0050".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume name

        if self.current_token.kind != TokenKind::LParen {
            self.diagnostics.push(Diagnostic::new(
                "Expected '(' after macro name".to_string(),
                "MER0051".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume (

        let mut parameters = Vec::new();
        while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
            let param_span_start = self.current_token.span.start;
            
            let mut is_dollar = false;
            if self.current_token.kind == TokenKind::Dollar {
                self.advance();
                is_dollar = true;
            }

            let param_name = match &self.current_token.kind {
                TokenKind::Identifier(name) => name.clone(),
                _ => {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected parameter name".to_string(),
                        "MER0052".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            };
            self.advance(); // consume param name

            if self.current_token.kind != TokenKind::Colon {
                self.diagnostics.push(Diagnostic::new(
                    "Expected ':' after parameter name".to_string(),
                    "MER0053".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
            self.advance(); // consume :

            let param_type = self.parse_type_annotation()?;
            
            let final_name = if is_dollar { format!("${}", param_name) } else { param_name };
            
            parameters.push(Parameter {
                name: final_name,
                ty: param_type,
                span: Span::new(param_span_start, self.current_token.span.end),
            });

            if self.current_token.kind == TokenKind::Comma {
                self.advance();
            } else if self.current_token.kind != TokenKind::RParen {
                self.diagnostics.push(Diagnostic::new(
                    "Expected ',' or ')' in parameter list".to_string(),
                    "MER0054".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }
        
        if self.current_token.kind != TokenKind::RParen {
            self.diagnostics.push(Diagnostic::new(
                "Expected ')' to close parameter list".to_string(),
                "MER0055".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume )

        let body = self.parse_block_expression()?;
        
        Some(Stmt::MacroDef {
            name,
            parameters,
            body,
            span: Span::new(start_span.start, self.current_token.span.end),
        })
    }

    fn parse_while_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume while

        let condition = self.parse_expression_impl(0, false)?;
        
        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after while condition".to_string(),
                "MER0032".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }

        let body = self.parse_block_expression()?;
        let end_span = body.span();

        Some(Stmt::While {
            condition,
            body,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_for_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume for

        let iterator = match &self.current_token.kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected identifier in for loop".to_string(),
                    "MER0033".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume identifier

        if self.current_token.kind != TokenKind::In {
            self.diagnostics.push(Diagnostic::new(
                "Expected 'in' in for loop".to_string(),
                "MER0034".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume in

        let iterable = self.parse_expression_impl(0, false)?;

        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after for iterable".to_string(),
                "MER0035".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }

        let body = self.parse_block_expression()?;
        let end_span = body.span();

        Some(Stmt::For {
            iterator,
            iterable,
            body,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_break_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume break
        
        let mut end_span = start_span;
        if self.current_token.kind == TokenKind::Semicolon {
            end_span = self.current_token.span;
            self.advance();
        }

        Some(Stmt::Break(Span::new(start_span.start, end_span.end)))
    }

    fn parse_continue_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume continue

        let mut end_span = start_span;
        if self.current_token.kind == TokenKind::Semicolon {
            end_span = self.current_token.span;
            self.advance();
        }

        Some(Stmt::Continue(Span::new(start_span.start, end_span.end)))
    }

    fn parse_return_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume return

        let mut expr = None;
        if !matches!(
            self.current_token.kind,
            TokenKind::Semicolon | TokenKind::RBrace | TokenKind::EOF
        ) {
            expr = self.parse_expression(0);
        }

        let mut end_span = start_span;
        if let Some(ref e) = expr {
            end_span = e.span();
        }

        if self.current_token.kind == TokenKind::Semicolon {
            end_span = self.current_token.span;
            self.advance();
        } else {
            self.diagnostics.push(Diagnostic::new(
                "Expected ';' after return statement".to_string(),
                "MER0023".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
        }

        Some(Stmt::Return(expr, Span::new(start_span.start, end_span.end)))
    }

    fn parse_let_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume let

        let mutable = if self.current_token.kind == TokenKind::Mut {
            self.advance();
            true
        } else {
            false
        };

        if self.current_token.kind == TokenKind::LParen && !mutable {
            self.advance(); // consume (
            let mut names = Vec::new();
            while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                if let TokenKind::Identifier(n) = &self.current_token.kind {
                    names.push(n.clone());
                    self.advance();
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected identifier in tuple destructuring".to_string(),
                        "MER0010".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                if self.current_token.kind == TokenKind::Comma {
                    self.advance();
                } else if self.current_token.kind != TokenKind::RParen {
                    return None;
                }
            }
            if self.current_token.kind != TokenKind::RParen {
                return None;
            }
            self.advance(); // consume )
            let mut type_annotation = None;
            if self.current_token.kind == TokenKind::Colon {
                self.advance();
                type_annotation = Some(self.parse_type_annotation()?);
            }
            if self.current_token.kind != TokenKind::Equal {
                return None;
            }
            self.advance(); // consume =
            let initializer = self.parse_expression(0)?;
            let end_span = if self.current_token.kind == TokenKind::Semicolon {
                let s = self.current_token.span;
                self.advance();
                s
            } else {
                initializer.span()
            };
            return Some(Stmt::LetTuple {
                names,
                type_annotation,
                initializer,
                span: Span::new(start_span.start, end_span.end),
            });
        }

        let name = match &self.current_token.kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected identifier after let".to_string(),
                    "MER0010".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };
        self.advance(); // consume identifier

        let mut type_annotation = None;
        if self.current_token.kind == TokenKind::Colon {
            self.advance(); // consume :
            type_annotation = Some(self.parse_type_annotation()?);
        }

        if self.current_token.kind != TokenKind::Equal {
            self.diagnostics.push(Diagnostic::new(
                "Expected '=' in let statement".to_string(),
                "MER0011".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            // Recover by assuming an Error expression
            return Some(Stmt::Let {
                name,
                mutable,
                type_annotation,
                initializer: Expr::Error(self.current_token.span),
                span: Span::new(start_span.start, self.current_token.span.end),
            });
        }
        self.advance(); // consume =

        let initializer = self.parse_expression(0).unwrap_or(Expr::Error(self.current_token.span));

        let mut end_span = initializer.span();
        if self.current_token.kind == TokenKind::Semicolon {
            end_span = self.current_token.span;
            self.advance();
        }

        Some(Stmt::Let {
            name,
            mutable,
            type_annotation,
            initializer,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_generic_type_params(&mut self) -> Vec<meridian_ast::TypeParam> {
        let mut params = Vec::new();
        if self.current_token.kind == TokenKind::LessThan {
            self.advance(); // consume <
            while self.current_token.kind != TokenKind::GreaterThan && self.current_token.kind != TokenKind::EOF {
                let name = if let TokenKind::Identifier(name) = &self.current_token.kind {
                    name.clone()
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected type parameter name".to_string(),
                        "MER0095".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    break;
                };
                self.advance();

                let mut bounds = Vec::new();
                if self.current_token.kind == TokenKind::Colon {
                    self.advance(); // consume :
                    loop {
                        if let TokenKind::Identifier(bound) = &self.current_token.kind {
                            bounds.push(bound.clone());
                            self.advance();
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected trait name for bound".to_string(),
                                "MER0097".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            break;
                        }

                        if self.current_token.kind == TokenKind::Plus {
                            self.advance(); // consume +
                        } else {
                            break;
                        }
                    }
                }

                params.push(meridian_ast::TypeParam { name, bounds });
                
                if self.current_token.kind == TokenKind::Comma {
                    self.advance();
                } else if self.current_token.kind != TokenKind::GreaterThan {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ',' or '>' in type parameter list".to_string(),
                        "MER0096".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    break;
                }
            }
            self.expect_closing(TokenKind::GreaterThan, ">", "MER0061");
        }
        params
    }

    fn parse_type_annotation(&mut self) -> Option<Type> {
        if self.current_token.kind == TokenKind::LParen {
            self.advance(); // consume (
            let mut elem_types = Vec::new();
            while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                elem_types.push(self.parse_type_annotation()?);
                if self.current_token.kind == TokenKind::Comma {
                    self.advance();
                } else if self.current_token.kind != TokenKind::RParen {
                    return None;
                }
            }
            if self.current_token.kind != TokenKind::RParen {
                return None;
            }
            self.advance(); // consume )
            return Some(if elem_types.is_empty() {
                Type::Unit
            } else if elem_types.len() == 1 {
                elem_types.remove(0)
            } else {
                Type::Tuple(elem_types)
            });
        }
        if self.current_token.kind == TokenKind::Fn {
            self.advance(); // consume fn
            if self.current_token.kind != TokenKind::LParen {
                self.diagnostics.push(Diagnostic::new(
                    "Expected '(' after 'fn' in function type".to_string(),
                    "MER0075".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
            self.advance(); // consume (
            let mut param_types = Vec::new();
            while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                param_types.push(self.parse_type_annotation()?);
                if self.current_token.kind == TokenKind::Comma {
                    self.advance();
                } else if self.current_token.kind != TokenKind::RParen {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ',' or ')' in function type".to_string(),
                        "MER0076".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            }
            if self.current_token.kind != TokenKind::RParen {
                return None;
            }
            self.advance(); // consume )
            let ret_ty = if self.current_token.kind == TokenKind::Arrow {
                self.advance();
                self.parse_type_annotation()?
            } else {
                Type::Unit
            };
            return Some(Type::Function(param_types, Box::new(ret_ty)));
        }

        if self.current_token.kind == TokenKind::Ampersand {
            self.advance(); // consume &
            let mut is_mut = false;
            if self.current_token.kind == TokenKind::Mut {
                is_mut = true;
                self.advance(); // consume mut
            }
            let inner_ty = self.parse_type_annotation()?;
            return Some(Type::Reference(Box::new(inner_ty), is_mut));
        }

        if self.current_token.kind == TokenKind::Star {
            self.advance(); // consume *
            let mut is_mut = false;
            if self.current_token.kind == TokenKind::Mut {
                is_mut = true;
                self.advance(); // consume mut
            } else if let TokenKind::Identifier(ref id) = self.current_token.kind {
                if id == "const" {
                    self.advance(); // consume const
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected 'mut' or 'const' after '*'".to_string(),
                        "MER0074".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            } else {
                self.diagnostics.push(Diagnostic::new(
                    "Expected 'mut' or 'const' after '*'".to_string(),
                    "MER0074".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
            let inner_ty = self.parse_type_annotation()?;
            return Some(Type::RawPointer(Box::new(inner_ty), is_mut));
        }

        let token_kind = self.current_token.kind.clone();
        match token_kind {
            TokenKind::Identifier(name) => {
                let ty = match name.as_str() {
                    "Number" => { self.advance(); Type::Number },
                    "Int" => { self.advance(); Type::Int },
                    "String" => { self.advance(); Type::String },
                    "Bool" => { self.advance(); Type::Bool },
                    "Unit" => { self.advance(); Type::Unit },

                    "Future" => {
                        self.advance(); // consume "Future"
                        if self.current_token.kind == TokenKind::LessThan {
                            self.advance(); // consume "<"
                            let inner = self.parse_type_annotation()?;
                            if self.current_token.kind == TokenKind::GreaterThan {
                                self.advance(); // consume ">"
                                return Some(Type::Future(Box::new(inner))); // RETURN EARLY to avoid trailing advance
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected '>' after Future type".to_string(),
                                    "MER0040".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected '<' after Future type".to_string(),
                                "MER0041".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    }
                    "Expr" | "Ident" | "Stmt" | "Block" => { self.advance(); Type::Meta(name.clone()) },
                    "Option" => {
                        self.advance(); // consume "Option"
                        if self.current_token.kind == TokenKind::LessThan {
                            self.advance(); // consume "<"
                            let inner = self.parse_type_annotation()?;
                            if self.current_token.kind == TokenKind::GreaterThan {
                                self.advance(); // consume ">"
                                return Some(Type::Option(Box::new(inner))); // RETURN EARLY
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected '>' after Option type".to_string(),
                                    "MER0040".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected '<' after Option type".to_string(),
                                "MER0041".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    }
                    "Result" => {
                        self.advance(); // consume "Result"
                        if self.current_token.kind == TokenKind::LessThan {
                            self.advance(); // consume "<"
                            let ok_ty = self.parse_type_annotation()?;
                            if self.current_token.kind == TokenKind::Comma {
                                self.advance(); // consume ","
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected ',' after Result Ok type".to_string(),
                                    "MER0042".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                            let err_ty = self.parse_type_annotation()?;
                            if self.current_token.kind == TokenKind::GreaterThan {
                                self.advance(); // consume ">"
                                return Some(Type::Result(Box::new(ok_ty), Box::new(err_ty))); // RETURN EARLY
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected '>' after Result Err type".to_string(),
                                    "MER0040".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected '<' after Result type".to_string(),
                                "MER0041".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    }
                    _ => {
                        // Check if it's a generic, like HashMap<K, V>
                        self.advance(); // consume ident
                        if self.current_token.kind == TokenKind::LessThan {
                            self.advance(); // consume <
                            let mut type_args = Vec::new();
                            if self.current_token.kind == TokenKind::GreaterThan {
                                self.diagnostics.push(Diagnostic::new(
                                    "Generic argument list cannot be empty".to_string(),
                                    "MER0061".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                self.advance();
                                return None;
                            }
                            while self.current_token.kind != TokenKind::GreaterThan
                                && self.current_token.kind != TokenKind::EOF
                            {
                                if let Some(t) = self.parse_type_annotation() {
                                    type_args.push(t);
                                } else {
                                    return None;
                                }
                                if self.current_token.kind == TokenKind::Comma {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            if self.current_token.kind == TokenKind::GreaterThan {
                                self.advance(); // consume >
                                return Some(Type::Generic(name.clone(), type_args));
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected '>' after generic arguments".to_string(),
                                    "MER0061".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        } else {
                            // Non-generic named type (struct)
                            return Some(Type::Struct(name.clone()));
                        }
                    }
                };
                Some(ty)
            }
            TokenKind::LParen => {
                self.advance(); // consume (
                if self.current_token.kind == TokenKind::RParen {
                    self.advance(); // consume )
                    Some(Type::Unit)
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ')' after '(' for Unit type".to_string(),
                        "MER0037".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    None
                }
            }
            TokenKind::LBracket => {
                self.advance(); // consume [
                let inner_ty = self.parse_type_annotation()?;
                if self.current_token.kind == TokenKind::RBracket {
                    self.advance(); // consume ]
                    Some(Type::Array(Box::new(inner_ty)))
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ']' after array type".to_string(),
                        "MER0038".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    None
                }
            }
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected type identifier".to_string(),
                    "MER0016".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                None
            }
        }
    }

    fn parse_print_statement(&mut self) -> Option<Stmt> {
        let start_span = self.current_token.span;
        self.advance(); // consume print
        let expr = self.parse_expression(0)?;
        
        let mut end_span = expr.span();
        if self.current_token.kind == TokenKind::Semicolon {
            end_span = self.current_token.span;
            self.advance();
        }

        Some(Stmt::Print(expr, Span::new(start_span.start, end_span.end)))
    }

    fn parse_expression_statement(&mut self) -> Option<Stmt> {
        let expr = self.parse_expression(0)?;
        if self.current_token.kind == TokenKind::Semicolon {
            self.advance();
        }
        Some(Stmt::Expr(expr))
    }

    fn parse_expression(&mut self, precedence: u8) -> Option<Expr> {
        self.parse_expression_impl(precedence, true)
    }

    fn parse_expression_impl(&mut self, precedence: u8, allow_struct: bool) -> Option<Expr> {
        let mut left = match self.current_token.kind {
            TokenKind::Minus => {
                let start_span = self.current_token.span;
                self.advance();
                let expr = self.parse_expression_impl(25, allow_struct)?;
                let end_span = expr.span();
                Expr::Unary {
                    operator: meridian_ast::UnaryOperator::Minus,
                    operand: Box::new(expr),
                    span: Span::new(start_span.start, end_span.end),
                }
            }
            TokenKind::Bang => {
                let start_span = self.current_token.span;
                self.advance();
                let expr = self.parse_expression_impl(25, allow_struct)?;
                let end_span = expr.span();
                Expr::Unary {
                    operator: meridian_ast::UnaryOperator::Not,
                    operand: Box::new(expr),
                    span: Span::new(start_span.start, end_span.end),
                }
            }
            TokenKind::Ampersand => {
                let start_span = self.current_token.span;
                self.advance();
                let mut is_mut = false;
                if self.current_token.kind == TokenKind::Mut {
                    is_mut = true;
                    self.advance();
                }
                let expr = self.parse_expression_impl(25, allow_struct)?;
                let end_span = expr.span();
                Expr::Borrow {
                    expr: Box::new(expr),
                    is_mut,
                    span: Span::new(start_span.start, end_span.end),
                }
            }
            TokenKind::Star => {
                let start_span = self.current_token.span;
                self.advance();
                let expr = self.parse_expression_impl(25, allow_struct)?;
                let end_span = expr.span();
                Expr::Dereference {
                    expr: Box::new(expr),
                    span: Span::new(start_span.start, end_span.end),
                }
            }
            TokenKind::Spawn => {
                let start_span = self.current_token.span;
                self.advance();
                let expr = self.parse_expression_impl(25, allow_struct)?;
                let end_span = expr.span();
                Expr::Spawn {
                    expr: Box::new(expr),
                    span: Span::new(start_span.start, end_span.end),
                }
            }
            TokenKind::Async => {
                let start_span = self.current_token.span;
                self.advance();
                if self.current_token.kind != TokenKind::LBrace {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected '{' after 'async'".to_string(),
                        "MER0038".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                let block = self.parse_block_expression()?;
                let end_span = block.span();
                if let Expr::Block(statements, _) = block {
                    Expr::AsyncBlock {
                        statements,
                        span: Span::new(start_span.start, end_span.end),
                    }
                } else {
                    return None;
                }
            }
            TokenKind::Unsafe => {
                let start_span = self.current_token.span;
                self.advance();
                if self.current_token.kind != TokenKind::LBrace {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected '{' after 'unsafe'".to_string(),
                        "MER0075".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                let block = self.parse_block_expression()?;
                let end_span = block.span();
                if let Expr::Block(statements, _) = block {
                    Expr::UnsafeBlock {
                        statements,
                        span: Span::new(start_span.start, end_span.end),
                    }
                } else {
                    return None;
                }
            }
            TokenKind::Number(n) => {
                let expr = Expr::Number(n, self.current_token.span);
                self.advance();
                expr
            }
            TokenKind::Int(n) => {
                let expr = Expr::Int(n, self.current_token.span);
                self.advance();
                expr
            }
            TokenKind::Pipe => {
                let start_span = self.current_token.span;
                self.advance(); // consume opening |
                let mut params = Vec::new();
                while self.current_token.kind != TokenKind::Pipe && self.current_token.kind != TokenKind::EOF {
                    let param_name = match &self.current_token.kind {
                        TokenKind::Identifier(n) => n.clone(),
                        _ => {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected parameter name in closure".to_string(),
                                "MER0097".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    };
                    self.advance();
                    let param_ty = if self.current_token.kind == TokenKind::Colon {
                        self.advance();
                        Some(self.parse_type_annotation()?)
                    } else {
                        None
                    };
                    params.push((param_name, param_ty));
                    if self.current_token.kind == TokenKind::Comma {
                        self.advance();
                    } else if self.current_token.kind != TokenKind::Pipe {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected ',' or '|' in closure parameters".to_string(),
                            "MER0098".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        return None;
                    }
                }
                if self.current_token.kind != TokenKind::Pipe {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected closing '|' in closure".to_string(),
                        "MER0099".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                self.advance(); // consume closing |
                let return_type = if self.current_token.kind == TokenKind::Arrow {
                    self.advance();
                    Some(self.parse_type_annotation()?)
                } else {
                    None
                };
                let body = if self.current_token.kind == TokenKind::LBrace {
                    self.parse_block_expression()?
                } else {
                    self.parse_expression_impl(0, allow_struct)?
                };
                let span = Span::new(start_span.start, body.span().end);
                Expr::Closure {
                    params,
                    return_type,
                    body: Box::new(body),
                    span,
                }
            }
            TokenKind::Match => {
                self.parse_match_expression()?
            }
            TokenKind::String(ref s) => {
                let expr = Expr::String(s.clone(), self.current_token.span);
                self.advance();
                expr
            }
            TokenKind::FString(ref raw) => {
                let raw_str = raw.clone();
                let span = self.current_token.span;
                self.advance();
                self.parse_fstring_parts(&raw_str, span)?
            }
            TokenKind::True => {
                let expr = Expr::Bool(true, self.current_token.span);
                self.advance();
                expr
            }
            TokenKind::False => {
                let expr = Expr::Bool(false, self.current_token.span);
                self.advance();
                expr
            }
            TokenKind::Dollar => {
                let start_span = self.current_token.span;
                self.advance();
                if let TokenKind::Identifier(ref s) = self.current_token.kind {
                    let name = format!("${}", s);
                    let end_span = self.current_token.span;
                    self.advance();
                    Expr::Identifier(name, Span::new(start_span.start, end_span.end))
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected identifier after '$'".to_string(),
                        "MER0059".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            }
            TokenKind::Identifier(ref s) => {
                let name = s.clone();
                let start_span = self.current_token.span;
                self.advance();
                
                if self.current_token.kind == TokenKind::Bang {
                    self.advance(); // consume !
                    if self.current_token.kind != TokenKind::LParen {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected '(' after macro name!".to_string(),
                            "MER0056".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        return None;
                    }
                    self.advance(); // consume (
                    
                    let mut arguments = Vec::new();
                    while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                        arguments.push(self.parse_expression(0)?);
                        if self.current_token.kind == TokenKind::Comma {
                            self.advance();
                        } else if self.current_token.kind != TokenKind::RParen {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ',' or ')' in macro arguments".to_string(),
                                "MER0057".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    }
                    
                    if self.current_token.kind != TokenKind::RParen {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected ')' to close macro arguments".to_string(),
                            "MER0058".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        return None;
                    }
                    let end_span = self.current_token.span;
                    self.advance(); // consume )
                    
                    Expr::MacroCall {
                        macro_name: name,
                        arguments,
                        span: Span::new(start_span.start, end_span.end),
                    }
                } else if self.current_token.kind == TokenKind::Colon && self.peek_token.kind == TokenKind::Colon {
                    self.advance(); // consume :
                    self.advance(); // consume :
                    
                    let variant_name = match &self.current_token.kind {
                        TokenKind::Identifier(n) => n.clone(),
                        _ => {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected variant name after '::'".to_string(),
                                "MER0095".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    };
                    self.advance(); // consume variant name
                    
                    let mut values = Vec::new();
                    if self.current_token.kind == TokenKind::LParen {
                        self.advance(); // consume (
                        
                        while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                            values.push(self.parse_expression(0)?);
                            
                            if self.current_token.kind == TokenKind::Comma {
                                self.advance(); // consume ,
                            } else if self.current_token.kind != TokenKind::RParen {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected ',' or ')' after enum variant value".to_string(),
                                    "MER0096".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        }
                        
                        if self.current_token.kind != TokenKind::RParen {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ')' after enum variant value".to_string(),
                                "MER0096".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                        self.advance(); // consume )
                    }
                    let end_span = self.current_token.span;
                    
                    Expr::EnumInit {
                        enum_name: name,
                        type_args: vec![],
                        variant_name,
                        values,
                        span: Span::new(start_span.start, end_span.end),
                    }
                } else if allow_struct && self.current_token.kind == TokenKind::LBrace {
                    self.advance(); // consume {
                    let mut fields = Vec::new();
                    while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
                        let field_name = match &self.current_token.kind {
                            TokenKind::Identifier(n) => n.clone(),
                            _ => {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected field name".to_string(),
                                    "MER0085".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        };
                        self.advance(); // consume field name

                        if self.current_token.kind != TokenKind::Colon {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ':' after field name".to_string(),
                                "MER0086".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                        self.advance(); // consume :
                        
                        let value = self.parse_expression(0)?;
                        fields.push((field_name, value));

                        if self.current_token.kind == TokenKind::Comma {
                            self.advance();
                        } else if self.current_token.kind != TokenKind::RBrace {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ',' or '}' in struct initialization".to_string(),
                                "MER0087".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    }
                    let end_span = self.expect_closing(TokenKind::RBrace, "}", "MER0021");
                    Expr::StructInit {
                        name,
                        type_args: vec![],
                        fields,
                        span: Span::new(start_span.start, end_span.end),
                    }
                } else {
                    Expr::Identifier(name, start_span)
                }
            }
            TokenKind::If => {
                self.parse_if_expression()?
            }
            TokenKind::LBrace => {
                self.parse_block_expression()?
            }
            TokenKind::LBracket => {
                let start_span = self.current_token.span;
                self.advance(); // consume [
                let mut elements = Vec::new();
                while self.current_token.kind != TokenKind::RBracket && self.current_token.kind != TokenKind::EOF {
                    elements.push(self.parse_expression(0)?);
                    if self.current_token.kind == TokenKind::Comma {
                        self.advance();
                    } else if self.current_token.kind != TokenKind::RBracket {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected ',' or ']' in array initialization".to_string(),
                            "MER0088".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        return None;
                    }
                }
                let end_span = self.expect_closing(TokenKind::RBracket, "]", "MER0088");
                Expr::ArrayInit {
                    elements,
                    span: Span::new(start_span.start, end_span.end),
                }
            }
            TokenKind::LParen => {
                let start_span = self.current_token.span;
                self.advance();
                if self.current_token.kind == TokenKind::RParen {
                    let end_span = self.current_token.span;
                    self.advance();
                    Expr::TupleInit {
                        elements: Vec::new(),
                        span: Span::new(start_span.start, end_span.end),
                    }
                } else {
                    let first = self.parse_expression(0)?;
                    if self.current_token.kind == TokenKind::Comma {
                        let mut elements = vec![first];
                        while self.current_token.kind == TokenKind::Comma {
                            self.advance();
                            if self.current_token.kind == TokenKind::RParen {
                                break;
                            }
                            elements.push(self.parse_expression(0)?);
                        }
                        if self.current_token.kind != TokenKind::RParen {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ')' after tuple expression".to_string(),
                                "MER0036".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                        let end_span = self.current_token.span;
                        self.advance();
                        Expr::TupleInit {
                            elements,
                            span: Span::new(start_span.start, end_span.end),
                        }
                    } else {
                        if self.current_token.kind != TokenKind::RParen {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ')' after grouped expression".to_string(),
                                "MER0036".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                        let end_span = self.current_token.span;
                        self.advance();
                        Expr::Group(Box::new(first), Span::new(start_span.start, end_span.end))
                    }
                }
            }
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    format!("Expected expression, found {:?}", self.current_token.kind),
                    "MER0012".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        };

        while precedence < self.peek_precedence() {
            if self.current_token.kind == TokenKind::Equal {
                self.advance(); // consume =
                let right = self.parse_expression_impl(0, allow_struct)?;
                let span = Span::new(left.span().start, right.span().end);
                
                if let Expr::FieldAccess { object, field_name, .. } = left {
                    left = Expr::FieldAssign {
                        object,
                        field_name,
                        value: Box::new(right),
                        span,
                    };
                } else if matches!(
                    left,
                    Expr::Identifier(_, _) | Expr::Index { .. } | Expr::Dereference { .. }
                ) {
                    left = Expr::Assign {
                        target: Box::new(left),
                        value: Box::new(right),
                        span,
                    };
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Invalid left-hand side of assignment".to_string(),
                        "MER0035".to_string(),
                        left.span(),
                        DiagnosticCategory::Syntax,
                        Some("Only variables, fields, array indices, or dereferences can be assigned to.".to_string()),
                    ));
                    left = Expr::Error(span);
                }
            } else if self.current_token.kind == TokenKind::LParen {
                self.advance(); // consume (
                let mut arguments = Vec::new();
                while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                    arguments.push(self.parse_expression(0)?);
                    if self.current_token.kind == TokenKind::Comma {
                        self.advance();
                    } else if self.current_token.kind != TokenKind::RParen {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected ',' or ')' in argument list".to_string(),
                            "MER0027".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        return None;
                    }
                }
                
                if self.current_token.kind != TokenKind::RParen {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ')' after arguments".to_string(),
                        "MER0028".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                let end_span = self.current_token.span;
                self.advance(); // consume )
                
                let span = Span::new(left.span().start, end_span.end);
                left = Expr::Call {
                    callee: Box::new(left),
                    arguments,
                    span,
                };
            } else if self.current_token.kind == TokenKind::Dot {
                if self.peek_token.kind == TokenKind::Await {
                    self.advance(); // consume .
                    let end_span = self.current_token.span;
                    self.advance(); // consume await
                    let span = Span::new(left.span().start, end_span.end);
                    left = Expr::Await {
                        expr: Box::new(left),
                        span,
                    };
                } else {
                    self.advance(); // consume .
                    if let TokenKind::Int(tuple_idx) = self.current_token.kind {
                        if tuple_idx >= 0 {
                            let end_span = self.current_token.span;
                            self.advance();
                            let span = Span::new(left.span().start, end_span.end);
                            left = Expr::TupleIndex {
                                object: Box::new(left),
                                index: tuple_idx as usize,
                                span,
                            };
                            continue;
                        }
                    }
                    if let TokenKind::Identifier(method_name) = &self.current_token.kind {
                        let method_name = method_name.clone();
                        self.advance(); // consume ident
                        if self.current_token.kind != TokenKind::LParen {
                            let span = Span::new(left.span().start, self.current_token.span.start);
                            left = Expr::FieldAccess {
                                object: Box::new(left),
                                field_name: method_name,
                                span,
                            };
                            continue;
                        }
                        self.advance(); // consume (
                        let mut arguments = Vec::new();
                        while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                            arguments.push(self.parse_expression(0)?);
                            if self.current_token.kind == TokenKind::Comma {
                                self.advance();
                            } else if self.current_token.kind != TokenKind::RParen {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected ',' or ')' in argument list".to_string(),
                                    "MER0027".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        }
                        if self.current_token.kind != TokenKind::RParen {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ')' after arguments".to_string(),
                                "MER0028".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                        let end_span = self.current_token.span;
                        self.advance(); // consume )
                        
                        let span = Span::new(left.span().start, end_span.end);
                        left = Expr::MethodCall {
                            object: Box::new(left),
                            method_name,
                            arguments,
                            span,
                        };
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            "Expected identifier after '.'".to_string(),
                            "MER0063".to_string(),
                            self.current_token.span,
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        return None;
                    }
                }
            } else if self.current_token.kind == TokenKind::LBracket {
                self.advance(); // consume [
                let index = self.parse_expression(0)?;
                if self.current_token.kind != TokenKind::RBracket {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ']' after index".to_string(),
                        "MER0064".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                let end_span = self.current_token.span;
                self.advance(); // consume ]
                let span = Span::new(left.span().start, end_span.end);
                left = Expr::Index {
                    object: Box::new(left),
                    index: Box::new(index),
                    span,
                };
            } else if self.current_token.kind == TokenKind::Question {
                self.advance(); // consume ?
                let span = Span::new(left.span().start, self.current_token.span.end);
                left = Expr::Try(Box::new(left), span);
            } else if self.current_token.kind == TokenKind::As {
                self.advance(); // consume as
                let target_type = self.parse_type_annotation()?;
                let span = Span::new(left.span().start, self.current_token.span.start);
                left = Expr::Cast {
                    expr: Box::new(left),
                    target_type,
                    span,
                };
            } else if self.current_token.kind == TokenKind::DotDot || self.current_token.kind == TokenKind::DotDotEqual {
                let inclusive = self.current_token.kind == TokenKind::DotDotEqual;
                self.advance();
                let right = self.parse_expression_impl(4, allow_struct)?; // Precedence of range operators
                let span = Span::new(left.span().start, right.span().end);
                left = Expr::Range {
                    start: Box::new(left),
                    end: Box::new(right),
                    inclusive,
                    span,
                };
            } else {
                let operator = self.parse_infix_operator(&self.current_token.kind)?;
                self.advance(); // consume operator
                
                let right = self.parse_expression_impl(self.infix_precedence(&operator), allow_struct)?;
                
                let span = Span::new(left.span().start, right.span().end);
                left = Expr::Binary {
                    left: Box::new(left),
                    operator,
                    right: Box::new(right),
                    span,
                };
            }
        }

        Some(left)
    }

    fn parse_if_expression(&mut self) -> Option<Expr> {
        let start_span = self.current_token.span;
        self.advance(); // consume if

        let condition = self.parse_expression_impl(0, false)?;
        
        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after if condition".to_string(),
                "MER0013".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }

        let then_branch = self.parse_block_expression()?;
        let mut end_span = then_branch.span();

        let mut else_branch = None;
        if self.current_token.kind == TokenKind::Else {
            self.advance(); // consume else
            if self.current_token.kind == TokenKind::If {
                let else_if = self.parse_if_expression()?;
                end_span = else_if.span();
                else_branch = Some(Box::new(else_if));
            } else if self.current_token.kind == TokenKind::LBrace {
                let block = self.parse_block_expression()?;
                end_span = block.span();
                else_branch = Some(Box::new(block));
            } else {
                self.diagnostics.push(Diagnostic::new(
                    "Expected '{' or 'if' after else".to_string(),
                    "MER0014".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
        }

        Some(Expr::If {
            condition: Box::new(condition),
            then_branch: Box::new(then_branch),
            else_branch,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_pattern(&mut self) -> Option<meridian_ast::Pattern> {
        match &self.current_token.kind {
            TokenKind::Identifier(name) => {
                let id_name = name.clone();
                let start_span = self.current_token.span;
                self.advance();

                if self.current_token.kind == TokenKind::Colon && self.peek_token.kind == TokenKind::Colon {
                    self.advance(); // consume :
                    self.advance(); // consume :

                    let variant_name = match &self.current_token.kind {
                        TokenKind::Identifier(n) => n.clone(),
                        _ => {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected variant name after '::'".to_string(),
                                "MER0097".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                    };
                    self.advance(); // consume variant_name

                    let mut binding_names = Vec::new();
                    if self.current_token.kind == TokenKind::LParen {
                        self.advance(); // consume (
                        
                        while self.current_token.kind != TokenKind::RParen && self.current_token.kind != TokenKind::EOF {
                            if let TokenKind::Identifier(b_name) = &self.current_token.kind {
                                binding_names.push(b_name.clone());
                                self.advance(); // consume binding name
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected identifier in enum variant pattern".to_string(),
                                    "MER0098".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                            
                            if self.current_token.kind == TokenKind::Comma {
                                self.advance(); // consume ,
                            } else if self.current_token.kind != TokenKind::RParen {
                                self.diagnostics.push(Diagnostic::new(
                                    "Expected ',' or ')' after enum variant pattern binding".to_string(),
                                    "MER0099".to_string(),
                                    self.current_token.span,
                                    DiagnosticCategory::Syntax,
                                    None,
                                ));
                                return None;
                            }
                        }

                        if self.current_token.kind != TokenKind::RParen {
                            self.diagnostics.push(Diagnostic::new(
                                "Expected ')' after enum variant pattern".to_string(),
                                "MER0099".to_string(),
                                self.current_token.span,
                                DiagnosticCategory::Syntax,
                                None,
                            ));
                            return None;
                        }
                        self.advance(); // consume )
                    }
                    let end_span = self.current_token.span;
                    
                    Some(meridian_ast::Pattern::EnumVariant {
                        enum_name: id_name,
                        variant_name,
                        binding_names,
                        span: Span::new(start_span.start, end_span.end),
                    })
                } else if id_name == "_" {
                    Some(meridian_ast::Pattern::CatchAll(start_span))
                } else {
                    Some(meridian_ast::Pattern::Identifier(id_name, start_span))
                }
            }
            TokenKind::Number(n) => {
                let pat = meridian_ast::Pattern::Number(*n, self.current_token.span);
                self.advance();
                Some(pat)
            }
            TokenKind::Int(n) => {
                let pat = meridian_ast::Pattern::Int(*n, self.current_token.span);
                self.advance();
                Some(pat)
            }
            TokenKind::String(s) => {
                let pat = meridian_ast::Pattern::String(s.clone(), self.current_token.span);
                self.advance();
                Some(pat)
            }
            TokenKind::True => {
                let pat = meridian_ast::Pattern::Bool(true, self.current_token.span);
                self.advance();
                Some(pat)
            }
            TokenKind::False => {
                let pat = meridian_ast::Pattern::Bool(false, self.current_token.span);
                self.advance();
                Some(pat)
            }
            _ => {
                self.diagnostics.push(Diagnostic::new(
                    "Expected pattern".to_string(),
                    "MER0100".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                None
            }
        }
    }

    fn parse_match_expression(&mut self) -> Option<Expr> {
        let start_span = self.current_token.span;
        self.advance(); // consume match

        let value = self.parse_expression_impl(0, false)?;

        if self.current_token.kind != TokenKind::LBrace {
            self.diagnostics.push(Diagnostic::new(
                "Expected '{' after match expression".to_string(),
                "MER0101".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
        self.advance(); // consume {

        let mut arms = Vec::new();
        while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
            let pat = self.parse_pattern()?;

            if self.current_token.kind != TokenKind::FatArrow {
                self.diagnostics.push(Diagnostic::new(
                    "Expected '=>' after match pattern".to_string(),
                    "MER0102".to_string(),
                    self.current_token.span,
                    DiagnosticCategory::Syntax,
                    None,
                ));
                return None;
            }
            self.advance(); // consume =>

            // The arm body is an expression
            let body = self.parse_expression(0)?;
            
            arms.push((pat, body.clone()));

            if self.current_token.kind == TokenKind::Comma {
                self.advance();
            } else if self.current_token.kind != TokenKind::RBrace {
                // if it was a block expression, comma is optional but allowed.
                if !matches!(body, Expr::Block(..)) {
                    self.diagnostics.push(Diagnostic::new(
                        "Expected ',' or '}' after match arm".to_string(),
                        "MER0103".to_string(),
                        self.current_token.span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
            }
        }

        let end_span = self.expect_closing(TokenKind::RBrace, "}", "MER0021");

        Some(Expr::Match {
            value: Box::new(value),
            arms,
            span: Span::new(start_span.start, end_span.end),
        })
    }

    fn parse_block_expression(&mut self) -> Option<Expr> {
        let start_span = self.current_token.span;
        self.advance(); // consume {

        let mut statements = Vec::new();
        while self.current_token.kind != TokenKind::RBrace && self.current_token.kind != TokenKind::EOF {
            if let Some(stmt) = self.parse_statement() {
                statements.push(stmt);
            } else {
                self.sync_to_statement();
            }
        }

        if self.current_token.kind != TokenKind::RBrace {
            self.diagnostics.push(Diagnostic::new(
                "Unclosed block, expected '}'".to_string(),
                "MER0017".to_string(),
                self.current_token.span,
                DiagnosticCategory::Syntax,
                None,
            ));
            return Some(Expr::Block(statements, Span::new(start_span.start, self.current_token.span.end)));
        }

        let end_span = self.current_token.span;
        self.advance(); // consume }

        Some(Expr::Block(statements, Span::new(start_span.start, end_span.end)))
    }

    fn parse_fstring_parts(&mut self, raw: &str, span: Span) -> Option<Expr> {
        let mut parts: Vec<Expr> = Vec::new();
        let mut lit = String::new();
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '{' {
                if !lit.is_empty() {
                    parts.push(Expr::String(std::mem::take(&mut lit), span));
                }
                i += 1;
                let mut depth = 1usize;
                let mut expr_src = String::new();
                while i < chars.len() && depth > 0 {
                    if chars[i] == '{' {
                        depth += 1;
                    } else if chars[i] == '}' {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    expr_src.push(chars[i]);
                    i += 1;
                }
                if depth != 0 || expr_src.trim().is_empty() {
                    self.diagnostics.push(Diagnostic::new(
                        "Invalid interpolation '{...}' in f-string".to_string(),
                        "MER0096".to_string(),
                        span,
                        DiagnosticCategory::Syntax,
                        None,
                    ));
                    return None;
                }
                let mut sub_parser = Parser::new(Lexer::new(&expr_src));
                let inner_expr = sub_parser.parse_expression(0)?;
                if !sub_parser.diagnostics.is_empty() {
                    self.diagnostics.extend(sub_parser.diagnostics);
                    return None;
                }
                let part_idx = parts.len();
                let call_span = Span::new(span.start + part_idx, span.start + part_idx + 1);
                parts.push(Expr::MethodCall {
                    object: Box::new(inner_expr),
                    method_name: "to_string".to_string(),
                    arguments: Vec::new(),
                    span: call_span,
                });
            } else {
                lit.push(chars[i]);
                i += 1;
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            let lit_idx = parts.len();
            parts.push(Expr::String(lit, Span::new(span.start + lit_idx, span.start + lit_idx + 1)));
        }
        let mut acc = parts.remove(0);
        for (idx, p) in parts.into_iter().enumerate() {
            let bin_span = Span::new(span.start + 1000 + idx, span.start + 1000 + idx + 1);
            acc = Expr::Binary {
                left: Box::new(acc),
                operator: BinaryOperator::Add,
                right: Box::new(p),
                span: bin_span,
            };
        }
        Some(acc)
    }

    fn peek_precedence(&self) -> u8 {
        match self.current_token.kind {
            TokenKind::LParen => 30,
            TokenKind::Plus | TokenKind::Minus => 10,
            TokenKind::Star | TokenKind::Slash | TokenKind::Percent => 20,
            TokenKind::EqualEqual 
            | TokenKind::NotEqual
            | TokenKind::LessThan 
            | TokenKind::LessThanEqual
            | TokenKind::GreaterThan 
            | TokenKind::GreaterThanEqual => 5,
            TokenKind::DotDot | TokenKind::DotDotEqual => 4,
            TokenKind::As => 25,
            TokenKind::Equal => 2,
            TokenKind::Dot | TokenKind::LBracket | TokenKind::Question => 40,
            _ => 0,
        }
    }

    fn parse_infix_operator(&self, kind: &TokenKind) -> Option<BinaryOperator> {
        match kind {
            TokenKind::Plus => Some(BinaryOperator::Add),
            TokenKind::Minus => Some(BinaryOperator::Subtract),
            TokenKind::Star => Some(BinaryOperator::Multiply),
            TokenKind::Slash => Some(BinaryOperator::Divide),
            TokenKind::Percent => Some(BinaryOperator::Modulo),
            TokenKind::EqualEqual => Some(BinaryOperator::Equal),
            TokenKind::NotEqual => Some(BinaryOperator::NotEqual),
            TokenKind::LessThan => Some(BinaryOperator::LessThan),
            TokenKind::LessThanEqual => Some(BinaryOperator::LessThanEqual),
            TokenKind::GreaterThan => Some(BinaryOperator::GreaterThan),
            TokenKind::GreaterThanEqual => Some(BinaryOperator::GreaterThanEqual),
            _ => None,
        }
    }

    fn infix_precedence(&self, op: &BinaryOperator) -> u8 {
        match op {
            BinaryOperator::Add | BinaryOperator::Subtract => 10,
            BinaryOperator::Multiply | BinaryOperator::Divide | BinaryOperator::Modulo => 20,
            BinaryOperator::Equal 
            | BinaryOperator::NotEqual
            | BinaryOperator::LessThan
            | BinaryOperator::LessThanEqual
            | BinaryOperator::GreaterThan
            | BinaryOperator::GreaterThanEqual => 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_let() {
        let lexer = Lexer::new("let mut x: Int = 42;");
        let mut parser = Parser::new(lexer);
        let program = parser.parse_program();
        assert_eq!(parser.diagnostics.len(), 0);
        assert_eq!(program.statements.len(), 1);
        
        match &program.statements[0] {
            Stmt::Let { name, mutable, type_annotation, initializer, .. } => {
                assert_eq!(name, "x");
                assert!(*mutable);
                assert_eq!(*type_annotation, Some(Type::Int));
                if let Expr::Int(n, _) = initializer {
                    assert_eq!(*n, 42);
                } else {
                    panic!("Expected Int");
                }
            }
            _ => panic!("Expected Let statement"),
        }
    }

    #[test]
    fn test_error_recovery_incomplete_block() {
        let source = "
            fn my_func() {
                let x = 10;
                let y = ;
                print x;
            }
            fn another_func() {}
        ";
        let lexer = Lexer::new(source);
        let mut parser = Parser::new(lexer);
        let program = parser.parse_program();
        
        assert!(!parser.diagnostics.is_empty());
        assert_eq!(program.statements.len(), 2);
    }

    #[test]
    fn test_multiline_doc_comments_and_nested_impl_generics() {
        let source = "
            /// First doc line
            /// Second doc line
            fn greet() {}

            impl<T> Box<Vec<T>> {
                fn size(self) -> Int { 0 }
            }
        ";
        let lexer = Lexer::new(source);
        let mut parser = Parser::new(lexer);
        let program = parser.parse_program();
        assert!(parser.diagnostics.is_empty(), "Unexpected diagnostics: {:?}", parser.diagnostics);
        assert_eq!(program.statements.len(), 2);
        if let Stmt::Function { doc_comment, .. } = &program.statements[0] {
            assert_eq!(doc_comment.as_deref(), Some("First doc line\nSecond doc line"));
        } else {
            panic!("Expected Function");
        }
    }

    #[test]
    fn test_parser_rejects_unclosed_delimiters_invalid_lvalue_and_empty_generics() {
        let mut p1 = Parser::new(Lexer::new("struct Foo { x: Int,"));
        p1.parse_program();
        assert!(p1.diagnostics.iter().any(|d| d.machine_code == "MER0021"));

        let mut p1b = Parser::new(Lexer::new("struct Foo { x: Int"));
        p1b.parse_program();
        assert!(!p1b.diagnostics.is_empty());

        let mut p2 = Parser::new(Lexer::new("1 = 2;"));
        p2.parse_program();
        assert!(p2.diagnostics.iter().any(|d| d.machine_code == "MER0035"));

        let mut p3 = Parser::new(Lexer::new("let m: HashMap<> = 0;"));
        p3.parse_program();
        assert!(p3.diagnostics.iter().any(|d| d.machine_code == "MER0061"));

        let mut p4 = Parser::new(Lexer::new("fn f() { return; }"));
        p4.parse_program();
        assert!(p4.diagnostics.is_empty(), "Bare return; should parse cleanly: {:?}", p4.diagnostics);
    }
}
