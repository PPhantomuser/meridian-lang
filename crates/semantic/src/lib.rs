use std::collections::HashMap;
use meridian_ast::{BinaryOperator, Expr, Program, Stmt, Type};
use meridian_diagnostics::{Diagnostic, DiagnosticCategory, Span};

#[derive(Clone, Default)]
pub struct SemanticIndex {
    pub usages: HashMap<Span, Span>,
    pub definitions: HashMap<String, Span>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum BorrowKind {
    Shared,
    Exclusive,
}

#[derive(Clone)]
struct SymbolInfo {
    ty: Type,
    mutable: bool,
    span: Span,
    borrows: Vec<(BorrowKind, usize)>,
}

#[derive(Clone)]
struct FunctionSignature {
    parameters: Vec<Type>,
    return_type: Type,
    span: Span,
    is_extern: bool,
    type_params: Vec<meridian_ast::TypeParam>,
}

#[derive(Clone)]
struct MacroDefinition {
    parameters: Vec<meridian_ast::Parameter>,
    body: Expr,
}

#[derive(Clone)]
#[allow(dead_code)]
struct StructSignature {
    fields: Vec<(String, Type)>,
    span: Span,
    type_params: Vec<meridian_ast::TypeParam>,
}

#[derive(Clone)]
#[allow(dead_code)]
struct EnumSignature {
    variants: Vec<(String, Vec<Type>)>,
    span: Span,
    type_params: Vec<meridian_ast::TypeParam>,
}

#[derive(Clone)]
struct TraitSignature {
    methods: HashMap<String, FunctionSignature>,
    #[allow(dead_code)]
    span: Span,
    #[allow(dead_code)]
    type_params: Vec<meridian_ast::TypeParam>,
}

pub struct SemanticAnalyzer {
    next_monomorphize_id: u32,
    pub diagnostics: Vec<Diagnostic>,
    scopes: Vec<HashMap<String, SymbolInfo>>,
    functions: HashMap<String, FunctionSignature>,
    macros: HashMap<String, MacroDefinition>,
    structs: HashMap<String, StructSignature>,
    enums: HashMap<String, EnumSignature>,
    traits: HashMap<String, TraitSignature>,
    methods: HashMap<String, HashMap<String, FunctionSignature>>,
    
    // For monomorphization
    generic_functions: HashMap<String, Stmt>,
    generic_structs: HashMap<String, Stmt>,
    generic_enums: HashMap<String, Stmt>,
    monomorphized_stmts: Vec<Stmt>,

    current_function_return_type: Option<Type>,
    current_function_effects: Option<Vec<String>>,
    function_effects: HashMap<String, Vec<String>>,
    current_impl_target: Option<String>,
    in_loop_depth: usize,
    in_for_iterable: bool,
    macro_expansion_depth: usize,
    in_unsafe_block: bool,
    pub index: SemanticIndex,
    pub type_map: std::collections::HashMap<Span, Type>,
    pub resolved_names: std::collections::HashMap<Span, String>,
    pub capabilities: std::collections::HashSet<String>,
    pub auto_borrows: std::collections::HashSet<Span>,
}

impl Default for SemanticAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl SemanticAnalyzer {
    pub fn new() -> Self {
        let mut analyzer = Self {
            diagnostics: Vec::new(),
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            macros: HashMap::new(),
            structs: HashMap::new(),
            enums: HashMap::new(),
            traits: HashMap::new(),
            methods: HashMap::new(),
            generic_functions: HashMap::new(),
            generic_structs: HashMap::new(),
            generic_enums: HashMap::new(),
            monomorphized_stmts: Vec::new(),
            next_monomorphize_id: 1,
            current_function_return_type: None,
            current_function_effects: None,
            function_effects: HashMap::new(),
            current_impl_target: None,
            in_loop_depth: 0,
            in_for_iterable: false,
            macro_expansion_depth: 0,
            in_unsafe_block: false,
            index: SemanticIndex::default(),
            type_map: std::collections::HashMap::new(),
            resolved_names: std::collections::HashMap::new(),
            capabilities: std::collections::HashSet::new(),
            auto_borrows: std::collections::HashSet::new(),
        };
        // Register standard library
        let native_funcs = vec![
            ("print", vec![Type::Unknown], Type::Unit),
            ("read_file", vec![Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("assert", vec![Type::Bool], Type::Unit),
            ("hashmap_new", vec![], Type::Native("HashMap".to_string())),
            ("hashmap_insert", vec![Type::Native("HashMap".to_string()), Type::String, Type::Unknown], Type::Unknown),
            ("hashmap_get", vec![Type::Native("HashMap".to_string()), Type::String], Type::Option(Box::new(Type::Unknown))),
            ("hashset_new", vec![], Type::Native("HashSet".to_string())),
            ("hashset_insert", vec![Type::Native("HashSet".to_string()), Type::String], Type::Unknown),
            ("hashset_contains", vec![Type::Native("HashSet".to_string()), Type::String], Type::Bool),
            ("vecdeque_new", vec![], Type::Native("VecDeque".to_string())),
            ("vecdeque_push_back", vec![Type::Native("VecDeque".to_string()), Type::Unknown], Type::Unknown),
            ("vecdeque_pop_front", vec![Type::Native("VecDeque".to_string())], Type::Option(Box::new(Type::Unknown))),
            ("tcp_bind", vec![Type::String], Type::Result(Box::new(Type::Native("TcpListener".to_string())), Box::new(Type::String))),
            ("tcp_accept", vec![Type::Native("TcpListener".to_string())], Type::Result(Box::new(Type::Native("TcpStream".to_string())), Box::new(Type::String))),
            ("tcp_read", vec![Type::Native("TcpStream".to_string())], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("tcp_write", vec![Type::Native("TcpStream".to_string()), Type::String], Type::Result(Box::new(Type::Bool), Box::new(Type::String))),
            ("file_write", vec![Type::String, Type::String], Type::Result(Box::new(Type::Bool), Box::new(Type::String))),
            ("file_append", vec![Type::String, Type::String], Type::Result(Box::new(Type::Bool), Box::new(Type::String))),
            ("file_delete", vec![Type::String], Type::Result(Box::new(Type::Bool), Box::new(Type::String))),
            ("file_exists", vec![Type::String], Type::Bool),
            ("process_output", vec![Type::String, Type::Unknown], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("dlopen", vec![Type::String], Type::Result(Box::new(Type::Native("Library".to_string())), Box::new(Type::String))),
            ("dlsym", vec![Type::Native("Library".to_string()), Type::String, Type::String], Type::Option(Box::new(Type::Native("Function".to_string())))),
            ("dlcall", vec![Type::Native("Function".to_string()), Type::Unknown], Type::Result(Box::new(Type::Unknown), Box::new(Type::String))),
            ("string_split", vec![Type::String, Type::String], Type::Array(Box::new(Type::String))),
            ("string_contains", vec![Type::String, Type::String], Type::Bool),
            ("string_substring", vec![Type::String, Type::Int, Type::Int], Type::String),
            ("json_parse", vec![Type::String], Type::Result(Box::new(Type::Unknown), Box::new(Type::String))),
            ("json_stringify", vec![Type::Unknown], Type::String),
            ("string_trim", vec![Type::String], Type::String),
            ("string_replace", vec![Type::String, Type::String, Type::String], Type::String),
            ("assert_eq", vec![Type::Unknown, Type::Unknown], Type::Unit),
            ("len", vec![Type::Unknown], Type::Int),
            ("array_push", vec![Type::Array(Box::new(Type::Unknown)), Type::Unknown], Type::Unit),
            ("array_pop", vec![Type::Array(Box::new(Type::Unknown))], Type::Option(Box::new(Type::Unknown))),
            ("read_dir", vec![Type::String], Type::Result(Box::new(Type::Array(Box::new(Type::String))), Box::new(Type::String))),
            ("env_var", vec![Type::String], Type::Option(Box::new(Type::String))),
            ("env_args", vec![], Type::Array(Box::new(Type::String))),
            ("time_now_ms", vec![], Type::Int),
            ("sleep_ms", vec![Type::Int], Type::Unit),
            ("math_sqrt", vec![Type::Number], Type::Number),
            ("math_pow", vec![Type::Number, Type::Number], Type::Number),
            ("math_floor", vec![Type::Number], Type::Number),
            ("math_ceil", vec![Type::Number], Type::Number),
            ("sha256", vec![Type::String], Type::String),
            ("hmac_sha256", vec![Type::String, Type::String], Type::String),
            ("uuid_v4", vec![], Type::String),
            ("http_get", vec![Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("http_post", vec![Type::String, Type::String, Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("sqlite_open", vec![Type::String], Type::Result(Box::new(Type::Int), Box::new(Type::String))),
            ("sqlite_exec", vec![Type::Int, Type::String], Type::Result(Box::new(Type::Int), Box::new(Type::String))),
            ("sqlite_query", vec![Type::Int, Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("spawn_thread", vec![Type::Function(vec![], Box::new(Type::Int))], Type::Int),
            ("thread_join", vec![Type::Int], Type::Int),
            ("channel_new", vec![], Type::Int),
            ("send", vec![Type::Int, Type::Int], Type::Int),
            ("recv", vec![Type::Int], Type::Int),
            ("py_eval", vec![Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("py_call", vec![Type::String, Type::String, Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("regex_match", vec![Type::String, Type::String], Type::Bool),
            ("regex_find", vec![Type::String, Type::String], Type::Option(Box::new(Type::String))),
            ("regex_replace", vec![Type::String, Type::String, Type::String], Type::String),
            ("time_format_iso", vec![Type::Int, Type::Int], Type::String),
            ("time_parse_iso", vec![Type::String], Type::Result(Box::new(Type::Int), Box::new(Type::String))),
            ("time_add_days", vec![Type::Int, Type::Int], Type::Int),
            ("time_diff_ms", vec![Type::Int, Type::Int], Type::Int),
            ("weak_new", vec![Type::Unknown], Type::Int),
            ("weak_upgrade", vec![Type::Int], Type::Option(Box::new(Type::Unknown))),
            ("weak_drop", vec![Type::Int], Type::Int),
            ("arc_refcount", vec![Type::Unknown], Type::Int),
            ("http_serve_once", vec![Type::String, Type::Int, Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
            ("ws_handshake", vec![Type::String], Type::String),
            ("redis_connect", vec![Type::String], Type::Result(Box::new(Type::Int), Box::new(Type::String))),
            ("redis_cmd", vec![Type::Int, Type::String], Type::Result(Box::new(Type::String), Box::new(Type::String))),
        ];

        for (name, params, ret) in native_funcs {
            analyzer.register_native_function(name, params, ret);
        }
        analyzer
    }

    pub fn register_native_function(&mut self, name: &str, params: Vec<Type>, ret: Type) {
        self.functions.insert(name.to_string(), FunctionSignature {
            parameters: params,
            return_type: ret,
            span: Span::new(0, 0),
            is_extern: false,
            type_params: vec![],
        });
    }

    fn types_compatible(&self, expected: &Type, actual: &Type) -> bool {
        if expected == actual {
            return true;
        }
        if *expected == Type::Unknown || *actual == Type::Unknown || *expected == Type::Error || *actual == Type::Error {
            return true;
        }
        match (expected, actual) {
            (Type::Struct(n1), Type::Struct(n2)) | (Type::Enum(n1), Type::Enum(n2)) => {
                if n2.starts_with(&format!("{}_", n1)) {
                    return true;
                }
                false
            }
            (Type::Result(ok1, err1), Type::Result(ok2, err2)) => {
                self.types_compatible(ok1, ok2) && self.types_compatible(err1, err2)
            }
            (Type::Option(inner1), Type::Option(inner2)) => {
                self.types_compatible(inner1, inner2)
            }
            (Type::Array(inner1), Type::Array(inner2)) => {
                self.types_compatible(inner1, inner2)
            }
            (Type::Tuple(e1), Type::Tuple(e2)) => {
                e1.len() == e2.len() && e1.iter().zip(e2.iter()).all(|(a, b)| self.types_compatible(a, b))
            }
            (Type::Future(inner1), Type::Future(inner2)) => {
                self.types_compatible(inner1, inner2)
            }
            (Type::Function(p1, r1), Type::Function(p2, r2)) => {
                p1.len() == p2.len()
                    && p1.iter().zip(p2.iter()).all(|(a, b)| self.types_compatible(a, b))
                    && self.types_compatible(r1, r2)
            }
            (Type::Reference(inner1, mut1), Type::Reference(inner2, mut2))
            | (Type::RawPointer(inner1, mut1), Type::RawPointer(inner2, mut2)) => {
                (*mut1 == *mut2 || (!*mut1 && *mut2)) && self.types_compatible(inner1, inner2)
            }
            _ => false,
        }
    }

    fn check_builtin_arity(&mut self, method_name: &str, expected: usize, got: usize, span: Span) -> bool {
        if expected != got {
            self.diagnostics.push(Diagnostic::new(
                format!("Method '{}' expects {} argument(s), but {} were provided", method_name, expected, got),
                "MER0110".to_string(),
                span,
                DiagnosticCategory::Semantic,
                None,
            ));
            false
        } else {
            true
        }
    }

    fn analyze_builtin_method(
        &mut self,
        obj_ty: &Type,
        method_name: &str,
        arg_types: &[Type],
        arguments: &[Expr],
        span: Span,
    ) -> Option<Type> {
        let base_ty = match obj_ty {
            Type::Reference(inner, _) => inner.as_ref(),
            other => other,
        };
        match base_ty {
            Type::Array(elem_ty) => match method_name {
                "len" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "array_len".to_string());
                    Some(Type::Int)
                }
                "push" => {
                    if self.check_builtin_arity(method_name, 1, arg_types.len(), span)
                        && !self.types_compatible(elem_ty, &arg_types[0])
                    {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Type mismatch in 'push': expected {:?}, found {:?}", elem_ty, arg_types[0]),
                            "MER0102".to_string(),
                            arguments[0].span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    self.resolved_names.insert(span, "array_push".to_string());
                    Some(Type::Unit)
                }
                "pop" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "array_pop".to_string());
                    Some(Type::Option(elem_ty.clone()))
                }
                "map" => {
                    let ret_ty = if self.check_builtin_arity(method_name, 1, arg_types.len(), span) {
                        if let Type::Function(params, ret) = &arg_types[0] {
                            if params.len() != 1 || !self.types_compatible(elem_ty, &params[0]) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Type mismatch in 'map' closure: expected fn({:?}) -> _, found {:?}", elem_ty, arg_types[0]),
                                    "MER0102".to_string(),
                                    arguments[0].span(),
                                    DiagnosticCategory::Type,
                                    None,
                                ));
                            }
                            (**ret).clone()
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("'map' expects a closure fn({:?}) -> U, found {:?}", elem_ty, arg_types[0]),
                                "MER0102".to_string(),
                                arguments[0].span(),
                                DiagnosticCategory::Type,
                                None,
                            ));
                            Type::Error
                        }
                    } else {
                        Type::Error
                    };
                    self.resolved_names.insert(span, "__builtin_array_map".to_string());
                    Some(Type::Array(Box::new(ret_ty)))
                }
                "filter" => {
                    if self.check_builtin_arity(method_name, 1, arg_types.len(), span) {
                        if let Type::Function(params, ret) = &arg_types[0] {
                            if params.len() != 1 || !self.types_compatible(elem_ty, &params[0]) || !self.types_compatible(&Type::Bool, ret) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Type mismatch in 'filter' closure: expected fn({:?}) -> Bool, found {:?}", elem_ty, arg_types[0]),
                                    "MER0102".to_string(),
                                    arguments[0].span(),
                                    DiagnosticCategory::Type,
                                    None,
                                ));
                            }
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("'filter' expects a closure fn({:?}) -> Bool, found {:?}", elem_ty, arg_types[0]),
                                "MER0102".to_string(),
                                arguments[0].span(),
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    }
                    self.resolved_names.insert(span, "__builtin_array_filter".to_string());
                    Some(Type::Array(elem_ty.clone()))
                }
                _ => None,
            },
            Type::Int => match method_name {
                "to_string" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "int_to_string".to_string());
                    Some(Type::String)
                }
                _ => None,
            },
            Type::Number => match method_name {
                "to_string" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "number_to_string".to_string());
                    Some(Type::String)
                }
                _ => None,
            },
            Type::Bool => match method_name {
                "to_string" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "bool_to_string".to_string());
                    Some(Type::String)
                }
                _ => None,
            },
            Type::String => match method_name {
                "to_string" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "string_to_string".to_string());
                    Some(Type::String)
                }
                "len" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "string_len".to_string());
                    Some(Type::Int)
                }
                "contains" => {
                    if self.check_builtin_arity(method_name, 1, arg_types.len(), span)
                        && !self.types_compatible(&Type::String, &arg_types[0])
                    {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Type mismatch in 'contains': expected String, found {:?}", arg_types[0]),
                            "MER0102".to_string(),
                            arguments[0].span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    self.resolved_names.insert(span, "string_contains".to_string());
                    Some(Type::Bool)
                }
                "trim" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "string_trim".to_string());
                    Some(Type::String)
                }
                _ => None,
            },
            Type::Option(inner) => match method_name {
                "is_some" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "__builtin_is_variant_0".to_string());
                    Some(Type::Bool)
                }
                "is_none" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "__builtin_is_variant_1".to_string());
                    Some(Type::Bool)
                }
                "unwrap_or" => {
                    if self.check_builtin_arity(method_name, 1, arg_types.len(), span)
                        && !self.types_compatible(inner, &arg_types[0])
                    {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Type mismatch in 'unwrap_or': expected {:?}, found {:?}", inner, arg_types[0]),
                            "MER0102".to_string(),
                            arguments[0].span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    self.resolved_names.insert(span, "__builtin_unwrap_or".to_string());
                    Some(inner.as_ref().clone())
                }
                "unwrap" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "__builtin_unwrap".to_string());
                    Some(inner.as_ref().clone())
                }
                _ => None,
            },
            Type::Result(ok_ty, _) => match method_name {
                "is_ok" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "__builtin_is_variant_0".to_string());
                    Some(Type::Bool)
                }
                "is_err" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "__builtin_is_variant_1".to_string());
                    Some(Type::Bool)
                }
                "unwrap_or" => {
                    if self.check_builtin_arity(method_name, 1, arg_types.len(), span)
                        && !self.types_compatible(ok_ty, &arg_types[0])
                    {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Type mismatch in 'unwrap_or': expected {:?}, found {:?}", ok_ty, arg_types[0]),
                            "MER0102".to_string(),
                            arguments[0].span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    self.resolved_names.insert(span, "__builtin_unwrap_or".to_string());
                    Some(ok_ty.as_ref().clone())
                }
                "unwrap" => {
                    self.check_builtin_arity(method_name, 0, arg_types.len(), span);
                    self.resolved_names.insert(span, "__builtin_unwrap".to_string());
                    Some(ok_ty.as_ref().clone())
                }
                _ => None,
            },
            _ => None,
        }
    }

    #[allow(clippy::collapsible_match)]
    fn resolve_type(&mut self, ty: &mut Type, span: Span) {
        if let Type::Struct(name) = ty {
            if name == "Self" {
                if let Some(target) = &self.current_impl_target {
                    *ty = Type::Struct(target.clone());
                }
            }
        }
        match ty {
            Type::Struct(name) => {
                if self.enums.contains_key(name) || self.generic_enums.contains_key(name) {
                    *ty = Type::Enum(name.clone());
                } else if matches!(name.as_str(), "HashMap" | "HashSet" | "VecDeque" | "TcpListener" | "TcpStream" | "Library" | "Function") {
                    *ty = Type::Native(name.clone());
                } else if !self.structs.contains_key(name) && !self.generic_structs.contains_key(name) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Unknown type '{}'", name),
                        "MER0100".to_string(),
                        span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                    *ty = Type::Error;
                }
            }
            Type::Reference(inner, _) => self.resolve_type(inner, span),
            Type::Future(inner) => self.resolve_type(inner, span),
            Type::Function(params, ret) => {
                for p in params.iter_mut() {
                    self.resolve_type(p, span);
                }
                self.resolve_type(ret, span);
            }
            Type::Generic(name, type_args) => {
                for arg in type_args.iter_mut() {
                    self.resolve_type(arg, span);
                }
                
                let type_args_strings: Vec<String> = type_args.iter().map(meridian_ast::type_to_string).collect();
                let mono_name = format!("{}_{}", name, type_args_strings.join("_"));
                self.resolved_names.insert(span, mono_name.clone());
                
                if self.structs.contains_key(&mono_name) {
                    *ty = Type::Struct(mono_name);
                } else if self.enums.contains_key(&mono_name) {
                    *ty = Type::Enum(mono_name);
                } else if let Some(generic_stmt) = self.generic_structs.get(name).cloned() {
                    if let Stmt::StructDef { type_params, fields: _, .. } = &generic_stmt {
                        if type_params.len() != type_args.len() {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Struct '{}' expects {} type arguments, but {} were provided", name, type_params.len(), type_args.len()),
                                "MER0200".to_string(),
                                span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            *ty = Type::Error;
                            return;
                        }
                        
                        let mut type_bindings = HashMap::new();
                        for (i, param) in type_params.iter().enumerate() {
                                                        type_bindings.insert(param.name.clone(), type_args[i].clone());
                            for bound in &param.bounds {
                                let arg_name = meridian_ast::type_to_string(&type_args[i]);
                                let cap_str = format!("{} implements {}", arg_name, bound);
                                if !self.capabilities.contains(&cap_str) {
                                    self.diagnostics.push(Diagnostic::new(
                                        format!("Type '{}' does not implement required trait '{}'", arg_name, bound),
                                        "MER0107".to_string(),
                                        span,
                                        DiagnosticCategory::Type,
                                        None,
                                    ));
                                }
                            }
                        }
                        
                        let mono_id = self.next_monomorphize_id;
                        self.next_monomorphize_id += 1;
                        let mut mono_stmt = generic_stmt.monomorphize(&type_bindings, mono_id);
                        if let Stmt::StructDef { name: mono_stmt_name, fields, .. } = &mut mono_stmt {
                            *mono_stmt_name = mono_name.clone();
                            let mut field_map = Vec::new();
                            for field in fields {
                                field_map.push((field.name.clone(), field.ty.clone()));
                            }
                            self.structs.insert(mono_name.clone(), StructSignature {
                                fields: field_map,
                                span,
                                type_params: vec![],
                            });
                        }
                        self.monomorphized_stmts.push(mono_stmt);
                        *ty = Type::Struct(mono_name);
                    }
                } else if let Some(generic_stmt) = self.generic_enums.get(name).cloned() {
                    if let Stmt::EnumDef { type_params, variants: _, .. } = &generic_stmt {
                        if type_params.len() != type_args.len() {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Enum '{}' expects {} type arguments, but {} were provided", name, type_params.len(), type_args.len()),
                                "MER0200".to_string(),
                                span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            *ty = Type::Error;
                            return;
                        }
                        
                        let mut type_bindings = HashMap::new();
                        for (i, param) in type_params.iter().enumerate() {
                                                        type_bindings.insert(param.name.clone(), type_args[i].clone());
                            for bound in &param.bounds {
                                let arg_name = meridian_ast::type_to_string(&type_args[i]);
                                let cap_str = format!("{} implements {}", arg_name, bound);
                                if !self.capabilities.contains(&cap_str) {
                                    self.diagnostics.push(Diagnostic::new(
                                        format!("Type '{}' does not implement required trait '{}'", arg_name, bound),
                                        "MER0107".to_string(),
                                        span,
                                        DiagnosticCategory::Type,
                                        None,
                                    ));
                                }
                            }
                        }
                        
                        let mono_id = self.next_monomorphize_id;
                        self.next_monomorphize_id += 1;
                        let mut mono_stmt = generic_stmt.monomorphize(&type_bindings, mono_id);
                        if let Stmt::EnumDef { name: mono_stmt_name, variants, .. } = &mut mono_stmt {
                            *mono_stmt_name = mono_name.clone();
                            let mut var_map = Vec::new();
                            for (vname, vtypes) in variants {
                                let mut new_vtypes = Vec::new();
                                for ty in vtypes {
                                    let mut new_ty = ty.clone();
                                    if let Some(resolved) = type_bindings.get(&meridian_ast::type_to_string(&new_ty)) {
                                        new_ty = resolved.clone();
                                    }
                                    new_vtypes.push(new_ty);
                                }
                                var_map.push((vname.clone(), new_vtypes));
                            }
                            self.enums.insert(mono_name.clone(), EnumSignature {
                                variants: var_map,
                                span,
                                type_params: vec![],
                            });
                        }
                        self.monomorphized_stmts.push(mono_stmt);
                        *ty = Type::Enum(mono_name);
                    }
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Unknown generic type '{}'", name),
                        "MER0201".to_string(),
                        span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                    *ty = Type::Error;
                }
            }
            Type::Option(inner) => self.resolve_type(inner, span),
            Type::Result(ok, err) => {
                self.resolve_type(ok, span);
                self.resolve_type(err, span);
            }
            Type::Array(inner) => self.resolve_type(inner, span),
            Type::Tuple(elems) => {
                for e in elems.iter_mut() {
                    self.resolve_type(e, span);
                }
            }
            Type::RawPointer(inner, _) => self.resolve_type(inner, span),
            _ => {}
        }
    }

    fn enter_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn exit_scope(&mut self) {
        self.scopes.pop();
        let current_depth = self.scopes.len();
        for scope in self.scopes.iter_mut() {
            for info in scope.values_mut() {
                info.borrows.retain(|(_, depth)| *depth <= current_depth);
            }
        }
    }

    #[allow(clippy::map_entry)]
    fn declare_variable(&mut self, name: String, ty: Type, mutable: bool, span: Span) {
        if let Some(scope) = self.scopes.last_mut() {
            if scope.contains_key(&name) {
                self.diagnostics.push(Diagnostic::new(
                    format!("Variable '{}' is already declared in this scope", name),
                    "MER0103".to_string(),
                    span,
                    DiagnosticCategory::Semantic,
                    Some("Use a different name or mutate the existing variable.".to_string()),
                ));
            } else {
                self.index.definitions.insert(name.clone(), span);
                scope.insert(name, SymbolInfo { ty, mutable, span, borrows: Vec::new() });
            }
        }
    }

    fn borrow_variable(&mut self, name: &str, kind: BorrowKind, span: Span) -> bool {
        let borrow_depth = self.scopes.len();
        for scope in self.scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                if kind == BorrowKind::Exclusive {
                    if !info.borrows.is_empty() {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Cannot borrow '{}' mutably because it is already borrowed", name),
                            "MER0120".to_string(),
                            span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                        return false;
                    }
                    if !info.mutable {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Cannot borrow immutable variable '{}' mutably", name),
                            "MER0121".to_string(),
                            span,
                            DiagnosticCategory::Semantic,
                            Some("Declare the variable as 'mut'.".to_string()),
                        ));
                        return false;
                    }
                } else if info.borrows.iter().any(|(k, _)| *k == BorrowKind::Exclusive) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot borrow '{}' immutably because it is already borrowed mutably", name),
                        "MER0122".to_string(),
                        span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                    return false;
                }
                info.borrows.push((kind, borrow_depth));
                return true;
            }
        }
        false
    }

    fn lookup_variable(&self, name: &str) -> Option<SymbolInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info.clone());
            }
        }
        None
    }

    pub fn get_monomorphized_statements(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        std::mem::swap(&mut stmts, &mut self.monomorphized_stmts);
        stmts
    }

    pub fn get_struct_layouts(&self) -> std::collections::HashMap<String, Vec<String>> {
        let mut layouts = std::collections::HashMap::new();
        for (name, sig) in &self.structs {
            let field_names: Vec<String> = sig.fields.iter().map(|(n, _)| n.clone()).collect();
            layouts.insert(name.clone(), field_names);
        }
        layouts
    }

    pub fn get_enum_layouts(&self) -> std::collections::HashMap<String, Vec<String>> {
        let mut layouts = std::collections::HashMap::new();
        for (name, sig) in &self.enums {
            let variant_names: Vec<String> = sig.variants.iter().map(|(n, _)| n.clone()).collect();
            layouts.insert(name.clone(), variant_names);
        }
        layouts.insert("Result".to_string(), vec!["Ok".to_string(), "Err".to_string()]);
        layouts.insert("Option".to_string(), vec!["Some".to_string(), "None".to_string()]);
        layouts
    }

    pub fn analyze_program(&mut self, program: &Program) {
        // Pass 1: Hoist functions
        for stmt in &program.statements {
            if let Stmt::Function { name, type_params, parameters, return_type, span, .. } = stmt {
                if self.functions.contains_key(name) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Function '{}' is already defined", name),
                        "MER0109".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                } else {
                    let param_types = parameters.iter().map(|p| p.ty.clone()).collect();
                    self.functions.insert(name.clone(), FunctionSignature {
                        parameters: param_types,
                        return_type: return_type.clone(),
                        span: *span,
                        is_extern: false,
                        type_params: type_params.clone(),
                    });
                    self.index.definitions.insert(name.clone(), *span);
                    if !type_params.is_empty() {
                        self.generic_functions.insert(name.clone(), stmt.clone());
                    }
                }
            } else if let Stmt::ExternBlock { functions, .. } = stmt {
                for func in functions {
                    if let Stmt::Function { name, type_params, parameters, return_type, span, .. } = func {
                        if self.functions.contains_key(name) {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Function '{}' is already defined", name),
                                "MER0109".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                None,
                            ));
                        } else {
                            let param_types = parameters.iter().map(|p| p.ty.clone()).collect();
                            self.functions.insert(name.clone(), FunctionSignature {
                                parameters: param_types,
                                return_type: return_type.clone(),
                                span: *span,
                                is_extern: true,
                                type_params: type_params.clone(),
                            });
                            self.index.definitions.insert(name.clone(), *span);
                            if !type_params.is_empty() {
                                self.generic_functions.insert(name.clone(), func.clone());
                            }
                        }
                    }
                }
            } else if let Stmt::StructDef { name, type_params, fields, span } = stmt {
                let mut field_map = Vec::new();
                for field in fields {
                    field_map.push((field.name.clone(), field.ty.clone()));
                }
                self.structs.insert(name.clone(), StructSignature { fields: field_map, span: *span, type_params: type_params.clone() });
                self.index.definitions.insert(name.clone(), *span);
                if !type_params.is_empty() {
                    self.generic_structs.insert(name.clone(), stmt.clone());
                }
            } else if let Stmt::EnumDef { name, type_params, variants, span } = stmt {
                let mut var_map = Vec::new();
                for (vname, vtypes) in variants {
                    var_map.push((vname.clone(), vtypes.clone()));
                }
                self.enums.insert(name.clone(), EnumSignature { variants: var_map, span: *span, type_params: type_params.clone() });
                self.index.definitions.insert(name.clone(), *span);
                if !type_params.is_empty() {
                    self.generic_enums.insert(name.clone(), stmt.clone());
                }
            } else if let Stmt::TraitDef { name, type_params, methods, span } = stmt {
                let mut trait_methods = HashMap::new();
                for method in methods {
                    if let Stmt::Function { name: m_name, type_params: m_type_params, parameters: m_parameters, return_type: m_return_type, span: m_span, .. } = method {
                        let param_types = m_parameters.iter().map(|p| p.ty.clone()).collect();
                        trait_methods.insert(m_name.clone(), FunctionSignature {
                            parameters: param_types,
                            return_type: m_return_type.clone(),
                            span: *m_span,
                            is_extern: false,
                            type_params: m_type_params.clone(),
                        });
                    }
                }
                self.traits.insert(name.clone(), TraitSignature {
                    methods: trait_methods,
                    span: *span,
                    type_params: type_params.clone(),
                });
                self.index.definitions.insert(name.clone(), *span);
            } else if let Stmt::Impl { trait_name: _, target_name, type_params: _, methods, span: _ } = stmt {
                let target_methods = self.methods.entry(target_name.clone()).or_default();
                for method in methods {
                    if let Stmt::Function { name: m_name, type_params: m_type_params, parameters: m_parameters, return_type: m_return_type, span: m_span, .. } = method {
                        let mut param_types = Vec::new();
                        for p in m_parameters {
                            let mut ty = p.ty.clone();
                            // Expand `Self` to `target_name`
                            let replacement_ty = if self.enums.contains_key(target_name) || self.generic_enums.contains_key(target_name) {
                                Type::Enum(target_name.clone())
                            } else {
                                Type::Struct(target_name.clone())
                            };
                            if let Type::Struct(n) = &ty {
                                if n == "Self" {
                                    ty = replacement_ty.clone();
                                }
                            } else if let Type::Reference(inner, is_mut) = &ty {
                                if let Type::Struct(n) = &**inner {
                                    if n == "Self" {
                                        ty = Type::Reference(Box::new(replacement_ty.clone()), *is_mut);
                                    }
                                }
                            }
                            param_types.push(ty);
                        }
                        
                        target_methods.insert(m_name.clone(), FunctionSignature {
                            parameters: param_types,
                            return_type: m_return_type.clone(),
                            span: *m_span,
                            is_extern: false,
                            type_params: m_type_params.clone(),
                        });
                        
                        // We also need to add them to `self.functions` as mangled names for generic monomorphization to work!
                        let mangled_name = format!("{}_{}", target_name, m_name);
                        self.functions.insert(mangled_name.clone(), FunctionSignature {
                            parameters: target_methods.get(m_name).unwrap().parameters.clone(),
                            return_type: m_return_type.clone(),
                            span: *m_span,
                            is_extern: false,
                            type_params: m_type_params.clone(),
                        });
                    }
                }
            }
        }

        // Pass 1.5: Resolve types (upgrade Struct to Enum if it's actually an Enum)
        let mut resolved_functions = self.functions.clone();
        for (_, sig) in resolved_functions.iter_mut() {
            if sig.type_params.is_empty() {
                let span = sig.span;
                for p in &mut sig.parameters {
                    self.resolve_type(p, span);
                }
                self.resolve_type(&mut sig.return_type, span);
            }
        }
        self.functions = resolved_functions;

        let mut resolved_structs = self.structs.clone();
        for (_, sig) in resolved_structs.iter_mut() {
            if sig.type_params.is_empty() {
                let span = sig.span;
                for (_, ty) in sig.fields.iter_mut() {
                    self.resolve_type(ty, span);
                }
            }
        }
        self.structs = resolved_structs;

        let mut resolved_enums = self.enums.clone();
        for (_, sig) in resolved_enums.iter_mut() {
            if sig.type_params.is_empty() {
                let span = sig.span;
                for (_, ty) in sig.variants.iter_mut() {
                    for t in ty.iter_mut() {
                        self.resolve_type(t, span);
                    }
                }
            }
        }
        self.enums = resolved_enums;

        // Pass 2: Analyze everything
        for stmt in &program.statements {
            self.analyze_statement(stmt);
        }

        // Pass 3: Analyze monomorphized statements
        let mut analyzed_count = 0;
        while analyzed_count < self.monomorphized_stmts.len() {
            let stmt = self.monomorphized_stmts[analyzed_count].clone();
            self.analyze_statement(&stmt);
            analyzed_count += 1;
        }
    }

    fn analyze_statement(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { name, mutable, type_annotation, initializer, span } => {
                let init_type = self.analyze_expression(initializer);
                let mut resolved_type = type_annotation.clone();
                if let Some(t) = &mut resolved_type {
                    self.resolve_type(t, *span);
                }
                let final_type = if let Some(annotated_type) = &resolved_type {
                    if !self.types_compatible(annotated_type, &init_type) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Type mismatch: expected {:?}, found {:?}", annotated_type, init_type),
                            "MER0102".to_string(),
                            initializer.span(),
                            DiagnosticCategory::Type,
                            Some("Ensure the initializer matches the declared type.".to_string()),
                        ));
                    }
                    annotated_type.clone()
                } else {
                    init_type
                };

                self.declare_variable(name.clone(), final_type, *mutable, *span);
            }
            Stmt::LetTuple { names, type_annotation, initializer, span } => {
                let init_type = self.analyze_expression(initializer);
                let mut resolved_type = type_annotation.clone();
                if let Some(t) = &mut resolved_type {
                    self.resolve_type(t, *span);
                }
                let final_type = if let Some(annotated_type) = &resolved_type {
                    if !self.types_compatible(annotated_type, &init_type) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Type mismatch in tuple destructuring: expected {:?}, found {:?}", annotated_type, init_type),
                            "MER0102".to_string(),
                            initializer.span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    annotated_type.clone()
                } else {
                    init_type
                };
                if let Type::Tuple(elem_tys) = final_type {
                    if elem_tys.len() != names.len() {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Tuple destructuring expected {} elements, found {}", elem_tys.len(), names.len()),
                            "MER0102".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                    } else {
                        for (n, ty) in names.iter().zip(elem_tys) {
                            self.declare_variable(n.clone(), ty, false, *span);
                        }
                    }
                } else if final_type != Type::Error {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot destructure non-tuple type {:?}", final_type),
                        "MER0102".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
            }
            Stmt::Print(expr, _) => {
                self.analyze_expression(expr);
            }
            Stmt::Expr(expr) => {
                self.analyze_expression(expr);
            }
            Stmt::Function { name, type_params, parameters, return_type, is_async, body, span, doc_comment: _, attributes: _, effects, requires, ensures } => {
                if !type_params.is_empty() {
                    return;
                }
                
                let mut resolved_parameters = parameters.clone();
                for param in &mut resolved_parameters {
                    let p_span = param.span;
                    self.resolve_type(&mut param.ty, p_span);
                }
                let mut resolved_return_type = return_type.clone();
                self.resolve_type(&mut resolved_return_type, *span);

                // Validate opt-in effect annotations (!fs, !net, !run, !ffi)
                const VALID_EFFECTS: [&str; 4] = ["fs", "net", "run", "ffi"];
                for eff in effects {
                    if !VALID_EFFECTS.contains(&eff.as_str()) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Unknown effect annotation '!{}' (expected !fs, !net, !run, or !ffi)", eff),
                            "MER0161".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            Some("Valid effect annotations are: !fs, !net, !run, !ffi.".to_string()),
                        ));
                    }
                }
                if !effects.is_empty() {
                    self.function_effects.insert(name.clone(), effects.clone());
                }

                let mut ref_param_count = 0;
                for param in &resolved_parameters {
                    if let Type::Reference(_, _) = param.ty {
                        ref_param_count += 1;
                    }
                }

                let returns_ref = matches!(resolved_return_type, Type::Reference(_, _));
                if returns_ref && ref_param_count != 1 {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Function '{}' returns a reference but takes {} reference parameters. Lifetime elision fails.", name, ref_param_count),
                        "MER0123".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        Some("Wrap the return type in Rc<T> or Arc<T> since explicit lifetimes are not supported.".to_string()),
                    ));
                }

                let sig = FunctionSignature {
                    parameters: resolved_parameters.iter().map(|p| p.ty.clone()).collect(),
                    return_type: resolved_return_type.clone(),
                    span: *span,
                    is_extern: false,
                    type_params: type_params.clone(),
                };
                if self.current_impl_target.is_none() {
                    self.functions.insert(name.clone(), sig);
                }

                self.enter_scope();
                for param in &resolved_parameters {
                    self.declare_variable(param.name.clone(), param.ty.clone(), false, param.span);
                }

                // Type-check opt-in `requires` preconditions (must be Bool)
                for req in requires {
                    let req_ty = self.analyze_expression(req);
                    if !self.types_compatible(&Type::Bool, &req_ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("'requires' contract must evaluate to Bool, found {:?}", req_ty),
                            "MER0162".to_string(),
                            req.span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                }

                let prev_ret_ty = self.current_function_return_type.clone();
                let prev_effects = self.current_function_effects.clone();
                let prev_unsafe = self.in_unsafe_block;
                self.in_unsafe_block = false;
                self.current_function_return_type = Some(resolved_return_type.clone());
                self.current_function_effects = if effects.is_empty() {
                    None
                } else {
                    Some(effects.clone())
                };
                
                let actual_return_type = self.analyze_expression(body);

                // Type-check opt-in `ensures` postconditions (with `result` bound)
                if !ensures.is_empty() {
                    self.enter_scope();
                    self.declare_variable("result".to_string(), resolved_return_type.clone(), false, *span);
                    for ens in ensures {
                        let ens_ty = self.analyze_expression(ens);
                        if !self.types_compatible(&Type::Bool, &ens_ty) {
                            self.diagnostics.push(Diagnostic::new(
                                format!("'ensures' contract must evaluate to Bool, found {:?}", ens_ty),
                                "MER0163".to_string(),
                                ens.span(),
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    }
                    self.exit_scope();
                }
                
                let expected_ty = if *is_async {
                    if let Type::Future(inner) = &resolved_return_type {
                        *inner.clone()
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Async function `{}` must return Future<T>", name),
                            "MER0130".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                        Type::Error
                    }
                } else {
                    resolved_return_type.clone()
                };

                if !self.types_compatible(&expected_ty, &actual_return_type) {
                    self.diagnostics.push(Diagnostic::new(
                        format!(
                            "Function `{}` expected to return type `{:?}`, but found `{:?}`",
                            name, expected_ty, actual_return_type
                        ),
                        "MER0111".to_string(),
                        body.span(),
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                }
                
                self.exit_scope();
                self.current_function_return_type = prev_ret_ty;
                self.current_function_effects = prev_effects;
                self.in_unsafe_block = prev_unsafe;
            }
            Stmt::While { condition, body, .. } => {
                let cond_ty = self.analyze_expression(condition);
                if !self.types_compatible(&Type::Bool, &cond_ty) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("'while' condition must be a Bool, found {:?}", cond_ty),
                        "MER0113".to_string(),
                        condition.span(),
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
                
                self.in_loop_depth += 1;
                self.analyze_expression(body);
                self.in_loop_depth -= 1;
            }
            Stmt::For { iterator, iterable, body, span } => {
                let prev_for_iter = self.in_for_iterable;
                self.in_for_iterable = true;
                let iter_ty = self.analyze_expression(iterable);
                self.in_for_iterable = prev_for_iter;
                let yielded_ty = if self.types_compatible(&Type::Int, &iter_ty) {
                    Type::Int
                } else if self.types_compatible(&Type::Number, &iter_ty) {
                    Type::Number
                } else if let Type::Array(elem_ty) = &iter_ty {
                    elem_ty.as_ref().clone()
                } else if matches!(iter_ty, Type::String) {
                    Type::String
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot iterate over type {:?}", iter_ty),
                        "MER0114".to_string(),
                        iterable.span(),
                        DiagnosticCategory::Type,
                        None,
                    ));
                    Type::Error
                };
                
                self.enter_scope();
                self.declare_variable(iterator.clone(), yielded_ty, false, *span);
                self.in_loop_depth += 1;
                self.analyze_expression(body);
                self.in_loop_depth -= 1;
                self.exit_scope();
            }
            Stmt::Break(span) => {
                if self.in_loop_depth == 0 {
                    self.diagnostics.push(Diagnostic::new(
                        "'break' outside of loop".to_string(),
                        "MER0115".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                }
            }
            Stmt::Continue(span) => {
                if self.in_loop_depth == 0 {
                    self.diagnostics.push(Diagnostic::new(
                        "'continue' outside of loop".to_string(),
                        "MER0116".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                }
            }
            Stmt::Return(expr_opt, span) => {
                let actual_ty = match expr_opt {
                    Some(e) => self.analyze_expression(e),
                    None => Type::Unit,
                };

                if let Some(expected_ty) = self.current_function_return_type.clone() {
                    if !self.types_compatible(&expected_ty, &actual_ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!(
                                "Return type mismatch: expected `{:?}`, but found `{:?}`",
                                expected_ty, actual_ty
                            ),
                            "MER0117".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                    }
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "'return' outside of function".to_string(),
                        "MER0118".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                }
            }
            Stmt::MacroDef { name, parameters, body, span } => {
                self.macros.insert(name.clone(), MacroDefinition {
                    parameters: parameters.clone(),
                    body: body.clone(),
                });
                self.index.definitions.insert(name.clone(), *span);
            }
            Stmt::ExternBlock { .. } => {}
            Stmt::Import(_, _) => {},
            Stmt::StructDef { .. } => {},
            Stmt::EnumDef { .. } => {},
            Stmt::TraitDef { .. } => {
                // Verified in Pass 1 and Impl blocks
            }
            Stmt::Impl { trait_name, target_name, type_params: _, methods, span } => {
                // If it implements a trait, verify that all trait methods are present and match signatures!
                if let Some(t_name) = trait_name {
                    if let Some(trait_sig) = self.traits.get(t_name).cloned() {
                        let target_methods = self.methods.get(target_name).cloned().unwrap_or_default();
                        for (req_name, req_sig) in trait_sig.methods.iter() {
                            if let Some(impl_sig) = target_methods.get(req_name) {
                                // Check if signatures match (ignoring exact self type references for now since they are expanded)
                                if req_sig.parameters.len() != impl_sig.parameters.len() {
                                    self.diagnostics.push(Diagnostic::new(
                                        format!("Method '{}' in trait '{}' expects {} parameters, but implementation has {}", req_name, t_name, req_sig.parameters.len(), impl_sig.parameters.len()),
                                        "MER0104".to_string(),
                                        *span,
                                        DiagnosticCategory::Semantic,
                                        None,
                                    ));
                                }
                                if req_sig.return_type != impl_sig.return_type {
                                    self.diagnostics.push(Diagnostic::new(
                                        format!("Method '{}' return type mismatch. Expected {:?}, found {:?}", req_name, req_sig.return_type, impl_sig.return_type),
                                        "MER0105".to_string(),
                                        *span,
                                        DiagnosticCategory::Semantic,
                                        None,
                                    ));
                                }
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Missing implementation for trait method '{}'", req_name),
                                    "MER0103".to_string(),
                                    *span,
                                    DiagnosticCategory::Semantic,
                                    None,
                                ));
                            }
                        }
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Trait '{}' not found", t_name),
                            "MER0106".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                    }
                    self.capabilities.insert(format!("{} implements {}", target_name, t_name));
                }

                let prev_impl = self.current_impl_target.clone();
                self.current_impl_target = Some(target_name.clone());
                for method in methods {
                    self.analyze_statement(method);
                }
                self.current_impl_target = prev_impl;
            },
        }
    }

    fn analyze_expression(&mut self, expr: &Expr) -> Type {
        let ty = self.analyze_expression_inner(expr);
        self.type_map.insert(expr.span(), ty.clone());
        ty
    }

    #[allow(clippy::collapsible_match)]
    fn analyze_expression_inner(&mut self, expr: &Expr) -> Type {
        match expr {
            Expr::Number(_, _) => Type::Number,
            Expr::Int(_, _) => Type::Int,
            Expr::String(_, _) => Type::String,
            Expr::Bool(_, _) => Type::Bool,
            Expr::Unary { operator, operand, span } => {
                let operand_ty = self.analyze_expression(operand);
                if operand_ty == Type::Error || operand_ty == Type::Unknown {
                    return operand_ty;
                }
                match operator {
                    meridian_ast::UnaryOperator::Minus => {
                        if operand_ty == Type::Number || operand_ty == Type::Int {
                            operand_ty
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot apply unary minus to type {:?}", operand_ty),
                                "MER0157".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            Type::Error
                        }
                    }
                    meridian_ast::UnaryOperator::Not => {
                        if operand_ty == Type::Bool {
                            Type::Bool
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot apply logical NOT '!' to type {:?}", operand_ty),
                                "MER0157".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            Type::Error
                        }
                    }
                }
            }
            Expr::Identifier(name, span) => {
                if let Some(info) = self.lookup_variable(name) {
                    if info.borrows.iter().any(|(k, _)| *k == BorrowKind::Exclusive) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Cannot move or access variable '{}' because it is mutably borrowed", name),
                            "MER0156".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            Some("Wait for the mutable borrow to end before accessing.".to_string()),
                        ));
                    }
                    self.index.usages.insert(*span, info.span);
                    info.ty
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot find value '{}' in this scope", name),
                        "MER0100".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        Some("Declare the variable before using it.".to_string()),
                    ));
                    Type::Error
                }
            }
            Expr::Binary { left, operator, right, span } => {
                let left_ty = self.analyze_expression(left);
                let right_ty = self.analyze_expression(right);

                if left_ty == Type::Error || right_ty == Type::Error {
                    return Type::Error;
                }
                
                if left_ty == Type::Unknown || right_ty == Type::Unknown {
                    return Type::Unknown;
                }

                if !self.types_compatible(&left_ty, &right_ty) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Type mismatch in binary operation: {:?} and {:?}", left_ty, right_ty),
                        "MER0102".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                    return Type::Error;
                }

                match operator {
                    BinaryOperator::Add | BinaryOperator::Subtract | BinaryOperator::Multiply | BinaryOperator::Divide | BinaryOperator::Modulo => {
                        if left_ty == Type::Number {
                            Type::Number
                        } else if left_ty == Type::Int {
                            Type::Int
                        } else if left_ty == Type::String && *operator == BinaryOperator::Add {
                            Type::String
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot apply operator {:?} to type {:?}", operator, left_ty),
                                "MER0104".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            Type::Error
                        }
                    }
                    BinaryOperator::Equal | BinaryOperator::NotEqual => {
                        Type::Bool
                    }
                    BinaryOperator::LessThan | BinaryOperator::LessThanEqual | BinaryOperator::GreaterThan | BinaryOperator::GreaterThanEqual => {
                        if left_ty == Type::Number || left_ty == Type::Int {
                            Type::Bool
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot apply operator {:?} to type {:?}", operator, left_ty),
                                "MER0104".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            Type::Error
                        }
                    }
                }
            }
            Expr::If { condition, then_branch, else_branch, span } => {
                let cond_ty = self.analyze_expression(condition);
                if !self.types_compatible(&Type::Bool, &cond_ty) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("'if' condition must be a Bool, found {:?}", cond_ty),
                        "MER0105".to_string(),
                        condition.span(),
                        DiagnosticCategory::Type,
                        None,
                    ));
                }

                let then_ty = self.analyze_expression(then_branch);
                if let Some(else_expr) = else_branch {
                    let else_ty = self.analyze_expression(else_expr);
                    if then_ty != Type::Error && else_ty != Type::Error && !self.types_compatible(&then_ty, &else_ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("'if' and 'else' branches have incompatible types: {:?} and {:?}", then_ty, else_ty),
                            "MER0106".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                        Type::Error
                    } else {
                        then_ty
                    }
                } else {
                    if !self.types_compatible(&Type::Unit, &then_ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("'if' expression missing an 'else' must return Unit, found {:?}", then_ty),
                            "MER0107".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    Type::Unit
                }
            }
            Expr::Try(expr, span) => {
                let inner_ty = self.analyze_expression(expr);
                if let Type::Result(ok, err) = inner_ty {
                    let expected_ret = match &self.current_function_return_type {
                        Some(Type::Future(inner)) => Some(inner.as_ref()),
                        Some(other) => Some(other),
                        None => None,
                    };
                    if let Some(Type::Result(_, func_err)) = expected_ret {
                        if !self.types_compatible(func_err, &err) {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Try operator `?` error type mismatch: function returns `Result<_, {:?}>` but expression gives `Result<_, {:?}>`", func_err, err),
                                "MER0161".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            "Cannot use `?` operator in a function that does not return `Result`".to_string(),
                            "MER0162".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            Some("Change the function return type to `Result<T, E>`".to_string()),
                        ));
                    }
                    *ok
                } else if inner_ty != Type::Error {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Try operator `?` can only be applied to `Result`, found `{:?}`", inner_ty),
                        "MER0163".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                    Type::Error
                } else {
                    Type::Error
                }
            }
            Expr::Block(statements, _) => {
                self.enter_scope();
                let mut block_type = Type::Unit;
                let mut diverges = false;
                
                for (i, stmt) in statements.iter().enumerate() {
                    if matches!(stmt, Stmt::Return(_, _) | Stmt::Break(_) | Stmt::Continue(_)) {
                        diverges = true;
                    }
                    if i == statements.len() - 1 {
                        if let Stmt::Expr(e) = stmt {
                            block_type = self.analyze_expression(e);
                        } else {
                            self.analyze_statement(stmt);
                        }
                    } else {
                        self.analyze_statement(stmt);
                    }
                }
                
                self.exit_scope();
                if diverges {
                    Type::Unknown
                } else {
                    block_type
                }
            }
            Expr::Assign { target, value, span } => {
                let val_ty = self.analyze_expression(value);
                
                if let Expr::Identifier(name, _) = &**target {
                    if let Some(info) = self.lookup_variable(name) {
                        if !info.mutable {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot assign twice to immutable variable '{}'", name),
                                "MER0101".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Make the variable mutable with 'let mut'.".to_string()),
                            ));
                        } else if !info.borrows.is_empty() {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot mutate variable '{}' because it is currently borrowed", name),
                                "MER0156".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Wait for the borrow to end before mutating.".to_string()),
                            ));
                        } else if !self.types_compatible(&info.ty, &val_ty) {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Type mismatch: cannot assign type {:?} to variable of type {:?}", val_ty, info.ty),
                                "MER0102".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Cannot find value '{}' in this scope", name),
                            "MER0100".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            Some("Declare the variable before assigning to it.".to_string()),
                        ));
                    }
                } else if let Expr::Index { .. } = &**target {
                    let target_ty = self.analyze_expression(target);
                    if !self.types_compatible(&target_ty, &val_ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Type mismatch: cannot assign type {:?} to array element of type {:?}", val_ty, target_ty),
                            "MER0102".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                } else if let Expr::Dereference { expr: inner_ptr, .. } = &**target {
                    let ptr_ty = self.analyze_expression(inner_ptr);
                    match ptr_ty {
                        Type::Reference(inner, is_mut) => {
                            if !is_mut {
                                self.diagnostics.push(Diagnostic::new(
                                    "Cannot assign through an immutable reference '&T'".to_string(),
                                    "MER0156".to_string(),
                                    *span,
                                    DiagnosticCategory::Semantic,
                                    Some("Use a mutable reference '&mut T' to mutate through a pointer.".to_string()),
                                ));
                            } else if !self.types_compatible(&inner, &val_ty) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Type mismatch: cannot assign type {:?} through reference to {:?}", val_ty, inner),
                                    "MER0102".to_string(),
                                    *span,
                                    DiagnosticCategory::Type,
                                    None,
                                ));
                            }
                        }
                        Type::Error | Type::Unknown => {}
                        _ => {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot dereference-assign non-reference type {:?}", ptr_ty),
                                "MER0108".to_string(),
                                target.span(),
                                DiagnosticCategory::Type,
                                Some("Only '&mut T' references can be assigned with '*ptr = value'.".to_string()),
                            ));
                        }
                    }
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        "Invalid left-hand side of assignment".to_string(),
                        "MER0108".to_string(),
                        target.span(),
                        DiagnosticCategory::Syntax,
                        Some("The target of an assignment must be a variable identifier, array index, or dereferenced '&mut' reference.".to_string()),
                    ));
                }
                
                Type::Unit
            }
            Expr::Call { callee, arguments, span } => {
                if let Expr::Identifier(name, callee_span) = &**callee {
                    let mut actual_name = name.clone();
                    
                    if let Some(generic_stmt) = self.generic_functions.get(name).cloned() {
                            if let Stmt::Function { ref type_params, ref parameters, .. } = generic_stmt {
                                let mut inferred_args = vec![Type::Unknown; type_params.len()];
                                let mut arg_types = Vec::new();
                                for arg in arguments {
                                    arg_types.push(self.analyze_expression(arg));
                                }
                                
                                for (i, param) in parameters.iter().enumerate() {
                                    if i < arg_types.len() {
                                        if let Type::Struct(t_name) = &param.ty {
                                            if let Some(pos) = type_params.iter().position(|p| p.name == *t_name) {
                                                if inferred_args[pos] == Type::Unknown {
                                                    inferred_args[pos] = arg_types[i].clone();
                                                }
                                            }
                                        }
                                    }
                                }
                                
                                
                                if inferred_args.iter().all(|t| *t != Type::Unknown) {
                                    let type_args_strings: Vec<String> = inferred_args.iter().map(meridian_ast::type_to_string).collect();
                                    let mono_name = format!("{}_{}", name, type_args_strings.join("_"));
                                    self.resolved_names.insert(*callee_span, mono_name.clone());

                                    if !self.functions.contains_key(&mono_name) {
                                        let mut type_bindings = std::collections::HashMap::new();
                                        for (j, param) in type_params.iter().enumerate() {
                                                                                        type_bindings.insert(param.name.clone(), inferred_args[j].clone());
                                            for bound in &param.bounds {
                                                let arg_name = meridian_ast::type_to_string(&inferred_args[j]);
                                                let cap_str = format!("{} implements {}", arg_name, bound);
                                                if !self.capabilities.contains(&cap_str) {
                                                    self.diagnostics.push(Diagnostic::new(
                                                        format!("Type '{}' does not implement required trait '{}'", arg_name, bound),
                                                        "MER0107".to_string(),
                                                        *span,
                                                        DiagnosticCategory::Type,
                                                        None,
                                                    ));
                                                }
                                            }
                                        }
                                        
                                        let mono_id = self.next_monomorphize_id;
                        self.next_monomorphize_id += 1;
                        let mut mono_stmt = generic_stmt.monomorphize(&type_bindings, mono_id);
                                        if let Stmt::Function { name: mono_stmt_name, parameters: mono_params, return_type: mono_ret, span, .. } = &mut mono_stmt {
                                            *mono_stmt_name = mono_name.clone();
                                            let param_types = mono_params.iter().map(|p| p.ty.clone()).collect();
                                            self.functions.insert(mono_name.clone(), FunctionSignature {
                                                parameters: param_types,
                                                return_type: mono_ret.clone(),
                                                span: *span,
                                                is_extern: false,
                                                type_params: vec![],
                                            });
                                        }
                                        self.monomorphized_stmts.push(mono_stmt);
                                    }
                                    actual_name = mono_name;
                                }
                            }
                    }

                    if let Some(signature) = self.functions.get(&actual_name).cloned() {
                        self.index.usages.insert(*callee_span, signature.span);
                        let unsafe_funcs = [
                            "process_output", "process_spawn", "tcp_bind", "tcp_accept", "tcp_read", "tcp_write",
                            "http_get", "http_post", "http_serve_once", "redis_connect", "redis_cmd",
                            "file_write", "file_append", "file_delete", "file_exists", "read_file", "read_dir",
                            "sqlite_open", "sqlite_exec", "sqlite_query",
                            "dlopen", "dlsym", "dlcall", "py_eval", "py_call"
                        ];
                        
                        if (signature.is_extern || unsafe_funcs.contains(&name.as_str())) && !self.in_unsafe_block {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Call to unsafe system function '{}' requires an unsafe block", name),
                                "MER0150".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Wrap the call in an unsafe { ... } block.".to_string()),
                            ));
                        }
                        
                        // Capability checks
                        let needs_net = ["tcp_bind", "tcp_accept", "tcp_read", "tcp_write", "http_get", "http_post", "http_serve_once", "redis_connect", "redis_cmd"];
                        let needs_fs = ["file_write", "file_append", "file_delete", "file_exists", "read_file", "read_dir", "sqlite_open", "sqlite_exec", "sqlite_query"];
                        let needs_run = ["process_output", "process_spawn"];
                        let needs_ffi = ["dlopen", "dlsym", "dlcall", "py_eval", "py_call"];
                        
                        let has_all = self.capabilities.contains("--allow-all");

                        // Opt-in effect annotation check: if current function declares !effects,
                        // ensure called builtins/functions only use declared effects.
                        if let Some(declared_effects) = self.current_function_effects.clone() {
                            let required_eff = if needs_net.contains(&name.as_str()) {
                                Some("net")
                            } else if needs_fs.contains(&name.as_str()) {
                                Some("fs")
                            } else if needs_run.contains(&name.as_str()) {
                                Some("run")
                            } else if needs_ffi.contains(&name.as_str()) {
                                Some("ffi")
                            } else {
                                None
                            };
                            if let Some(eff) = required_eff {
                                if !declared_effects.iter().any(|e| e == eff) {
                                    self.diagnostics.push(Diagnostic::new(
                                        format!("Call to '{}' uses effect '!{}' which is not declared on this function", name, eff),
                                        "MER0160".to_string(),
                                        *span,
                                        DiagnosticCategory::Semantic,
                                        Some(format!("Add '!{}' to the enclosing function signature.", eff)),
                                    ));
                                }
                            }
                            if let Some(callee_effects) = self.function_effects.get(name).cloned() {
                                for eff in callee_effects {
                                    if !declared_effects.iter().any(|e| e == &eff) {
                                        self.diagnostics.push(Diagnostic::new(
                                            format!("Call to '{}' requires effect '!{}' which is not declared on this function", name, eff),
                                            "MER0160".to_string(),
                                            *span,
                                            DiagnosticCategory::Semantic,
                                            Some(format!("Add '!{}' to the enclosing function signature.", eff)),
                                        ));
                                    }
                                }
                            }
                        }
                        
                        if needs_net.contains(&name.as_str()) && !has_all && !self.capabilities.contains("--allow-net") {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Call to '{}' requires the --allow-net capability", name),
                                "MER0160".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Run the compiler/VM with the --allow-net flag.".to_string()),
                            ));
                        } else if needs_fs.contains(&name.as_str()) && !has_all && !self.capabilities.contains("--allow-fs") {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Call to '{}' requires the --allow-fs capability", name),
                                "MER0160".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Run the compiler/VM with the --allow-fs flag.".to_string()),
                            ));
                        } else if needs_run.contains(&name.as_str()) && !has_all && !self.capabilities.contains("--allow-run") {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Call to '{}' requires the --allow-run capability", name),
                                "MER0160".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Run the compiler/VM with the --allow-run flag.".to_string()),
                            ));
                        } else if needs_ffi.contains(&name.as_str()) && !has_all && !self.capabilities.contains("--allow-ffi") {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Call to '{}' requires the --allow-ffi capability", name),
                                "MER0160".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Run the compiler/VM with the --allow-ffi flag.".to_string()),
                            ));
                        }
                        
                        if self.macro_expansion_depth > 0 && unsafe_funcs.contains(&name.as_str()) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Macro expansion resulted in a call to unsafe system function '{}'", name),
                                    "MER0155".to_string(),
                                    *span,
                                    DiagnosticCategory::Semantic,
                                    Some("Macros are sandboxed and cannot invoke file/net I/O".to_string()),
                                ));
                        }
                        if arguments.len() != signature.parameters.len() {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Function '{}' expects {} arguments, but {} were provided", name, signature.parameters.len(), arguments.len()),
                                "MER0110".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                None,
                            ));
                        } else {
                            for (i, arg) in arguments.iter().enumerate() {
                                let arg_ty = self.analyze_expression(arg);
                                let expected_ty = &signature.parameters[i];
                                if !self.types_compatible(expected_ty, &arg_ty) {
                                    self.diagnostics.push(Diagnostic::new(
                                        format!("Type mismatch in argument {}: expected {:?}, found {:?}", i + 1, expected_ty, arg_ty),
                                        "MER0102".to_string(),
                                        arg.span(),
                                        DiagnosticCategory::Type,
                                        None,
                                    ));
                                }
                            }
                        }
                        signature.return_type
                    } else if let Some(sym) = self.lookup_variable(name) {
                        let var_ty = sym.ty;
                        if let Type::Function(param_tys, ret_ty) = var_ty {
                            if param_tys.len() != arguments.len() {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Closure '{}' expects {} arguments, but {} were provided", name, param_tys.len(), arguments.len()),
                                    "MER0110".to_string(),
                                    *span,
                                    DiagnosticCategory::Semantic,
                                    None,
                                ));
                            } else {
                                for (i, arg) in arguments.iter().enumerate() {
                                    let arg_ty = self.analyze_expression(arg);
                                    if !self.types_compatible(&param_tys[i], &arg_ty) {
                                        self.diagnostics.push(Diagnostic::new(
                                            format!("Type mismatch in argument {}: expected {:?}, found {:?}", i + 1, param_tys[i], arg_ty),
                                            "MER0102".to_string(),
                                            arg.span(),
                                            DiagnosticCategory::Type,
                                            None,
                                        ));
                                    }
                                }
                            }
                            *ret_ty
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("'{}' is not a function (found {:?})", name, var_ty),
                                "MER0112".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            Type::Error
                        }
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Cannot find function '{}' in this scope", name),
                            "MER0100".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                        Type::Error
                    }
                } else {
                    let callee_ty = self.analyze_expression(callee);
                    if let Type::Function(param_tys, ret_ty) = callee_ty {
                        if param_tys.len() != arguments.len() {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Closure expects {} arguments, but {} were provided", param_tys.len(), arguments.len()),
                                "MER0110".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                None,
                            ));
                        } else {
                            for (i, arg) in arguments.iter().enumerate() {
                                let arg_ty = self.analyze_expression(arg);
                                if !self.types_compatible(&param_tys[i], &arg_ty) {
                                    self.diagnostics.push(Diagnostic::new(
                                        format!("Type mismatch in argument {}: expected {:?}, found {:?}", i + 1, param_tys[i], arg_ty),
                                        "MER0102".to_string(),
                                        arg.span(),
                                        DiagnosticCategory::Type,
                                        None,
                                    ));
                                }
                            }
                        }
                        *ret_ty
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            "Cannot call a non-identifier expression".to_string(),
                            "MER0112".to_string(),
                            callee.span(),
                            DiagnosticCategory::Syntax,
                            None,
                        ));
                        for arg in arguments {
                            self.analyze_expression(arg);
                        }
                        Type::Error
                    }
                }
            }
            Expr::Group(expr, _) => {
                self.analyze_expression(expr)
            }
            Expr::Range { start, end, span, .. } => {
                if !self.in_for_iterable {
                    self.diagnostics.push(Diagnostic::new(
                        "Range expressions can only be used as the iterable in a 'for' loop".to_string(),
                        "MER0164".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        Some("Use 'for i in start..end { ... }' directly.".to_string()),
                    ));
                }
                let start_ty = self.analyze_expression(start);
                let end_ty = self.analyze_expression(end);

                let is_numeric = |t: &Type| {
                    matches!(t, Type::Int | Type::Number | Type::Error | Type::Unknown)
                };

                if !is_numeric(&start_ty) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Range start must be Int or Number, found {:?}", start_ty),
                        "MER0117".to_string(),
                        start.span(),
                        DiagnosticCategory::Type,
                        None,
                    ));
                }

                if !is_numeric(&end_ty) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Range end must be Int or Number, found {:?}", end_ty),
                        "MER0118".to_string(),
                        end.span(),
                        DiagnosticCategory::Type,
                        None,
                    ));
                }

                if start_ty == Type::Int && end_ty == Type::Int {
                    Type::Int
                } else if start_ty == Type::Number && end_ty == Type::Number {
                    Type::Number
                } else if !matches!(start_ty, Type::Error | Type::Unknown)
                    && !matches!(end_ty, Type::Error | Type::Unknown)
                    && start_ty != end_ty
                {
                    self.diagnostics.push(Diagnostic::new(
                        format!(
                            "Range bounds must have the same type (found {:?} and {:?})",
                            start_ty, end_ty
                        ),
                        "MER0119".to_string(),
                        start.span(),
                        DiagnosticCategory::Type,
                        Some("Use matching types like `0..10` (Int) or `0.0..10.0` (Number).".to_string()),
                    ));
                    Type::Error
                } else if start_ty == Type::Int || end_ty == Type::Int {
                    Type::Int
                } else {
                    Type::Number
                }
            }
            Expr::Cast { expr, target_type, span } => {
                let src_ty = self.analyze_expression(expr);
                let valid = src_ty == *target_type
                    || matches!(
                        (&src_ty, target_type),
                        (Type::Int, Type::Number)
                            | (Type::Number, Type::Int)
                            | (Type::Bool, Type::Int)
                            | (Type::Error, _)
                            | (Type::Unknown, _)
                    );
                if !valid {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot cast {:?} to {:?}", src_ty, target_type),
                        "MER0120".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        Some("Supported casts: Int <-> Number, Bool -> Int.".to_string()),
                    ));
                    return Type::Error;
                }
                target_type.clone()
            }
            Expr::Closure { params, return_type, body, span } => {
                self.enter_scope();
                let mut resolved_params = Vec::new();
                for (name, opt_ty) in params {
                    let mut p_ty = opt_ty.clone().unwrap_or(Type::Unknown);
                    self.resolve_type(&mut p_ty, *span);
                    self.declare_variable(name.clone(), p_ty.clone(), false, *span);
                    resolved_params.push(p_ty);
                }
                let prev_ret = self.current_function_return_type.clone();
                let mut resolved_ret = return_type.clone();
                if let Some(ref mut r_ty) = resolved_ret {
                    self.resolve_type(r_ty, *span);
                }
                self.current_function_return_type = resolved_ret.clone();
                let body_ty = self.analyze_expression(body);
                self.current_function_return_type = prev_ret;
                self.exit_scope();

                let final_ret = if let Some(expected_ret) = resolved_ret {
                    if !self.types_compatible(&expected_ret, &body_ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Closure return type mismatch: expected {:?}, found {:?}", expected_ret, body_ty),
                            "MER0102".to_string(),
                            body.span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    expected_ret
                } else {
                    body_ty
                };
                Type::Function(resolved_params, Box::new(final_ret))
            }
            Expr::Borrow { expr, is_mut, span } => {
                let inner_ty = self.analyze_expression(expr);
                
                if let Expr::Identifier(name, _) = &**expr {
                    let kind = if *is_mut { BorrowKind::Exclusive } else { BorrowKind::Shared };
                    self.borrow_variable(name, kind, *span);
                }
                
                if inner_ty == Type::Error {
                    Type::Error
                } else {
                    Type::Reference(Box::new(inner_ty), *is_mut)
                }
            }
            Expr::Dereference { expr, span } => {
                let inner_ty = self.analyze_expression(expr);
                match inner_ty {
                    Type::Reference(ty, _) => *ty,
                    Type::RawPointer(ty, _) => {
                        if !self.in_unsafe_block {
                            self.diagnostics.push(Diagnostic::new(
                                "Dereferencing a raw pointer is unsafe and requires an unsafe block".to_string(),
                                "MER0151".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Wrap the dereference in an unsafe { ... } block.".to_string()),
                            ));
                        }
                        *ty
                    }
                    Type::Error | Type::Unknown => Type::Error,
                    _ => {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Cannot dereference type {:?}", inner_ty),
                            "MER0124".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                        Type::Error
                    }
                }
            }
            Expr::AsyncBlock { statements, span: _ } => {
                self.enter_scope();
                let mut last_type = Type::Unit;
                for (i, stmt) in statements.iter().enumerate() {
                    if i == statements.len() - 1 {
                        if let Stmt::Expr(e) = stmt {
                            last_type = self.analyze_expression(e);
                        } else {
                            self.analyze_statement(stmt);
                        }
                    } else {
                        self.analyze_statement(stmt);
                    }
                }
                self.exit_scope();
                Type::Future(Box::new(last_type))
            }
            Expr::Await { expr, span } => {
                let inner_ty = self.analyze_expression(expr);
                if let Type::Future(t) = inner_ty {
                    *t
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot await non-future type `{:?}`", inner_ty),
                        "MER0131".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                    Type::Error
                }
            }
            Expr::Spawn { expr, span: _ } => {
                let inner_ty = self.analyze_expression(expr);
                if let Type::Future(_) = inner_ty {
                    inner_ty
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot spawn non-future type `{:?}`", inner_ty),
                        "MER0132".to_string(),
                        expr.span(),
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                    Type::Error
                }
            }
            Expr::MacroCall { macro_name, arguments, span } => {
                if self.macro_expansion_depth > 10 {
                    self.diagnostics.push(Diagnostic::new(
                        "Macro expansion depth limit exceeded (Safe Harbor limit: 10)".to_string(),
                        "MER0140".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                    return Type::Error;
                }

                if let Some(macro_def) = self.macros.get(macro_name).cloned() {
                    if let Some(def_span) = self.index.definitions.get(macro_name) {
                        self.index.usages.insert(*span, *def_span);
                    }
                    if macro_def.parameters.len() != arguments.len() {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Macro `{}` expects {} arguments, found {}", macro_name, macro_def.parameters.len(), arguments.len()),
                            "MER0141".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                        return Type::Error;
                    }

                    let mut args_map = std::collections::HashMap::new();
                    for (param, arg) in macro_def.parameters.iter().zip(arguments.iter()) {
                        args_map.insert(param.name.clone(), arg.clone());
                    }

                    let expanded_expr = macro_def.body.substitute(&args_map);
                    
                    self.macro_expansion_depth += 1;
                    let result_type = self.analyze_expression(&expanded_expr);
                    self.macro_expansion_depth -= 1;
                    
                    result_type
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Unknown macro: {}", macro_name),
                        "MER0142".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                    Type::Error
                }
            }
            Expr::MethodCall { object, method_name, arguments, span } => {
                let obj_ty = self.analyze_expression(object);
                let mut arg_types = Vec::new();
                for arg in arguments {
                    arg_types.push(self.analyze_expression(arg));
                }

                if let Some(ret_ty) = self.analyze_builtin_method(&obj_ty, method_name, &arg_types, arguments, *span) {
                    return ret_ty;
                }

                let obj_base_type_name = match &obj_ty {
                    Type::Struct(n) | Type::Enum(n) => Some(n.clone()),
                    Type::Reference(inner, _) => {
                        if let Type::Struct(n) = &**inner {
                            Some(n.clone())
                        } else if let Type::Enum(n) = &**inner {
                            Some(n.clone())
                        } else {
                            None
                        }
                    },
                    _ => None,
                };

                if let Some(type_name) = obj_base_type_name {
                    // It could be a generic type like Box_Int, so we look it up!
                    // Wait, pass 1 registered methods under the generic target name (e.g., 'Box') or the monomorphized name?
                    // Methods were registered under `target_name` from the `impl Box<T>` -> target_name is `Box`.
                    // But wait, `obj_ty` might be `Box_Int`.
                    // So we strip everything after `_` if it's monomorphized?
                    // Actually, if we monomorphize the `impl` block, it will re-register under `Box_Int`! Wait, we didn't implement monomorphization for `impl` blocks yet. Let's just lookup directly and see if `self.methods` contains it.
                    let mut base_name = type_name.clone();
                    if !self.methods.contains_key(&base_name) {
                        if let Some(idx) = base_name.find('_') {
                            base_name = base_name[..idx].to_string();
                        }
                    }

                    if let Some(target_methods) = self.methods.get(&base_name).cloned() {
                        if let Some(signature) = target_methods.get(method_name).cloned() {
                            // Synthesize function call mangled name (which we know is `base_name_method_name`)
                            let mangled_name = format!("{}_{}", base_name, method_name);
                            // Store it in resolved_names so IR compiler knows what to call
                            self.resolved_names.insert(*span, mangled_name);

                            // We check the 'self' argument which is the first argument
                            if signature.parameters.is_empty() {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Method '{}' does not take a 'self' receiver", method_name),
                                    "MER0110".to_string(),
                                    *span,
                                    DiagnosticCategory::Semantic,
                                    None,
                                ));
                                return signature.return_type;
                            }
                            let expected_self_ty = &signature.parameters[0];

                            let mut adjusted_obj_ty = obj_ty.clone();
                            if let Type::Reference(_, is_mut_expected) = expected_self_ty {
                                if !matches!(obj_ty, Type::Reference(_, _)) {
                                    adjusted_obj_ty = Type::Reference(Box::new(obj_ty.clone()), *is_mut_expected);
                                    self.auto_borrows.insert(object.span());
                                }
                            }

                            if !self.types_compatible(expected_self_ty, &adjusted_obj_ty) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Type mismatch in 'self' argument: expected {:?}, found {:?}", expected_self_ty, obj_ty),
                                    "MER0102".to_string(),
                                    object.span(),
                                    DiagnosticCategory::Type,
                                    None,
                                ));
                            }

                            // Check other arguments
                            if arguments.len() + 1 != signature.parameters.len() {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Method '{}' expects {} arguments, but {} were provided", method_name, signature.parameters.len() - 1, arguments.len()),
                                    "MER0110".to_string(),
                                    *span,
                                    DiagnosticCategory::Semantic,
                                    None,
                                ));
                            } else {
                                for (i, arg_ty) in arg_types.iter().enumerate() {
                                    let expected_ty = &signature.parameters[i + 1];
                                    if !self.types_compatible(expected_ty, arg_ty) {
                                        self.diagnostics.push(Diagnostic::new(
                                            format!("Type mismatch in argument {}: expected {:?}, found {:?}", i + 1, expected_ty, arg_ty),
                                            "MER0102".to_string(),
                                            arguments[i].span(),
                                            DiagnosticCategory::Type,
                                            None,
                                        ));
                                    }
                                }
                            }
                            return signature.return_type;
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("No method named '{}' found for type '{}'", method_name, base_name),
                                "MER0155".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                None,
                            ));
                        }
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            format!("No methods found for type '{}'", base_name),
                            "MER0155".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                    }
                } else if obj_ty != Type::Error && obj_ty != Type::Unknown {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot call methods on type {:?}", obj_ty),
                        "MER0155".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                }
                Type::Error
            }
            Expr::Error(_) => {
                Type::Error
            },
            Expr::TupleInit { elements, .. } => {
                let tys: Vec<Type> = elements.iter().map(|e| self.analyze_expression(e)).collect();
                if tys.is_empty() { Type::Unit } else { Type::Tuple(tys) }
            }
            Expr::TupleIndex { object, index, span } => {
                let obj_ty = self.analyze_expression(object);
                match obj_ty {
                    Type::Tuple(elems) => {
                        if *index < elems.len() {
                            elems[*index].clone()
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Tuple index {} out of bounds for tuple of length {}", index, elems.len()),
                                "MER0102".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            Type::Error
                        }
                    }
                    Type::Error | Type::Unknown => Type::Error,
                    other => {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Cannot tuple-index non-tuple type {:?}", other),
                            "MER0102".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                        Type::Error
                    }
                }
            }
            Expr::UnsafeBlock { statements, span: _ } => {
                let prev_unsafe = self.in_unsafe_block;
                self.in_unsafe_block = true;
                self.enter_scope();
                
                let mut block_type = Type::Unit;
                let mut diverges = false;
                for (i, stmt) in statements.iter().enumerate() {
                    if matches!(stmt, Stmt::Return(..) | Stmt::Break(..) | Stmt::Continue(..)) {
                        diverges = true;
                    }
                    if i == statements.len() - 1 {
                        if let Stmt::Expr(e) = stmt {
                            block_type = self.analyze_expression(e);
                        } else {
                            self.analyze_statement(stmt);
                        }
                    } else {
                        self.analyze_statement(stmt);
                    }
                }
                
                self.exit_scope();
                self.in_unsafe_block = prev_unsafe;
                if diverges { Type::Unknown } else { block_type }
            }
            Expr::FieldAccess { object, field_name, span } => {
                let mut obj_ty = self.analyze_expression(object);
                while let Type::Reference(inner, _) = obj_ty {
                    obj_ty = *inner;
                }
                
                if let Type::Struct(name) = &obj_ty {
                    if let Some(sig) = self.structs.get(name) {
                        if let Some((_, ty)) = sig.fields.iter().find(|(n, _)| n == field_name) {
                            return ty.clone();
                        }
                        self.diagnostics.push(Diagnostic::new(
                            format!("Field '{}' not found in struct '{}'", field_name, name),
                            "MER0150".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                } else if obj_ty != Type::Unknown && obj_ty != Type::Error {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot access field '{}' on non-struct type {:?}", field_name, obj_ty),
                        "MER0151".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
                Type::Unknown
            }
            Expr::FieldAssign { object, field_name, value, span } => {
                let mut obj_ty = self.analyze_expression(object);
                let mut mutated_through_immut_ref = false;
                while let Type::Reference(inner, is_mut) = obj_ty {
                    if !is_mut {
                        mutated_through_immut_ref = true;
                    }
                    obj_ty = *inner;
                }
                if mutated_through_immut_ref {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Cannot assign to field '{}' behind an immutable reference", field_name),
                        "MER0101".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        Some("Use a mutable reference '&mut'.".to_string()),
                    ));
                } else if let Expr::Identifier(var_name, _) = object.as_ref() {
                    if let Some(info) = self.lookup_variable(var_name) {
                        if !matches!(info.ty, Type::Reference(_, _)) && !info.mutable {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Cannot assign to field '{}' of immutable variable '{}'", field_name, var_name),
                                "MER0101".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                Some("Declare the variable as 'let mut'.".to_string()),
                            ));
                        }
                    }
                }
                
                let val_ty = self.analyze_expression(value);
                if let Type::Struct(name) = &obj_ty {
                    if let Some(sig) = self.structs.get(name) {
                        if let Some((_, expected_ty)) = sig.fields.iter().find(|(n, _)| n == field_name) {
                            if !self.types_compatible(expected_ty, &val_ty) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Type mismatch: expected {:?}, found {:?}", expected_ty, val_ty),
                                    "MER0152".to_string(),
                                    *span,
                                    DiagnosticCategory::Type,
                                    None,
                                ));
                            }
                            return val_ty;
                        }
                    }
                }
                Type::Unknown
            }
            Expr::StructInit { name, type_args, fields, span } => {
                let mut field_types = std::collections::HashMap::new();
                for (f_name, f_val) in fields {
                    field_types.insert(f_name.clone(), self.analyze_expression(f_val));
                }

                let actual_name = if !type_args.is_empty() {
                    let mut dummy_ty = Type::Generic(name.clone(), type_args.clone());
                    self.resolve_type(&mut dummy_ty, *span);
                    if let Type::Struct(mono_name) = dummy_ty {
                        mono_name
                    } else {
                        name.clone()
                    }
                } else if let Some(generic_stmt) = self.generic_structs.get(name).cloned() {
                    if let Stmt::StructDef { type_params, fields: generic_fields, .. } = generic_stmt {
                        let mut inferred_args = vec![Type::Unknown; type_params.len()];
                        for g_field in generic_fields {
                            if let Some(f_type) = field_types.get(&g_field.name) {
                                if let Type::Struct(t_name) = &g_field.ty {
                                    if let Some(pos) = type_params.iter().position(|p| p.name == *t_name) {
                                        if inferred_args[pos] == Type::Unknown {
                                            inferred_args[pos] = f_type.clone();
                                        }
                                    }
                                }
                            }
                        }
                        if inferred_args.iter().all(|t| *t != Type::Unknown) {
                            let mut dummy_ty = Type::Generic(name.clone(), inferred_args);
                            self.resolve_type(&mut dummy_ty, *span);
                            if let Type::Struct(mono_name) = dummy_ty {
                                mono_name
                            } else {
                                name.clone()
                            }
                        } else {
                            name.clone()
                        }
                    } else {
                        name.clone()
                    }
                } else {
                    name.clone()
                };

                if let Some(sig) = self.structs.get(&actual_name).cloned() {
                    for (f_name, f_ty) in &field_types {
                        if let Some((_, expected_ty)) = sig.fields.iter().find(|(n, _)| n == f_name) {
                            if !self.types_compatible(expected_ty, f_ty) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Type mismatch in field '{}': expected {:?}, found {:?}", f_name, expected_ty, f_ty),
                                    "MER0153".to_string(),
                                    *span,
                                    DiagnosticCategory::Type,
                                    None,
                                ));
                            }
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Field '{}' not found in struct '{}'", f_name, name),
                                "MER0154".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    }
                    for (req_name, _) in &sig.fields {
                        if !field_types.contains_key(req_name) {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Missing field '{}' in initializer of struct '{}'", req_name, name),
                                "MER0143".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    }
                    Type::Struct(actual_name)
                } else {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Struct '{}' not found", actual_name),
                        "MER0155".to_string(),
                        *span,
                        DiagnosticCategory::Semantic,
                        None,
                    ));
                    Type::Error
                }
            }
            Expr::ArrayInit { elements, span } => {
                let mut elem_ty = Type::Unknown;
                for elem in elements {
                    let ty = self.analyze_expression(elem);
                    if elem_ty == Type::Unknown && ty != Type::Error {
                        elem_ty = ty;
                    } else if elem_ty != Type::Unknown && ty != Type::Error && !self.types_compatible(&elem_ty, &ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Array elements have inconsistent types: {:?} and {:?}", elem_ty, ty),
                            "MER0156".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                }
                Type::Array(Box::new(elem_ty))
            }
            Expr::Index { object, index, span } => {
                let obj_ty = self.analyze_expression(object);
                let idx_ty = self.analyze_expression(index);
                if idx_ty != Type::Int && idx_ty != Type::Unknown && idx_ty != Type::Error {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Array index must be of type Int, found {:?}", idx_ty),
                        "MER0157".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
                if let Type::Array(inner) = obj_ty {
                    *inner
                } else {
                    Type::Unknown
                }
            }
            Expr::Match { value, arms, span: _ } => {
                let val_ty = self.analyze_expression(value);
                let mut return_type = Type::Unknown;
                for (pat, expr) in arms {
                    self.enter_scope();
                    self.validate_pattern(pat, &val_ty);
                    
                    let ty = self.analyze_expression(expr);
                    if return_type == Type::Unknown && ty != Type::Error {
                        return_type = ty;
                    } else if return_type != Type::Unknown && ty != Type::Error && !self.types_compatible(&return_type, &ty) {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Match arms have incompatible types: {:?} and {:?}", return_type, ty),
                            "MER0159".to_string(),
                            expr.span(),
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                    self.exit_scope();
                }
                return_type
            }
            Expr::EnumInit { enum_name, type_args, variant_name, values, span } => {
                let actual_name = if !type_args.is_empty() {
                    let mut dummy_ty = Type::Generic(enum_name.clone(), type_args.clone());
                    self.resolve_type(&mut dummy_ty, *span);
                    if let Type::Enum(mono_name) = dummy_ty {
                        mono_name
                    } else {
                        enum_name.clone()
                    }
                } else if let Some(generic_stmt) = self.generic_enums.get(enum_name).cloned() {
                    if let Stmt::EnumDef { type_params, variants: generic_variants, .. } = generic_stmt {
                        let mut inferred_args = vec![Type::Unknown; type_params.len()];
                        if let Some(g_variant_types) = generic_variants.iter().find(|(n, _)| n == variant_name).map(|(_, t)| t) {
                            for (i, v_type) in g_variant_types.iter().enumerate() {
                                if i < values.len() {
                                    let arg_ty = self.analyze_expression(&values[i]);
                                    if let Type::Struct(t_name) = v_type {
                                        if let Some(pos) = type_params.iter().position(|p| p.name == *t_name) {
                                            if inferred_args[pos] == Type::Unknown {
                                                inferred_args[pos] = arg_ty.clone();
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if inferred_args.iter().all(|t| *t != Type::Unknown) {
                            let mut dummy_ty = Type::Generic(enum_name.clone(), inferred_args);
                            self.resolve_type(&mut dummy_ty, *span);
                            if let Type::Enum(mono_name) = dummy_ty {
                                mono_name
                            } else {
                                enum_name.clone()
                            }
                        } else {
                            enum_name.clone()
                        }
                    } else {
                        enum_name.clone()
                    }
                } else {
                    enum_name.clone()
                };

                if let Some(enum_sig) = self.enums.get(&actual_name).cloned() {
                    if let Some((_, expected_types)) = enum_sig.variants.iter().find(|(n, _)| n == variant_name) {
                        if values.len() != expected_types.len() {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Enum variant '{}::{}' expects {} arguments, but found {}", enum_name, variant_name, expected_types.len(), values.len()),
                                "MER0160".to_string(),
                                *span,
                                DiagnosticCategory::Semantic,
                                None,
                            ));
                        }
                        for (i, v) in values.iter().enumerate() {
                            let actual_type = self.analyze_expression(v);
                            if i < expected_types.len() && !self.types_compatible(&expected_types[i], &actual_type) {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Type mismatch in enum variant: expected {:?}, found {:?}", expected_types[i], actual_type),
                                    "MER0161".to_string(),
                                    v.span(),
                                    DiagnosticCategory::Semantic,
                                    None,
                                ));
                            }
                        }
                        return Type::Enum(actual_name);
                    } else {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Variant '{}' not found in enum '{}'", variant_name, actual_name),
                            "MER0163".to_string(),
                            *span,
                            DiagnosticCategory::Semantic,
                            None,
                        ));
                    }
                    return Type::Enum(enum_name.clone());
                } else if enum_name == "Option" {
                    if variant_name == "Some" {
                        if values.len() == 1 {
                            let val_ty = self.analyze_expression(&values[0]);
                            return Type::Option(Box::new(val_ty));
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                "Option::Some expects exactly 1 value".to_string(),
                                "MER0164".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            return Type::Unknown;
                        }
                    } else if variant_name == "None" {
                        if !values.is_empty() {
                            self.diagnostics.push(Diagnostic::new(
                                "Option::None does not take a value".to_string(),
                                "MER0165".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                        return Type::Unknown;
                    }
                } else if enum_name == "Result" {
                    if variant_name == "Ok" {
                        if values.len() == 1 {
                            let val_ty = self.analyze_expression(&values[0]);
                            return Type::Result(Box::new(val_ty), Box::new(Type::Unknown));
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                "Result::Ok expects exactly 1 value".to_string(),
                                "MER0164".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            return Type::Unknown;
                        }
                    } else if variant_name == "Err" {
                        if values.len() == 1 {
                            let val_ty = self.analyze_expression(&values[0]);
                            return Type::Result(Box::new(Type::Unknown), Box::new(val_ty));
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                "Result::Err expects exactly 1 value".to_string(),
                                "MER0164".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                            return Type::Unknown;
                        }
                    }
                }

                self.diagnostics.push(Diagnostic::new(
                    format!("Enum '{}' not found", enum_name),
                    "MER0166".to_string(),
                    *span,
                    DiagnosticCategory::Semantic,
                    None,
                ));
                Type::Error
            }
        }
    }

    fn validate_pattern(&mut self, pat: &meridian_ast::Pattern, ty: &Type) {
        use meridian_ast::Pattern;
        match pat {
            Pattern::CatchAll(_) => {},
            Pattern::Identifier(name, span) => {
                self.scopes.last_mut().unwrap().insert(name.clone(), SymbolInfo {
                    ty: ty.clone(),
                    mutable: false,
                    span: *span,
                    borrows: vec![],
                });
            },
            Pattern::Number(_, span) => {
                if *ty != Type::Number && *ty != Type::Unknown {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Pattern expected type {:?}, found Number", ty),
                        "MER0167".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
            },
            Pattern::Int(_, span) => {
                if *ty != Type::Int && *ty != Type::Unknown {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Pattern expected type {:?}, found Int", ty),
                        "MER0169".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
            },
            Pattern::String(_, span) => {
                if *ty != Type::String && *ty != Type::Unknown {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Pattern expected type {:?}, found String", ty),
                        "MER0168".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
            },
            Pattern::Bool(_, span) => {
                if *ty != Type::Bool && *ty != Type::Unknown {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Pattern expected type {:?}, found Bool", ty),
                        "MER0170".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
            },
            Pattern::EnumVariant { enum_name, variant_name, binding_names, span } => {
                // Check if the enum type matches the matched value's type
                let mut payload_tys: Vec<Type> = Vec::new();
                
                match ty {
                    Type::Enum(expected_enum) => {
                        if expected_enum != enum_name {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Pattern expected enum '{}', found enum '{}'", expected_enum, enum_name),
                                "MER0171".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        } else if let Some(sig) = self.enums.get(enum_name) {
                            if let Some((_, vtypes)) = sig.variants.iter().find(|(n, _)| n == variant_name) {
                                payload_tys = vtypes.clone();
                            } else {
                                self.diagnostics.push(Diagnostic::new(
                                    format!("Variant '{}' not found in enum '{}'", variant_name, enum_name),
                                    "MER0173".to_string(),
                                    *span,
                                    DiagnosticCategory::Type,
                                    None,
                                ));
                            }
                        }
                    }
                    Type::Option(inner) => {
                        if enum_name != "Option" {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Pattern expected Option, found enum '{}'", enum_name),
                                "MER0171".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        } else if variant_name == "Some" {
                            payload_tys = vec![*inner.clone()];
                        } else if variant_name == "None" {
                            payload_tys = vec![];
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Variant '{}' not found in Option", variant_name),
                                "MER0173".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    }
                    Type::Result(ok_ty, err_ty) => {
                        if enum_name != "Result" {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Pattern expected Result, found enum '{}'", enum_name),
                                "MER0171".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        } else if variant_name == "Ok" {
                            payload_tys = vec![*ok_ty.clone()];
                        } else if variant_name == "Err" {
                            payload_tys = vec![*err_ty.clone()];
                        } else {
                            self.diagnostics.push(Diagnostic::new(
                                format!("Variant '{}' not found in Result", variant_name),
                                "MER0173".to_string(),
                                *span,
                                DiagnosticCategory::Type,
                                None,
                            ));
                        }
                    }
                    Type::Unknown | Type::Error => {}
                    _ => {
                        self.diagnostics.push(Diagnostic::new(
                            format!("Pattern expected enum '{}', found {:?}", enum_name, ty),
                            "MER0172".to_string(),
                            *span,
                            DiagnosticCategory::Type,
                            None,
                        ));
                    }
                }
                
                if payload_tys.len() != binding_names.len() && !matches!(ty, Type::Unknown | Type::Error) {
                    self.diagnostics.push(Diagnostic::new(
                        format!("Pattern expected {} bindings, found {}", payload_tys.len(), binding_names.len()),
                        "MER0162".to_string(),
                        *span,
                        DiagnosticCategory::Type,
                        None,
                    ));
                }
                
                // If there are bindings, assign them the type of the inner payloads if any
                for (i, b_name) in binding_names.iter().enumerate() {
                    let b_ty = if i < payload_tys.len() { payload_tys[i].clone() } else { Type::Unknown };
                    self.scopes.last_mut().unwrap().insert(b_name.clone(), SymbolInfo {
                        ty: b_ty,
                        mutable: false,
                        span: *span,
                        borrows: vec![],
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meridian_lexer::Lexer;
    use meridian_parser::Parser;

    fn analyze(src: &str) -> Vec<Diagnostic> {
        let mut parser = Parser::new(Lexer::new(src));
        let program = parser.parse_program();
        assert!(parser.diagnostics.is_empty(), "Parser diagnostics: {:?}", parser.diagnostics);
        let mut analyzer = SemanticAnalyzer::new();
        analyzer.analyze_program(&program);
        analyzer.diagnostics
    }

    #[test]
    fn test_native_hashmap_annotation_and_json_functions() {
        let diags = analyze(
            r#"
            fn main() {
                let m: HashMap = hashmap_new();
                hashmap_insert(m, "k", 1);
                let s: String = json_stringify(42);
                print s;
            }
            "#,
        );
        assert!(diags.is_empty(), "Unexpected diagnostics: {:?}", diags);
    }

    #[test]
    fn test_scoped_borrow_release_and_immutable_field_assign() {
        let ok_diags = analyze(
            r#"
            fn main() {
                let mut x = 5;
                if true {
                    let r = &mut x;
                    print *r;
                }
                x = 10;
                print x;
            }
            "#,
        );
        assert!(ok_diags.is_empty(), "Scoped borrow should be released: {:?}", ok_diags);

        let err_diags = analyze(
            r#"
            struct Point { x: Int, y: Int }
            fn main() {
                let p = Point { x: 1, y: 2 };
                p.x = 3;
            }
            "#,
        );
        assert!(err_diags.iter().any(|d| d.machine_code == "MER0101"));
    }

    #[test]
    fn test_missing_struct_field_and_unknown_enum_variant_in_match() {
        let missing_field = analyze(
            r#"
            struct Point { x: Int, y: Int }
            fn main() {
                let p = Point { x: 1 };
            }
            "#,
        );
        assert!(missing_field.iter().any(|d| d.machine_code == "MER0143"));

        let bad_variant = analyze(
            r#"
            fn main() {
                let opt: Option<Int> = Option::Some(1);
                let v = match opt {
                    Option::Bogus => { 0 }
                    Option::None => { 1 }
                };
                print v;
            }
            "#,
        );
        assert!(bad_variant.iter().any(|d| d.machine_code == "MER0173"));
    }

    #[test]
    fn test_function_return_and_unsafe_state_do_not_leak() {
        let diags = analyze(
            r#"
            fn f() -> Int { 1 }
            return 2;
            "#,
        );
        assert!(diags.iter().any(|d| d.machine_code == "MER0118"));
    }
}
