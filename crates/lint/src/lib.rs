use meridian_ast::{Program, Stmt, Expr};
use meridian_diagnostics::{Diagnostic, DiagnosticCategory, Span};
use meridian_semantic::SemanticAnalyzer;
use std::collections::HashSet;

pub struct Linter {
    pub diagnostics: Vec<Diagnostic>,
}

impl Default for Linter {
    fn default() -> Self {
        Self::new()
    }
}

impl Linter {
    pub fn new() -> Self {
        Self {
            diagnostics: Vec::new(),
        }
    }

    pub fn lint_program(&mut self, program: &Program, semantic: &SemanticAnalyzer) {
        let mut ignored_unused = HashSet::new();
        ignored_unused.insert("main".to_string());
        ignored_unused.insert("self".to_string());
        for stmt in &program.statements {
            match stmt {
                Stmt::StructDef { name, .. }
                | Stmt::EnumDef { name, .. }
                | Stmt::TraitDef { name, .. } => {
                    ignored_unused.insert(name.clone());
                }
                Stmt::Function { name, attributes, .. } if attributes.iter().any(|a| a == "test") => {
                    ignored_unused.insert(name.clone());
                }
                _ => {}
            }
            self.lint_stmt(stmt);
        }

        // Unused variables check via SemanticIndex
        let mut used_spans = HashSet::new();
        for def_span in semantic.index.usages.values() {
            used_spans.insert(*def_span);
        }

        let mut unused: Vec<(&String, &Span)> = semantic
            .index
            .definitions
            .iter()
            .filter(|(name, def_span)| {
                !name.starts_with('_')
                    && !ignored_unused.contains(name.as_str())
                    && !used_spans.contains(def_span)
            })
            .collect();
        unused.sort_by_key(|(name, span)| (span.start, name.as_str()));

        for (name, def_span) in unused {
            self.diagnostics.push(Diagnostic::new(
                format!("Identifier '{}' is declared but never used", name),
                "MER0301".to_string(),
                *def_span,
                DiagnosticCategory::Lint,
                Some(format!("If this is intentional, prefix it with an underscore: _{}", name)),
            ));
        }
    }

    #[allow(clippy::collapsible_match)]
    fn lint_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Function { body, .. } => {
                if let Expr::Block(stmts, span) = body {
                    if stmts.is_empty() {
                        self.diagnostics.push(Diagnostic::new(
                            "Empty function body".to_string(),
                            "MER0302".to_string(),
                            *span,
                            DiagnosticCategory::Lint,
                            Some("Consider adding an implementation or removing the function if unused.".to_string()),
                        ));
                    }
                    self.lint_block(stmts);
                }
            }
            Stmt::While { condition, body, .. } => {
                self.lint_expr(condition);
                if let Expr::Block(stmts, span) = body {
                    if stmts.is_empty() {
                        self.diagnostics.push(Diagnostic::new(
                            "Empty while loop body".to_string(),
                            "MER0303".to_string(),
                            *span,
                            DiagnosticCategory::Lint,
                            Some("Consider adding logic or removing the loop.".to_string()),
                        ));
                    }
                    self.lint_block(stmts);
                } else {
                    self.lint_expr(body);
                }
            }
            Stmt::For { iterable, body, .. } => {
                self.lint_expr(iterable);
                if let Expr::Block(stmts, span) = body {
                    if stmts.is_empty() {
                        self.diagnostics.push(Diagnostic::new(
                            "Empty for loop body".to_string(),
                            "MER0304".to_string(),
                            *span,
                            DiagnosticCategory::Lint,
                            Some("Consider adding logic or removing the loop.".to_string()),
                        ));
                    }
                    self.lint_block(stmts);
                } else {
                    self.lint_expr(body);
                }
            }
            Stmt::Let { initializer, .. } | Stmt::LetTuple { initializer, .. } => self.lint_expr(initializer),
            Stmt::Return(Some(expr), _) | Stmt::Print(expr, _) | Stmt::Expr(expr) => {
                self.lint_expr(expr);
            }
            Stmt::Impl { methods, .. } | Stmt::TraitDef { methods, .. } => {
                for method in methods {
                    self.lint_stmt(method);
                }
            }
            _ => {}
        }
    }

    fn lint_block(&mut self, stmts: &[Stmt]) {
        let mut found_terminator = false;
        for stmt in stmts {
            let span = match stmt {
                Stmt::Import(_, s) => *s,
                Stmt::Let { span, .. } | Stmt::LetTuple { span, .. } => *span,
                Stmt::Expr(e) => {
                    // Expr has its own span, but we need to fetch it
                    // For now, we can just use a dummy span or implement a span() method on Expr.
                    // Let's implement a helper in Linter
                    self.expr_span(e)
                },
                Stmt::Print(_, s) => *s,
                Stmt::Function { span, .. } => *span,
                Stmt::While { span, .. } => *span,
                Stmt::For { span, .. } => *span,
                Stmt::Break(s) => *s,
                Stmt::Continue(s) => *s,
                Stmt::MacroDef { span, .. } => *span,
                Stmt::ExternBlock { span, .. } => *span,
                Stmt::StructDef { span, .. } => *span,
                Stmt::EnumDef { span, .. } => *span,
                Stmt::TraitDef { span, .. } => *span,
                Stmt::Impl { span, .. } => *span,
                Stmt::Return(_, s) => *s,
            };

            if found_terminator {
                self.diagnostics.push(Diagnostic::new(
                    "Unreachable code detected".to_string(),
                    "MER0305".to_string(),
                    span,
                    DiagnosticCategory::Lint,
                    Some("This statement follows a break, continue, or return, so it will never be executed.".to_string()),
                ));
            }
            
            if matches!(stmt, Stmt::Break(_) | Stmt::Continue(_) | Stmt::Return(_, _)) {
                found_terminator = true;
            }
            self.lint_stmt(stmt);
        }
    }

    fn expr_span(&self, expr: &Expr) -> Span {
        match expr {
            Expr::Number(_, s) => *s,
            Expr::Int(_, s) => *s,
            Expr::String(_, s) => *s,
            Expr::Bool(_, s) => *s,
            Expr::Identifier(_, s) => *s,
            Expr::Unary { span, .. } => *span,
            Expr::Binary { span, .. } => *span,
            Expr::Assign { span, .. } => *span,
            Expr::Call { span, .. } => *span,
            Expr::MethodCall { span, .. } => *span,
            Expr::Index { span, .. } => *span,
            Expr::If { span, .. } => *span,
            Expr::Block(_, s) => *s,
            Expr::Group(_, s) => *s,
            Expr::Range { span, .. } => *span,
            Expr::Borrow { span, .. } => *span,
            Expr::Dereference { span, .. } => *span,
            Expr::AsyncBlock { span, .. } => *span,
            Expr::Await { span, .. } => *span,
            Expr::Spawn { span, .. } => *span,
            Expr::UnsafeBlock { span, .. } => *span,
            Expr::Error(span) => *span,
            Expr::MacroCall { span, .. } => *span,
            Expr::StructInit { span, .. } => *span,
            Expr::FieldAccess { span, .. } => *span,
            Expr::FieldAssign { span, .. } => *span,
            Expr::ArrayInit { span, .. } => *span,
            Expr::TupleInit { span, .. } => *span,
            Expr::TupleIndex { span, .. } => *span,
            Expr::Match { span, .. } => *span,
            Expr::EnumInit { span, .. } => *span,
            Expr::Try(_, span) => *span,
            Expr::Cast { span, .. } => *span,
            Expr::Closure { span, .. } => *span,
        }
    }

    fn lint_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Block(stmts, _)
            | Expr::AsyncBlock { statements: stmts, .. }
            | Expr::UnsafeBlock { statements: stmts, .. } => self.lint_block(stmts),
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.lint_expr(condition);
                self.lint_expr(then_branch);
                if let Some(e) = else_branch {
                    self.lint_expr(e);
                }
            }
            Expr::Match { value, arms, .. } => {
                self.lint_expr(value);
                for (_, arm_expr) in arms {
                    self.lint_expr(arm_expr);
                }
            }
            Expr::Unary { operand, .. }
            | Expr::Group(operand, _)
            | Expr::Try(operand, _)
            | Expr::Cast { expr: operand, .. }
            | Expr::TupleIndex { object: operand, .. }
            | Expr::Closure { body: operand, .. }
            | Expr::Borrow { expr: operand, .. }
            | Expr::Dereference { expr: operand, .. }
            | Expr::Await { expr: operand, .. }
            | Expr::Spawn { expr: operand, .. } => self.lint_expr(operand),
            Expr::Binary { left, right, .. }
            | Expr::Assign { target: left, value: right, .. }
            | Expr::Index { object: left, index: right, .. }
            | Expr::Range { start: left, end: right, .. } => {
                self.lint_expr(left);
                self.lint_expr(right);
            }
            Expr::Call { callee, arguments, .. } => {
                self.lint_expr(callee);
                for arg in arguments {
                    self.lint_expr(arg);
                }
            }
            Expr::MethodCall { object, arguments, .. } => {
                self.lint_expr(object);
                for arg in arguments {
                    self.lint_expr(arg);
                }
            }
            Expr::FieldAccess { object, .. } => self.lint_expr(object),
            Expr::TupleInit { elements, .. } => {
                for el in elements {
                    self.lint_expr(el);
                }
            }
            Expr::FieldAssign { object, value, .. } => {
                self.lint_expr(object);
                self.lint_expr(value);
            }
            Expr::StructInit { fields, .. } => {
                for (_, f_expr) in fields {
                    self.lint_expr(f_expr);
                }
            }
            Expr::ArrayInit { elements, .. } | Expr::EnumInit { values: elements, .. } => {
                for elem in elements {
                    self.lint_expr(elem);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meridian_lexer::Lexer;
    use meridian_parser::Parser;

    fn lint_src(src: &str) -> Vec<Diagnostic> {
        let mut parser = Parser::new(Lexer::new(src));
        let program = parser.parse_program();
        assert!(parser.diagnostics.is_empty(), "Parser errors: {:?}", parser.diagnostics);
        let mut semantic = SemanticAnalyzer::new();
        semantic.analyze_program(&program);
        let mut linter = Linter::new();
        linter.lint_program(&program, &semantic);
        linter.diagnostics
    }

    #[test]
    fn test_lint_does_not_flag_struct_enum_trait_main_or_test_fn() {
        let diags = lint_src(
            r#"
            struct Point { x: Int, y: Int }
            enum Color { Red, Blue }
            trait Drawable { fn draw(self) -> Int; }
            #[test]
            fn test_ok() -> Int { 1 }
            fn main() {
                let p = Point { x: 1, y: 2 };
                print p.x;
            }
            "#,
        );
        assert!(
            !diags.iter().any(|d| d.machine_code == "MER0301"),
            "Unexpected unused diagnostics: {:?}",
            diags
        );
    }

    #[test]
    fn test_lint_flags_unused_local_and_unreachable_in_impl() {
        let diags = lint_src(
            r#"
            struct S { v: Int }
            impl S {
                fn f(self) -> Int {
                    let unused_var = 10;
                    return 1;
                    print 2;
                }
            }
            fn main() {
                let s = S { v: 1 };
                print s.v();
            }
            "#,
        );
        assert!(diags.iter().any(|d| d.machine_code == "MER0301"));
        assert!(diags.iter().any(|d| d.machine_code == "MER0305"));
    }
}
