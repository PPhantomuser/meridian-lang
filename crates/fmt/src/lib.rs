use meridian_ast::{BinaryOperator, Expr, Program, Stmt, Type};

pub struct Formatter {
    indent_level: usize,
    output: String,
}

impl Default for Formatter {
    fn default() -> Self {
        Self::new()
    }
}

impl Formatter {
    pub fn new() -> Self {
        Self {
            indent_level: 0,
            output: String::new(),
        }
    }

    pub fn format_program(mut self, program: &Program) -> String {
        for (i, stmt) in program.statements.iter().enumerate() {
            self.format_stmt(stmt);
            self.output.push('\n');
            // Add extra newline between top-level statements for spacing, except imports
            if i < program.statements.len() - 1 && !matches!(stmt, Stmt::Import(_, _)) {
                self.output.push('\n');
            }
        }
        self.output
    }

    fn push_indent(&mut self) {
        for _ in 0..self.indent_level {
            self.output.push_str("    "); // 4 spaces
        }
    }

    fn format_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Import(path, _) => {
                self.push_indent();
                self.output.push_str(&format!("import \"{}\";", path));
            }
            Stmt::Let { name, mutable, type_annotation, initializer, .. } => {
                self.push_indent();
                self.output.push_str("let ");
                if *mutable {
                    self.output.push_str("mut ");
                }
                self.output.push_str(name);
                if let Some(ty) = type_annotation {
                    self.output.push_str(": ");
                    self.format_type(ty);
                }
                self.output.push_str(" = ");
                self.format_expr(initializer);
                self.output.push(';');
            }
            Stmt::LetTuple { names, type_annotation, initializer, .. } => {
                self.push_indent();
                self.output.push_str("let (");
                self.output.push_str(&names.join(", "));
                self.output.push(')');
                if let Some(ty) = type_annotation {
                    self.output.push_str(": ");
                    self.format_type(ty);
                }
                self.output.push_str(" = ");
                self.format_expr(initializer);
                self.output.push(';');
            }
            Stmt::Print(expr, _) => {
                self.push_indent();
                self.output.push_str("print ");
                self.format_expr(expr);
                self.output.push(';');
            }
            Stmt::Expr(expr) => {
                self.push_indent();
                self.format_expr(expr);
                self.output.push(';');
            }
            Stmt::Function { name, type_params, parameters, return_type, is_async, body, doc_comment, attributes, effects, requires, ensures, .. } => {
                if let Some(doc) = doc_comment {
                    for line in doc.lines() {
                        self.push_indent();
                        self.output.push_str("/// ");
                        self.output.push_str(line);
                        self.output.push('\n');
                    }
                }
                for attr in attributes {
                    self.push_indent();
                    self.output.push_str(&format!("#[{}]\n", attr));
                }
                self.push_indent();
                if *is_async {
                    self.output.push_str("async ");
                }
                self.output.push_str(&format!("fn {}", name));
                self.format_type_params(type_params);
                self.output.push('(');
                for (i, param) in parameters.iter().enumerate() {
                    if param.name == "self" {
                        match &param.ty {
                            Type::Reference(_, true) => self.output.push_str("&mut self"),
                            Type::Reference(_, false) => self.output.push_str("&self"),
                            _ => self.output.push_str("self"),
                        }
                    } else {
                        self.output.push_str(&param.name);
                        self.output.push_str(": ");
                        self.format_type(&param.ty);
                    }
                    if i < parameters.len() - 1 {
                        self.output.push_str(", ");
                    }
                }
                self.output.push_str(") -> ");
                self.format_type(return_type);
                for eff in effects {
                    self.output.push_str(&format!(" !{}", eff));
                }
                for req in requires {
                    self.output.push_str(" requires ");
                    self.format_expr(req);
                }
                for ens in ensures {
                    self.output.push_str(" ensures ");
                    self.format_expr(ens);
                }
                self.output.push(' ');
                self.format_expr(body);
            }
            Stmt::While { condition, body, .. } => {
                self.push_indent();
                self.output.push_str("while ");
                self.format_expr(condition);
                self.output.push(' ');
                self.format_expr(body);
            }
            Stmt::For { iterator, iterable, body, .. } => {
                self.push_indent();
                self.output.push_str(&format!("for {} in ", iterator));
                self.format_expr(iterable);
                self.output.push(' ');
                self.format_expr(body);
            }
            Stmt::Break(_) => {
                self.push_indent();
                self.output.push_str("break;");
            }
            Stmt::Continue(_) => {
                self.push_indent();
                self.output.push_str("continue;");
            }
            Stmt::Return(expr_opt, _) => {
                self.push_indent();
                self.output.push_str("return");
                if let Some(expr) = expr_opt {
                    self.output.push(' ');
                    self.format_expr(expr);
                }
                self.output.push(';');
            }
            Stmt::MacroDef { name, parameters, body, .. } => {
                self.push_indent();
                self.output.push_str(&format!("macro {}(", name));
                for (i, param) in parameters.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.output.push_str(&param.name);
                    self.output.push_str(": ");
                    self.format_type(&param.ty);
                }
                self.output.push_str(") ");
                self.format_expr(body);
            }
            Stmt::ExternBlock { functions, .. } => {
                self.push_indent();
                self.output.push_str("extern \"C\" {\n");
                self.indent_level += 1;
                for func in functions {
                    self.format_stmt(func);
                    self.output.push('\n');
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Stmt::StructDef { name, type_params, fields, .. } => {
                self.push_indent();
                self.output.push_str(&format!("struct {}", name));
                self.format_type_params(type_params);
                self.output.push_str(" {\n");
                self.indent_level += 1;
                for field in fields {
                    self.push_indent();
                    self.output.push_str(&field.name);
                    self.output.push_str(": ");
                    self.format_type(&field.ty);
                    self.output.push_str(",\n");
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Stmt::EnumDef { name, type_params, variants, .. } => {
                self.push_indent();
                self.output.push_str(&format!("enum {}", name));
                self.format_type_params(type_params);
                self.output.push_str(" {\n");
                self.indent_level += 1;
                for (variant_name, variant_types) in variants {
                    self.push_indent();
                    self.output.push_str(variant_name);
                    if !variant_types.is_empty() {
                        self.output.push('(');
                        for (i, ty) in variant_types.iter().enumerate() {
                            if i > 0 { self.output.push_str(", "); }
                            self.format_type(ty);
                        }
                        self.output.push(')');
                    }
                    self.output.push_str(",\n");
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Stmt::TraitDef { name, type_params, methods, .. } => {
                self.push_indent();
                self.output.push_str("trait ");
                self.output.push_str(name);
                if !type_params.is_empty() {
                    let param_strs: Vec<String> = type_params.iter().map(|p| {
                        if p.bounds.is_empty() {
                            p.name.clone()
                        } else {
                            format!("{}: {}", p.name, p.bounds.join(" + "))
                        }
                    }).collect();
                    self.output.push_str(&format!("<{}>", param_strs.join(", ")));
                }
                self.output.push_str(" {\n");
                self.indent_level += 1;
                for (i, method) in methods.iter().enumerate() {
                    if i > 0 { self.output.push('\n'); }
                    self.format_stmt(method);
                    self.output.push('\n');
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Stmt::Impl { trait_name, target_name, type_params, methods, .. } => {
                self.push_indent();
                self.output.push_str("impl");
                if !type_params.is_empty() {
                    let param_strs: Vec<String> = type_params.iter().map(|p| {
                        if p.bounds.is_empty() {
                            p.name.clone()
                        } else {
                            format!("{}: {}", p.name, p.bounds.join(" + "))
                        }
                    }).collect();
                    self.output.push_str(&format!("<{}>", param_strs.join(", ")));
                }
                if let Some(t_name) = trait_name {
                    self.output.push_str(&format!(" {} for", t_name));
                }
                self.output.push_str(&format!(" {} {{\n", target_name));
                self.indent_level += 1;
                for (i, method) in methods.iter().enumerate() {
                    if i > 0 { self.output.push('\n'); }
                    self.format_stmt(method);
                    self.output.push('\n');
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
        }
    }

    fn format_type(&mut self, ty: &Type) {
        match ty {
            Type::Number => self.output.push_str("Number"),
            Type::Int => self.output.push_str("Int"),
            Type::String => self.output.push_str("String"),
            Type::Bool => self.output.push_str("Bool"),
            Type::Unit => self.output.push_str("()"),
            Type::Unknown => self.output.push_str("Unknown"),
            Type::Error => self.output.push_str("Error"),
            Type::Reference(inner, is_mut) => {
                self.output.push('&');
                if *is_mut {
                    self.output.push_str("mut ");
                }
                self.format_type(inner);
            }
            Type::Future(inner) => {
                self.output.push_str("Future<");
                self.format_type(inner);
                self.output.push('>');
            }
            Type::Function(params, ret) => {
                self.output.push_str("fn(");
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.format_type(p);
                }
                self.output.push_str(") -> ");
                self.format_type(ret);
            }
            Type::Tuple(elems) => {
                self.output.push('(');
                for (i, e) in elems.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.format_type(e);
                }
                self.output.push(')');
            }
            Type::Generic(name, args) => {
                self.output.push_str(name);
                if !args.is_empty() {
                    self.output.push('<');
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            self.output.push_str(", ");
                        }
                        self.format_type(arg);
                    }
                    self.output.push('>');
                }
            }
            Type::Meta(name) => {
                self.output.push_str(name);
            }
            Type::RawPointer(inner, is_mut) => {
                self.output.push('*');
                if *is_mut {
                    self.output.push_str("mut ");
                } else {
                    self.output.push_str("const ");
                }
                self.format_type(inner);
            }
            Type::Native(name) => {
                self.output.push_str(name);
            }
            Type::Struct(name) => {
                self.output.push_str(name);
            }
            Type::Array(inner) => {
                self.output.push('[');
                self.format_type(inner);
                self.output.push(']');
            }
            Type::Enum(name) => {
                self.output.push_str(name);
            }
            Type::Option(inner) => {
                self.output.push_str("Option<");
                self.format_type(inner);
                self.output.push('>');
            }
            Type::Result(ok, err) => {
                self.output.push_str("Result<");
                self.format_type(ok);
                self.output.push_str(", ");
                self.format_type(err);
                self.output.push('>');
            }
        }
    }

    fn format_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Number(n, _) => self.output.push_str(&format_float_literal(*n)),
            Expr::Int(n, _) => self.output.push_str(&n.to_string()),
            Expr::String(s, _) => self.output.push_str(&format!("\"{}\"", escape_string(s))),
            Expr::Bool(b, _) => self.output.push_str(if *b { "true" } else { "false" }),
            Expr::Identifier(name, _) => self.output.push_str(name),
            Expr::Unary { operator, operand, .. } => {
                match operator {
                    meridian_ast::UnaryOperator::Minus => self.output.push('-'),
                    meridian_ast::UnaryOperator::Not => self.output.push('!'),
                }
                self.format_expr(operand);
            }
            Expr::Binary { left, operator, right, .. } => {
                self.format_expr(left);
                self.output.push(' ');
                match operator {
                    BinaryOperator::Add => self.output.push('+'),
                    BinaryOperator::Subtract => self.output.push('-'),
                    BinaryOperator::Multiply => self.output.push('*'),
                    BinaryOperator::Divide => self.output.push('/'),
                    BinaryOperator::Modulo => self.output.push('%'),
                    BinaryOperator::Equal => self.output.push_str("=="),
                    BinaryOperator::NotEqual => self.output.push_str("!="),
                    BinaryOperator::LessThan => self.output.push('<'),
                    BinaryOperator::LessThanEqual => self.output.push_str("<="),
                    BinaryOperator::GreaterThan => self.output.push('>'),
                    BinaryOperator::GreaterThanEqual => self.output.push_str(">="),
                }
                self.output.push(' ');
                self.format_expr(right);
            }
            Expr::Assign { target, value, .. } => {
                self.format_expr(target);
                self.output.push_str(" = ");
                self.format_expr(value);
            }
            Expr::Call { callee, arguments, .. } => {
                self.format_expr(callee);
                self.output.push('(');
                for (i, arg) in arguments.iter().enumerate() {
                    self.format_expr(arg);
                    if i < arguments.len() - 1 {
                        self.output.push_str(", ");
                    }
                }
                self.output.push(')');
            }
            Expr::MethodCall { object, method_name, arguments, .. } => {
                self.format_expr(object);
                self.output.push('.');
                self.output.push_str(method_name);
                self.output.push('(');
                for (i, arg) in arguments.iter().enumerate() {
                    self.format_expr(arg);
                    if i < arguments.len() - 1 {
                        self.output.push_str(", ");
                    }
                }
                self.output.push(')');
            }
            Expr::Index { object, index, .. } => {
                self.format_expr(object);
                self.output.push('[');
                self.format_expr(index);
                self.output.push(']');
            }
            Expr::FieldAccess { object, field_name, .. } => {
                self.format_expr(object);
                self.output.push('.');
                self.output.push_str(field_name);
            }
            Expr::FieldAssign { object, field_name, value, .. } => {
                self.format_expr(object);
                self.output.push('.');
                self.output.push_str(field_name);
                self.output.push_str(" = ");
                self.format_expr(value);
            }
            Expr::StructInit { name, fields, .. } => {
                self.output.push_str(name);
                self.output.push_str(" { ");
                for (i, (k, v)) in fields.iter().enumerate() {
                    self.output.push_str(k);
                    self.output.push_str(": ");
                    self.format_expr(v);
                    if i < fields.len() - 1 {
                        self.output.push_str(", ");
                    }
                }
                self.output.push_str(" }");
            }
            Expr::ArrayInit { elements, .. } => {
                self.output.push('[');
                for (i, e) in elements.iter().enumerate() {
                    self.format_expr(e);
                    if i < elements.len() - 1 {
                        self.output.push_str(", ");
                    }
                }
                self.output.push(']');
            }
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.output.push_str("if ");
                self.format_expr(condition);
                self.output.push(' ');
                self.format_expr(then_branch);
                if let Some(else_branch) = else_branch {
                    self.output.push_str(" else ");
                    self.format_expr(else_branch);
                }
            }
            Expr::Block(statements, _) => {
                self.output.push_str("{\n");
                self.indent_level += 1;
                for stmt in statements {
                    self.format_stmt(stmt);
                    self.output.push('\n');
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Expr::Group(expr, _) => {
                self.output.push('(');
                self.format_expr(expr);
                self.output.push(')');
            }
            Expr::Range { start, end, inclusive, .. } => {
                self.format_expr(start);
                if *inclusive {
                    self.output.push_str("..=");
                } else {
                    self.output.push_str("..");
                }
                self.format_expr(end);
            }
            Expr::Borrow { expr, is_mut, .. } => {
                self.output.push('&');
                if *is_mut {
                    self.output.push_str("mut ");
                }
                self.format_expr(expr);
            }
            Expr::Dereference { expr, .. } => {
                self.output.push('*');
                self.format_expr(expr);
            }
            Expr::AsyncBlock { statements, .. } => {
                self.output.push_str("async {\n");
                self.indent_level += 1;
                for stmt in statements {
                    self.format_stmt(stmt);
                    self.output.push('\n');
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Expr::Await { expr, .. } => {
                self.format_expr(expr);
                self.output.push_str(".await");
            }
            Expr::Spawn { expr, .. } => {
                self.output.push_str("spawn ");
                self.format_expr(expr);
            }
            Expr::Error(_) => {
                self.output.push_str("/* error */");
            }

            Expr::UnsafeBlock { statements, .. } => {
                self.output.push_str("unsafe {\n");
                self.indent_level += 1;
                for stmt in statements {
                    self.format_stmt(stmt);
                    self.output.push('\n');
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Expr::MacroCall { macro_name, arguments, .. } => {
                self.output.push_str(macro_name);
                self.output.push_str("!(");
                for (i, arg) in arguments.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.format_expr(arg);
                }
                self.output.push(')');
            }
            Expr::Match { value, arms, .. } => {
                self.output.push_str("match ");
                self.format_expr(value);
                self.output.push_str(" {\n");
                self.indent_level += 1;
                for (pat, expr) in arms {
                    self.push_indent();
                    self.format_pattern(pat);
                    self.output.push_str(" => ");
                    self.format_expr(expr);
                    self.output.push_str(",\n");
                }
                self.indent_level -= 1;
                self.push_indent();
                self.output.push('}');
            }
            Expr::EnumInit { enum_name, variant_name, values, .. } => {
                self.output.push_str(enum_name);
                self.output.push_str("::");
                self.output.push_str(variant_name);
                if !values.is_empty() {
                    self.output.push('(');
                    for (i, v) in values.iter().enumerate() {
                        if i > 0 { self.output.push_str(", "); }
                        self.format_expr(v);
                    }
                    self.output.push(')');
                }
            }
            Expr::Try(expr, _) => {
                self.format_expr(expr);
                self.output.push('?');
            }
            Expr::Cast { expr, target_type, .. } => {
                self.format_expr(expr);
                self.output.push_str(" as ");
                self.format_type(target_type);
            }
            Expr::TupleInit { elements, .. } => {
                self.output.push('(');
                for (i, el) in elements.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.format_expr(el);
                }
                self.output.push(')');
            }
            Expr::TupleIndex { object, index, .. } => {
                self.format_expr(object);
                self.output.push('.');
                self.output.push_str(&index.to_string());
            }
            Expr::Closure { params, return_type, body, .. } => {
                self.output.push('|');
                for (i, (name, ty)) in params.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.output.push_str(name);
                    if let Some(t) = ty {
                        self.output.push_str(": ");
                        self.format_type(t);
                    }
                }
                self.output.push('|');
                if let Some(ret) = return_type {
                    self.output.push_str(" -> ");
                    self.format_type(ret);
                }
                self.output.push(' ');
                self.format_expr(body);
            }
        }
    }

    fn format_pattern(&mut self, pat: &meridian_ast::Pattern) {
        match pat {
            meridian_ast::Pattern::CatchAll(_) => self.output.push('_'),
            meridian_ast::Pattern::Identifier(name, _) => self.output.push_str(name),
            meridian_ast::Pattern::EnumVariant { enum_name, variant_name, binding_names, .. } => {
                self.output.push_str(enum_name);
                self.output.push_str("::");
                self.output.push_str(variant_name);
                if !binding_names.is_empty() {
                    self.output.push('(');
                    for (i, b) in binding_names.iter().enumerate() {
                        if i > 0 { self.output.push_str(", "); }
                        self.output.push_str(b);
                    }
                    self.output.push(')');
                }
            }
            meridian_ast::Pattern::Number(n, _) => self.output.push_str(&format_float_literal(*n)),
            meridian_ast::Pattern::Int(n, _) => self.output.push_str(&n.to_string()),
            meridian_ast::Pattern::String(s, _) => self.output.push_str(&format!("\"{}\"", escape_string(s))),
            meridian_ast::Pattern::Bool(b, _) => self.output.push_str(if *b { "true" } else { "false" }),
        }
    }

    fn format_type_params(&mut self, type_params: &[meridian_ast::TypeParam]) {
        if type_params.is_empty() {
            return;
        }
        self.output.push('<');
        for (i, tp) in type_params.iter().enumerate() {
            if i > 0 {
                self.output.push_str(", ");
            }
            self.output.push_str(&tp.name);
            if !tp.bounds.is_empty() {
                self.output.push_str(": ");
                self.output.push_str(&tp.bounds.join(" + "));
            }
        }
        self.output.push('>');
    }
}

fn format_float_literal(n: f64) -> String {
    let s = n.to_string();
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{}.0", s)
    }
}

fn escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\0' => out.push_str("\\0"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use meridian_lexer::Lexer;
    use meridian_parser::Parser;

    #[test]
    fn test_fmt_preserves_generics_attrs_docs_self_and_floats() {
        let src = r#"
/// Doc line 1
/// Doc line 2
#[test]
fn id<T>(x: T) -> T {
    x
}

struct Box<T> {
    val: T,
}

impl Box {
    fn get(&self) -> Int {
        1
    }
}

let f: Number = 1.0;
let s: String = "a\nb";
"#;
        let mut parser = Parser::new(Lexer::new(src));
        let prog = parser.parse_program();
        assert!(parser.diagnostics.is_empty(), "Parse errors: {:?}", parser.diagnostics);

        let formatted = Formatter::new().format_program(&prog);
        assert!(formatted.contains("/// Doc line 1"));
        assert!(formatted.contains("#[test]"));
        assert!(formatted.contains("fn id<T>"));
        assert!(formatted.contains("struct Box<T>"));
        assert!(formatted.contains("fn get(&self)"));
        assert!(formatted.contains("1.0"));
        assert!(formatted.contains(r#""a\nb""#));

        // Round-trip: formatted code must re-parse cleanly!
        let mut reparser = Parser::new(Lexer::new(&formatted));
        let _re_prog = reparser.parse_program();
        assert!(reparser.diagnostics.is_empty(), "Re-parse errors: {:?}", reparser.diagnostics);
    }
}
