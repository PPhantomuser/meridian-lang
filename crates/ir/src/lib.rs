use meridian_ast::{BinaryOperator, Expr, Program, Stmt, Type};
use std::collections::HashMap;

pub type Register = usize;
pub type ConstIndex = usize;
pub type Offset = usize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintType {
    Float,
    Int,
    String,
    Bool,
    Option,
    Result,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Opcode {
    LoadConst(Register, ConstIndex),   // dest, const_idx
    Move(Register, Register),          // dest, src
    Add(Register, Register, Register, bool), // dest, left, right, is_float
    Sub(Register, Register, Register, bool), // dest, left, right, is_float
    Mul(Register, Register, Register, bool), // dest, left, right, is_float
    Div(Register, Register, Register, bool), // dest, left, right, is_float
    Eq(Register, Register, Register, bool),  // dest, left, right, is_float
    Ne(Register, Register, Register, bool),  // dest, left, right, is_float
    Lt(Register, Register, Register, bool),  // dest, left, right, is_float
    Le(Register, Register, Register, bool),  // dest, left, right, is_float
    Gt(Register, Register, Register, bool),  // dest, left, right, is_float
    Ge(Register, Register, Register, bool),  // dest, left, right, is_float
    JumpIfFalse(Register, Offset),     // condition, target_offset
    Jump(Offset),                      // target_offset
    Call(Register, String, Register, usize), // dest, function_name, arg_start_reg, arg_count
    Return(Register),                  // src
    Print(Register, PrintType),             // src, print_type
    Borrow(Register, Register),        // dest, src_reg
    Dereference(Register, Register),   // dest, src_reg
    DerefAssign(Register, Register),   // ptr_reg, val_reg (no dest)
    AsyncCall(Register, String, Register, usize), // dest, func, arg_start, count
    Await(Register, Register),         // dest, src_future
    Spawn(Register, Register),         // dest, src_future
    MakeStruct(Register, usize, Register), // dest, field_count, first_field_reg
    FieldAccess(Register, Register, usize), // dest, obj, field_idx
    FieldAssign(Register, usize, Register), // obj, field_idx, value (no dest)
    MakeArray(Register, Register, usize), // dest, first_elem_reg, count
    ArrayIndex(Register, Register, Register), // dest, obj, index
    ArrayAssign(Register, Register, Register), // obj, index, value
    MakeEnum(Register, usize, Register, usize), // dest, variant_idx, value_start_reg, count
    CheckEnum(Register, Register, usize), // dest, obj, variant_idx
    ExtractEnum(Register, Register, usize), // dest_start, obj (gets inner values), count
    TryUnwrap(Register, Register),     // dest, src (unwraps Ok, returns if Err)
    Neg(Register, Register, bool),     // dest, src, is_float
    Not(Register, Register),           // dest, src (boolean NOT)
    Mod(Register, Register, Register, bool), // dest, left, right, is_float
    CastInt(Register, Register, bool), // dest, src, from_float
    CastNumber(Register, Register),    // dest, src (Int/Number -> Number)
    MakeClosure(Register, String, Register, usize), // dest, fn_name, cap_start, cap_count
    CallClosure(Register, Register, Register, usize), // dest, closure_reg, arg_start, arg_count
    LoadCapture(Register, Register, usize), // dest, env_reg, cap_idx
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConstValue {
    Number(f64),
    Int(i64),
    String(String),
    Bool(bool),
}

#[derive(Debug, Clone, Default)]
pub struct Chunk {
    pub instructions: Vec<Opcode>,
    pub constants: Vec<ConstValue>,
    pub byte_offsets: Vec<usize>,
    pub local_names: Vec<(String, Register)>,
}

impl Chunk {
    pub fn add_constant(&mut self, val: ConstValue) -> ConstIndex {
        if let Some(idx) = self.constants.iter().position(|c| c == &val) {
            return idx;
        }
        self.constants.push(val);
        self.constants.len() - 1
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProgramIR {
    pub main_chunk: Chunk,
    pub functions: HashMap<String, (Chunk, bool, usize)>,
    pub extern_functions: HashMap<String, usize>, // name -> arg_count
    pub macros: HashMap<String, (Vec<meridian_ast::Parameter>, Expr)>,
    pub struct_layouts: HashMap<String, Vec<String>>,
    pub enum_layouts: HashMap<String, Vec<String>>,
}

pub struct Compiler {
    program_ir: ProgramIR,
    current_chunk: Chunk,
    next_reg: Register,
    async_counter: usize,
    locals: HashMap<String, Register>,
    loop_contexts: Vec<LoopContext>,
    type_map: HashMap<meridian_diagnostics::Span, meridian_ast::Type>,
    resolved_names: HashMap<meridian_diagnostics::Span, String>,
    auto_borrows: std::collections::HashSet<meridian_diagnostics::Span>,
    current_ensures: Vec<Expr>,
}

#[derive(Debug, Clone)]
struct LoopContext {
    break_patches: Vec<usize>,
    continue_patches: Vec<usize>,
}

impl Compiler {
    pub fn new(
        type_map: HashMap<meridian_diagnostics::Span, meridian_ast::Type>,
        resolved_names: HashMap<meridian_diagnostics::Span, String>,
        auto_borrows: std::collections::HashSet<meridian_diagnostics::Span>,
        struct_layouts: HashMap<String, Vec<String>>,
        enum_layouts: HashMap<String, Vec<String>>,
    ) -> Self {
        let program_ir = ProgramIR {
            struct_layouts,
            enum_layouts,
            ..Default::default()
        };

        Self {
            program_ir,
            current_chunk: Chunk::default(),
            next_reg: 0,
            async_counter: 0,
            locals: HashMap::new(),
            loop_contexts: Vec::new(),
            type_map,
            resolved_names,
            auto_borrows,
            current_ensures: Vec::new(),
        }
    }

    fn alloc_reg(&mut self) -> Register {
        let r = self.next_reg;
        self.next_reg += 1;
        r
    }

    pub fn compile(mut self, program: &Program) -> ProgramIR {
        let mut function_stmts = Vec::new();
        let mut main_stmts = Vec::new();
        for stmt in &program.statements {
            if let Stmt::MacroDef { name, parameters, body, .. } = stmt {
                self.program_ir.macros.insert(name.clone(), (parameters.clone(), body.clone()));
            } else if let Stmt::Function { name, type_params, .. } = stmt {
                if type_params.is_empty() {
                    function_stmts.push((name.clone(), stmt));
                }
            } else if let Stmt::ExternBlock { functions, .. } = stmt {
                for func in functions {
                    if let Stmt::Function { name, parameters, .. } = func {
                        self.program_ir.extern_functions.insert(name.clone(), parameters.len());
                    }
                }
            } else if let Stmt::TraitDef { .. } = stmt {
                // Traits are purely compile-time
            } else if let Stmt::Impl { target_name, methods, type_params, .. } = stmt {
                if type_params.is_empty() {
                    for method in methods {
                    if let Stmt::Function { name, .. } = method {
                        // Mangling exactly as in semantic analyzer
                        let mangled = format!("{}_{}", target_name, name);
                        function_stmts.push((mangled, method));
                    }
                }
                }
            } else {
                main_stmts.push(stmt);
            }
        }

        for (mangled_name, stmt) in function_stmts {
            if let Stmt::Function { parameters, is_async, body, requires, ensures, .. } = stmt {
                let saved_chunk = std::mem::take(&mut self.current_chunk);
                let saved_next_reg = self.next_reg;
                let saved_locals = std::mem::take(&mut self.locals);
                let saved_ensures = std::mem::take(&mut self.current_ensures);

                self.next_reg = 0;
                for param in parameters {
                    let reg = self.alloc_reg();
                    self.locals.insert(param.name.clone(), reg);
                }

                // Emit runtime guards for opt-in `requires` preconditions
                for req in requires {
                    self.emit_contract_guard(req, "Contract failed: requires");
                }

                self.current_ensures = ensures.clone();
                let ret_reg = self.compile_expr(body);
                self.emit_ensures_guards(ret_reg);
                self.current_chunk.instructions.push(Opcode::Return(ret_reg));

                let compiled_fn = std::mem::take(&mut self.current_chunk);
                self.program_ir.functions.insert(mangled_name, (compiled_fn, *is_async, parameters.len()));

                self.current_chunk = saved_chunk;
                self.next_reg = saved_next_reg;
                self.locals = saved_locals;
                self.current_ensures = saved_ensures;
                self.loop_contexts = Vec::new(); // functions don't inherit loop context
            }
        }

        for stmt in &main_stmts {
            self.compile_stmt(stmt);
        }

        // A10: Auto-call main if explicitly defined, but only if not called explicitly
        let mut has_explicit_main_call = false;
        for stmt in &main_stmts {
            if let meridian_ast::Stmt::Expr(meridian_ast::Expr::Call { callee, .. }) = stmt {
                if let meridian_ast::Expr::Identifier(name, _) = &**callee {
                    if name == "main" {
                        has_explicit_main_call = true;
                    }
                }
            }
        }
        
        if self.program_ir.functions.contains_key("main") && !has_explicit_main_call {
            let ret_reg = self.alloc_reg();
            self.current_chunk.instructions.push(Opcode::Call(ret_reg, "main".to_string(), 0, 0));
        }

        self.program_ir.main_chunk = self.current_chunk;
        self.program_ir
    }

    fn compile_stmt(&mut self, stmt: &Stmt) {
        let span_start = stmt.span().start;
        self.compile_stmt_inner(stmt);
        if self.current_chunk.byte_offsets.len() < self.current_chunk.instructions.len() {
            self.current_chunk.byte_offsets.resize(self.current_chunk.instructions.len(), span_start);
        }
    }

    fn compile_stmt_inner(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::TraitDef { .. } => {
                // Ignore, purely compile time
            }
            Stmt::Let { name, initializer, .. } => {
                let val_reg = self.compile_expr(initializer);
                let var_reg = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::Move(var_reg, val_reg));
                self.locals.insert(name.clone(), var_reg);
                self.current_chunk.local_names.push((name.clone(), var_reg));
            }
            Stmt::LetTuple { names, initializer, .. } => {
                let tuple_reg = self.compile_expr(initializer);
                for (i, name) in names.iter().enumerate() {
                    let elem_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::FieldAccess(elem_reg, tuple_reg, i));
                    self.locals.insert(name.clone(), elem_reg);
                    self.current_chunk.local_names.push((name.clone(), elem_reg));
                }
            }
            Stmt::Print(expr, _) => {
                let print_type = if let Some(ty) = self.type_map.get(&expr.span()) {
                    match ty {
                        Type::Number => PrintType::Float,
                        Type::Int => PrintType::Int,
                        Type::String => PrintType::String,
                        Type::Bool => PrintType::Bool,
                        Type::Option(_) => PrintType::Option,
                        Type::Result(_, _) => PrintType::Result,
                        _ => PrintType::Int, // Avoid bitcasting pointers/integers as subnormal f64
                    }
                } else {
                    PrintType::Int
                };
                let reg = self.compile_expr(expr);
                self.current_chunk.instructions.push(Opcode::Print(reg, print_type));
            }
            Stmt::Expr(expr) => {
                self.compile_expr(expr);
            }
            Stmt::While { condition, body, .. } => {
                let start_offset = self.current_chunk.instructions.len();
                
                let cond_reg = self.compile_expr(condition);
                let jump_if_false_idx = self.current_chunk.instructions.len();
                self.current_chunk.instructions.push(Opcode::JumpIfFalse(cond_reg, 0)); // patch later
                
                self.loop_contexts.push(LoopContext {
                    break_patches: Vec::new(),
                    continue_patches: Vec::new(),
                });
                
                self.compile_expr(body);
                
                let loop_ctx = self.loop_contexts.pop().unwrap();
                for patch_idx in loop_ctx.continue_patches {
                    self.current_chunk.instructions[patch_idx] = Opcode::Jump(start_offset);
                }
                self.current_chunk.instructions.push(Opcode::Jump(start_offset));
                
                let end_offset = self.current_chunk.instructions.len();
                self.current_chunk.instructions[jump_if_false_idx] = Opcode::JumpIfFalse(cond_reg, end_offset);
                
                for patch_idx in loop_ctx.break_patches {
                    self.current_chunk.instructions[patch_idx] = Opcode::Jump(end_offset);
                }
            }
            Stmt::For { iterator, iterable, body, .. } => {
                if let Expr::Range { start, end, inclusive, .. } = iterable {
                    let start_reg = self.compile_expr(start);
                    let end_reg = self.compile_expr(end);
                    let is_float = self.type_map.get(&start.span()) == Some(&Type::Number)
                        || self.type_map.get(&end.span()) == Some(&Type::Number);

                    let saved_locals = self.locals.clone();
                    let iter_reg = self.alloc_reg();
                    self.locals.insert(iterator.clone(), iter_reg);
                    self.current_chunk.instructions.push(Opcode::Move(iter_reg, start_reg));

                    let loop_start_offset = self.current_chunk.instructions.len();

                    // condition: iter < end (or <= if inclusive)
                    let cond_reg = self.alloc_reg();
                    if *inclusive {
                        self.current_chunk.instructions.push(Opcode::Le(cond_reg, iter_reg, end_reg, is_float));
                    } else {
                        self.current_chunk.instructions.push(Opcode::Lt(cond_reg, iter_reg, end_reg, is_float));
                    }

                    let jump_if_false_idx = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::JumpIfFalse(cond_reg, 0)); // patch later

                    self.loop_contexts.push(LoopContext {
                        break_patches: Vec::new(),
                        continue_patches: Vec::new(),
                    });

                    self.compile_expr(body);

                    let continue_offset = self.current_chunk.instructions.len();
                    let loop_ctx = self.loop_contexts.pop().unwrap();
                    for patch_idx in loop_ctx.continue_patches {
                        self.current_chunk.instructions[patch_idx] = Opcode::Jump(continue_offset);
                    }

                    // increment iter
                    let one_const = if is_float { ConstValue::Number(1.0) } else { ConstValue::Int(1) };
                    let one_idx = self.current_chunk.add_constant(one_const);
                    let one_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(one_reg, one_idx));
                    self.current_chunk.instructions.push(Opcode::Add(iter_reg, iter_reg, one_reg, is_float));

                    self.current_chunk.instructions.push(Opcode::Jump(loop_start_offset));

                    let end_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_if_false_idx] = Opcode::JumpIfFalse(cond_reg, end_offset);

                    for patch_idx in loop_ctx.break_patches {
                        self.current_chunk.instructions[patch_idx] = Opcode::Jump(end_offset);
                    }
                    self.locals = saved_locals;
                } else if matches!(self.type_map.get(&iterable.span()), Some(Type::String)) {
                    // String character iteration: for ch in s
                    let str_reg = self.compile_expr(iterable);
                    let len_arg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(len_arg, str_reg));
                    let len_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Call(len_reg, "string_len".to_string(), len_arg, 1));

                    let zero_idx = self.current_chunk.add_constant(ConstValue::Int(0));
                    let idx_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(idx_reg, zero_idx));

                    let one_idx = self.current_chunk.add_constant(ConstValue::Int(1));
                    let one_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(one_reg, one_idx));

                    let saved_locals = self.locals.clone();
                    let iter_reg = self.alloc_reg();
                    self.locals.insert(iterator.clone(), iter_reg);

                    let loop_start_offset = self.current_chunk.instructions.len();
                    let cond_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Lt(cond_reg, idx_reg, len_reg, false));

                    let jump_if_false_idx = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::JumpIfFalse(cond_reg, 0));

                    let next_idx = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Add(next_idx, idx_reg, one_reg, false));
                    let arg_s = self.alloc_reg();
                    let arg_i = self.alloc_reg();
                    let arg_e = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(arg_s, str_reg));
                    self.current_chunk.instructions.push(Opcode::Move(arg_i, idx_reg));
                    self.current_chunk.instructions.push(Opcode::Move(arg_e, next_idx));
                    self.current_chunk.instructions.push(Opcode::Call(iter_reg, "string_substring".to_string(), arg_s, 3));

                    self.loop_contexts.push(LoopContext {
                        break_patches: Vec::new(),
                        continue_patches: Vec::new(),
                    });

                    self.compile_expr(body);

                    let continue_offset = self.current_chunk.instructions.len();
                    let loop_ctx = self.loop_contexts.pop().unwrap();
                    for patch_idx in loop_ctx.continue_patches {
                        self.current_chunk.instructions[patch_idx] = Opcode::Jump(continue_offset);
                    }

                    self.current_chunk.instructions.push(Opcode::Add(idx_reg, idx_reg, one_reg, false));
                    self.current_chunk.instructions.push(Opcode::Jump(loop_start_offset));

                    let end_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_if_false_idx] = Opcode::JumpIfFalse(cond_reg, end_offset);

                    for patch_idx in loop_ctx.break_patches {
                        self.current_chunk.instructions[patch_idx] = Opcode::Jump(end_offset);
                    }
                    self.locals = saved_locals;
                } else {
                    // Array iteration: for item in arr
                    let arr_reg = self.compile_expr(iterable);
                    let len_arg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(len_arg, arr_reg));
                    let len_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Call(len_reg, "len".to_string(), len_arg, 1));

                    let zero_idx = self.current_chunk.add_constant(ConstValue::Int(0));
                    let idx_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(idx_reg, zero_idx));

                    let one_idx = self.current_chunk.add_constant(ConstValue::Int(1));
                    let one_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(one_reg, one_idx));

                    let saved_locals = self.locals.clone();
                    let iter_reg = self.alloc_reg();
                    self.locals.insert(iterator.clone(), iter_reg);

                    let loop_start_offset = self.current_chunk.instructions.len();
                    let cond_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Lt(cond_reg, idx_reg, len_reg, false));

                    let jump_if_false_idx = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::JumpIfFalse(cond_reg, 0));

                    self.current_chunk.instructions.push(Opcode::ArrayIndex(iter_reg, arr_reg, idx_reg));

                    self.loop_contexts.push(LoopContext {
                        break_patches: Vec::new(),
                        continue_patches: Vec::new(),
                    });

                    self.compile_expr(body);

                    let continue_offset = self.current_chunk.instructions.len();
                    let loop_ctx = self.loop_contexts.pop().unwrap();
                    for patch_idx in loop_ctx.continue_patches {
                        self.current_chunk.instructions[patch_idx] = Opcode::Jump(continue_offset);
                    }

                    self.current_chunk.instructions.push(Opcode::Add(idx_reg, idx_reg, one_reg, false));
                    self.current_chunk.instructions.push(Opcode::Jump(loop_start_offset));

                    let end_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_if_false_idx] = Opcode::JumpIfFalse(cond_reg, end_offset);

                    for patch_idx in loop_ctx.break_patches {
                        self.current_chunk.instructions[patch_idx] = Opcode::Jump(end_offset);
                    }
                    self.locals = saved_locals;
                }
            }
            Stmt::Break(_) => {
                let jump_idx = self.current_chunk.instructions.len();
                self.current_chunk.instructions.push(Opcode::Jump(0)); // patch later
                if let Some(ctx) = self.loop_contexts.last_mut() {
                    ctx.break_patches.push(jump_idx);
                }
            }
            Stmt::Continue(_) => {
                let jump_idx = self.current_chunk.instructions.len();
                self.current_chunk.instructions.push(Opcode::Jump(0)); // patch later
                if let Some(ctx) = self.loop_contexts.last_mut() {
                    ctx.continue_patches.push(jump_idx);
                }
            }
            Stmt::Return(expr_opt, _) => {
                let ret_reg = if let Some(expr) = expr_opt {
                    self.compile_expr(expr)
                } else {
                    let idx = self.current_chunk.add_constant(ConstValue::Number(0.0));
                    let reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(reg, idx));
                    reg
                };
                self.emit_ensures_guards(ret_reg);
                self.current_chunk.instructions.push(Opcode::Return(ret_reg));
            }
            Stmt::Function { .. } | Stmt::Import(_, _) | Stmt::ExternBlock { .. } | Stmt::StructDef { .. } | Stmt::EnumDef { .. } | Stmt::Impl { .. } => {}
            Stmt::MacroDef { name, parameters, body, .. } => {
                self.program_ir.macros.insert(name.clone(), (parameters.clone(), body.clone()));
            }
        }
    }

    fn emit_contract_guard(&mut self, cond_expr: &Expr, message: &str) {
        let cond_reg = self.compile_expr(cond_expr);
        let jump_if_false = self.current_chunk.instructions.len();
        self.current_chunk.instructions.push(Opcode::JumpIfFalse(cond_reg, 0));
        let jump_ok = self.current_chunk.instructions.len();
        self.current_chunk.instructions.push(Opcode::Jump(0));

        let fail_offset = self.current_chunk.instructions.len();
        self.current_chunk.instructions[jump_if_false] = Opcode::JumpIfFalse(cond_reg, fail_offset);
        let msg_idx = self.current_chunk.add_constant(ConstValue::String(message.to_string()));
        let msg_reg = self.alloc_reg();
        self.current_chunk.instructions.push(Opcode::LoadConst(msg_reg, msg_idx));
        self.current_chunk.instructions.push(Opcode::Print(msg_reg, PrintType::String));
        let false_idx = self.current_chunk.add_constant(ConstValue::Bool(false));
        let false_reg = self.alloc_reg();
        self.current_chunk.instructions.push(Opcode::LoadConst(false_reg, false_idx));
        let assert_dest = self.alloc_reg();
        self.current_chunk.instructions.push(Opcode::Call(assert_dest, "assert".to_string(), false_reg, 1));

        let ok_offset = self.current_chunk.instructions.len();
        self.current_chunk.instructions[jump_ok] = Opcode::Jump(ok_offset);
    }

    fn emit_ensures_guards(&mut self, ret_reg: Register) {
        if self.current_ensures.is_empty() {
            return;
        }
        let ensures = self.current_ensures.clone();
        let saved_locals = self.locals.clone();
        self.locals.insert("result".to_string(), ret_reg);
        for ens in &ensures {
            self.emit_contract_guard(ens, "Contract failed: ensures");
        }
        self.locals = saved_locals;
    }

    fn compile_expr(&mut self, expr: &Expr) -> Register {
        match expr {
            Expr::Number(n, _) => {
                let idx = self.current_chunk.add_constant(ConstValue::Number(*n));
                let reg = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::LoadConst(reg, idx));
                reg
            }
            Expr::String(s, _) => {
                let idx = self.current_chunk.add_constant(ConstValue::String(s.clone()));
                let reg = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::LoadConst(reg, idx));
                reg
            }
            Expr::Bool(b, _) => {
                let idx = self.current_chunk.add_constant(ConstValue::Bool(*b));
                let reg = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::LoadConst(reg, idx));
                reg
            }
            Expr::Identifier(name, _) => {
                *self.locals.get(name).unwrap()
            }
            Expr::Unary { operator, operand, span } => {
                let src = self.compile_expr(operand);
                let dest = self.alloc_reg();
                let is_float = if let Some(ty) = self.type_map.get(span) {
                    *ty == meridian_ast::Type::Number
                } else {
                    false // default to false or rely on checker
                };
                match operator {
                    meridian_ast::UnaryOperator::Minus => {
                        self.current_chunk.instructions.push(Opcode::Neg(dest, src, is_float));
                    }
                    meridian_ast::UnaryOperator::Not => {
                        self.current_chunk.instructions.push(Opcode::Not(dest, src));
                    }
                }
                dest
            }
            Expr::Binary { left, operator, right, span } => {
                let left_reg = self.compile_expr(left);
                let right_reg = self.compile_expr(right);
                let dest = self.alloc_reg();
                let left_ty = self.type_map.get(&left.span());
                let right_ty = self.type_map.get(&right.span());
                if left_ty == Some(&Type::String) || right_ty == Some(&Type::String) {
                    let helper = match operator {
                        BinaryOperator::Add => Some("string_concat"),
                        BinaryOperator::Equal => Some("string_eq"),
                        BinaryOperator::NotEqual => Some("string_ne"),
                        _ => None,
                    };
                    if let Some(fn_name) = helper {
                        let arg_start = self.alloc_reg();
                        self.alloc_reg();
                        self.current_chunk.instructions.push(Opcode::Move(arg_start, left_reg));
                        self.current_chunk.instructions.push(Opcode::Move(arg_start + 1, right_reg));
                        self.current_chunk.instructions.push(Opcode::Call(dest, fn_name.to_string(), arg_start, 2));
                        return dest;
                    }
                }
                let is_comparison = matches!(
                    operator,
                    BinaryOperator::Equal
                        | BinaryOperator::NotEqual
                        | BinaryOperator::LessThan
                        | BinaryOperator::LessThanEqual
                        | BinaryOperator::GreaterThan
                        | BinaryOperator::GreaterThanEqual
                );
                let is_float = if is_comparison {
                    self.type_map.get(&left.span()) == Some(&Type::Number)
                        || self.type_map.get(&right.span()) == Some(&Type::Number)
                } else {
                    self.type_map.get(span) == Some(&Type::Number)
                };
                
                let op = match operator {
                    BinaryOperator::Add => Opcode::Add(dest, left_reg, right_reg, is_float),
                    BinaryOperator::Subtract => Opcode::Sub(dest, left_reg, right_reg, is_float),
                    BinaryOperator::Multiply => Opcode::Mul(dest, left_reg, right_reg, is_float),
                    BinaryOperator::Divide => Opcode::Div(dest, left_reg, right_reg, is_float),
                    BinaryOperator::Modulo => Opcode::Mod(dest, left_reg, right_reg, is_float),
                    BinaryOperator::Equal => Opcode::Eq(dest, left_reg, right_reg, is_float),
                    BinaryOperator::NotEqual => Opcode::Ne(dest, left_reg, right_reg, is_float),
                    BinaryOperator::LessThan => Opcode::Lt(dest, left_reg, right_reg, is_float),
                    BinaryOperator::LessThanEqual => Opcode::Le(dest, left_reg, right_reg, is_float),
                    BinaryOperator::GreaterThan => Opcode::Gt(dest, left_reg, right_reg, is_float),
                    BinaryOperator::GreaterThanEqual => Opcode::Ge(dest, left_reg, right_reg, is_float),
                };
                self.current_chunk.instructions.push(op);
                dest
            }
            Expr::Call { callee, arguments, span: _ } => {
                if let Expr::Identifier(name, callee_span) = &**callee {
                    if !self.locals.contains_key(name) {
                        let mut actual_name = self.resolved_names.get(callee_span).unwrap_or(name).clone();
                        if actual_name == "len" && arguments.len() == 1 {
                            match self.type_map.get(&arguments[0].span()) {
                                Some(Type::Array(_)) => actual_name = "array_len".to_string(),
                                Some(Type::String) => actual_name = "string_len".to_string(),
                                _ => {}
                            }
                        } else if actual_name == "assert_eq" && arguments.len() == 2 {
                            if self.type_map.get(&arguments[0].span()) == Some(&Type::String) {
                                actual_name = "assert_eq_str".to_string();
                            }
                        } else if actual_name == "hashmap_insert" && arguments.len() == 3 {
                            match self.type_map.get(&arguments[2].span()) {
                                Some(Type::String) => actual_name = "hashmap_insert_str".to_string(),
                                Some(Type::Int) => actual_name = "hashmap_insert_int".to_string(),
                                _ => {}
                            }
                        }

                        let mut arg_regs = Vec::new();
                        for arg in arguments {
                            arg_regs.push(self.compile_expr(arg));
                        }

                        let arg_start = self.alloc_reg();
                        for (i, reg) in arg_regs.iter().enumerate() {
                            if i > 0 { self.alloc_reg(); }
                            self.current_chunk.instructions.push(Opcode::Move(arg_start + i, *reg));
                        }

                        let dest = self.alloc_reg();
                        self.current_chunk.instructions.push(Opcode::Call(dest, actual_name, arg_start, arguments.len()));
                        return dest;
                    }
                }
                let closure_reg = self.compile_expr(callee);
                let mut arg_regs = Vec::new();
                for arg in arguments {
                    arg_regs.push(self.compile_expr(arg));
                }
                let arg_start = self.alloc_reg();
                for (i, reg) in arg_regs.iter().enumerate() {
                    if i > 0 { self.alloc_reg(); }
                    self.current_chunk.instructions.push(Opcode::Move(arg_start + i, *reg));
                }
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::CallClosure(dest, closure_reg, arg_start, arguments.len()));
                dest
            }
            Expr::MethodCall { object, method_name, arguments, span } => {
                let actual_name = self.resolved_names.get(span)
                    .cloned()
                    .unwrap_or_else(|| panic!("Method call name not resolved for '{}'", method_name));

                let mut obj_reg = self.compile_expr(object);
                if self.auto_borrows.contains(&object.span()) {
                    let dest = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Borrow(dest, obj_reg));
                    obj_reg = dest;
                }
                let mut arg_regs = vec![obj_reg];
                for arg in arguments {
                    arg_regs.push(self.compile_expr(arg));
                }

                let dest = self.alloc_reg();
                if actual_name == "__builtin_is_variant_0" {
                    self.current_chunk.instructions.push(Opcode::CheckEnum(dest, obj_reg, 0));
                    return dest;
                }
                if actual_name == "__builtin_is_variant_1" {
                    self.current_chunk.instructions.push(Opcode::CheckEnum(dest, obj_reg, 1));
                    return dest;
                }
                if actual_name == "__builtin_unwrap_or" {
                    let check_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::CheckEnum(check_reg, obj_reg, 0));
                    let jump_if_false = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::JumpIfFalse(check_reg, 0));
                    let extracted = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::ExtractEnum(extracted, obj_reg, 1));
                    self.current_chunk.instructions.push(Opcode::Move(dest, extracted));
                    let jump_end = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::Jump(0));
                    let else_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_if_false] = Opcode::JumpIfFalse(check_reg, else_offset);
                    self.current_chunk.instructions.push(Opcode::Move(dest, arg_regs[1]));
                    let end_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_end] = Opcode::Jump(end_offset);
                    return dest;
                }
                if actual_name == "__builtin_unwrap" {
                    let check_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::CheckEnum(check_reg, obj_reg, 0));
                    let jump_if_false = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::JumpIfFalse(check_reg, 0));
                    let extracted = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::ExtractEnum(extracted, obj_reg, 1));
                    self.current_chunk.instructions.push(Opcode::Move(dest, extracted));
                    let jump_end = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::Jump(0));
                    let else_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_if_false] = Opcode::JumpIfFalse(check_reg, else_offset);
                    let false_idx = self.current_chunk.add_constant(ConstValue::Bool(false));
                    let false_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(false_reg, false_idx));
                    let msg_idx = self.current_chunk.add_constant(ConstValue::String("Panic: called .unwrap() on None or Err".to_string()));
                    let msg_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(msg_reg, msg_idx));
                    let print_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(print_reg, msg_reg));
                    self.current_chunk.instructions.push(Opcode::Print(print_reg, PrintType::String));
                    let assert_dest = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Call(assert_dest, "assert".to_string(), false_reg, 1));
                    let end_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_end] = Opcode::Jump(end_offset);
                    return dest;
                }
                if actual_name == "__builtin_array_map" || actual_name == "__builtin_array_filter" {
                    let is_filter = actual_name == "__builtin_array_filter";
                    self.current_chunk.instructions.push(Opcode::MakeArray(dest, 0, 0));

                    let len_arg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(len_arg, obj_reg));
                    let len_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Call(len_reg, "array_len".to_string(), len_arg, 1));

                    let zero_idx = self.current_chunk.add_constant(ConstValue::Int(0));
                    let one_idx = self.current_chunk.add_constant(ConstValue::Int(1));
                    let idx_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(idx_reg, zero_idx));
                    let one_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(one_reg, one_idx));

                    let loop_start = self.current_chunk.instructions.len();
                    let cond_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Lt(cond_reg, idx_reg, len_reg, false));
                    let jump_done = self.current_chunk.instructions.len();
                    self.current_chunk.instructions.push(Opcode::JumpIfFalse(cond_reg, 0));

                    let elem_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::ArrayIndex(elem_reg, obj_reg, idx_reg));
                    let call_arg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(call_arg, elem_reg));
                    let fn_out = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::CallClosure(fn_out, arg_regs[1], call_arg, 1));

                    let skip_push_idx = if is_filter {
                        let j = self.current_chunk.instructions.len();
                        self.current_chunk.instructions.push(Opcode::JumpIfFalse(fn_out, 0));
                        Some(j)
                    } else {
                        None
                    };

                    let push_args = self.alloc_reg();
                    self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(push_args, dest));
                    self.current_chunk.instructions.push(Opcode::Move(push_args + 1, if is_filter { elem_reg } else { fn_out }));
                    let push_tmp = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Call(push_tmp, "array_push".to_string(), push_args, 2));

                    if let Some(j) = skip_push_idx {
                        let after_push = self.current_chunk.instructions.len();
                        self.current_chunk.instructions[j] = Opcode::JumpIfFalse(fn_out, after_push);
                    }

                    self.current_chunk.instructions.push(Opcode::Add(idx_reg, idx_reg, one_reg, false));
                    self.current_chunk.instructions.push(Opcode::Jump(loop_start));
                    let end_offset = self.current_chunk.instructions.len();
                    self.current_chunk.instructions[jump_done] = Opcode::JumpIfFalse(cond_reg, end_offset);
                    return dest;
                }

                let arg_start = self.alloc_reg();
                for (i, reg) in arg_regs.iter().enumerate() {
                    if i > 0 { self.alloc_reg(); }
                    self.current_chunk.instructions.push(Opcode::Move(arg_start + i, *reg));
                }

                self.current_chunk.instructions.push(Opcode::Call(dest, actual_name, arg_start, arg_regs.len()));
                dest
            }
            Expr::Int(n, _) => {
                let dest = self.alloc_reg();
                let const_idx = self.current_chunk.add_constant(ConstValue::Int(*n));
                self.current_chunk.instructions.push(Opcode::LoadConst(dest, const_idx));
                dest
            }
            Expr::EnumInit { enum_name, variant_name, values, span, .. } => {
                let actual_name = self.resolved_names.get(span).unwrap_or(enum_name).clone();
                let mut val_regs = Vec::new();
                for v in values {
                    val_regs.push(self.compile_expr(v));
                }
                
                let start_reg = self.alloc_reg();
                for (i, reg) in val_regs.iter().enumerate() {
                    if i > 0 { self.alloc_reg(); }
                    self.current_chunk.instructions.push(Opcode::Move(start_reg + i, *reg));
                }
                
                let dest = self.alloc_reg();
                let variants = self.program_ir.enum_layouts.get(&actual_name).unwrap();
                let variant_idx = variants.iter().position(|v| v == variant_name).unwrap();
                self.current_chunk.instructions.push(Opcode::MakeEnum(dest, variant_idx, start_reg, val_regs.len()));
                dest
            }
            Expr::Match { value, arms, .. } => {
                let val_reg = self.compile_expr(value);
                let dest = self.alloc_reg();
                let init_idx = self.current_chunk.add_constant(ConstValue::Int(0));
                self.current_chunk.instructions.push(Opcode::LoadConst(dest, init_idx));
                
                let mut end_jumps = Vec::new();
                
                for (pat, expr) in arms {
                    let old_locals = self.locals.clone();
                    use meridian_ast::Pattern;
                    match pat {
                        Pattern::CatchAll(_) => {
                            let res_reg = self.compile_expr(expr);
                            self.current_chunk.instructions.push(Opcode::Move(dest, res_reg));
                            let jmp_end = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::Jump(0));
                            end_jumps.push(jmp_end);
                            
                            self.locals = old_locals;
                            break; // CatchAll must be last semantically
                        }
                        Pattern::Identifier(name, _) => {
                            let bind_reg = self.alloc_reg();
                            self.current_chunk.instructions.push(Opcode::Move(bind_reg, val_reg));
                            self.locals.insert(name.clone(), bind_reg);
                            let res_reg = self.compile_expr(expr);
                            self.current_chunk.instructions.push(Opcode::Move(dest, res_reg));
                            let jmp_end = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::Jump(0));
                            end_jumps.push(jmp_end);

                            self.locals = old_locals;
                            break; // Variable binding is irrefutable
                        }
                        Pattern::EnumVariant { enum_name, variant_name, binding_names, span: pspan } => {
                            let actual_enum = self.resolved_names.get(pspan).unwrap_or(enum_name);
                            let variants = self.program_ir.enum_layouts.get(actual_enum).unwrap();
                            let variant_idx = variants.iter().position(|v| v == variant_name).unwrap();
                            
                            let check_reg = self.alloc_reg();
                            self.current_chunk.instructions.push(Opcode::CheckEnum(check_reg, val_reg, variant_idx));
                            
                            let jmp_next = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::JumpIfFalse(check_reg, 0));
                            
                            if !binding_names.is_empty() {
                                let start_reg = self.next_reg;
                                for b_name in binding_names {
                                    let bound_reg = self.alloc_reg();
                                    self.locals.insert(b_name.clone(), bound_reg);
                                }
                                self.current_chunk.instructions.push(Opcode::ExtractEnum(start_reg, val_reg, binding_names.len()));
                            }
                            
                            let res_reg = self.compile_expr(expr);
                            self.current_chunk.instructions.push(Opcode::Move(dest, res_reg));
                            
                            let jmp_end = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::Jump(0));
                            end_jumps.push(jmp_end);
                            
                            let next_offset = self.current_chunk.instructions.len();
                            self.current_chunk.instructions[jmp_next] = Opcode::JumpIfFalse(check_reg, next_offset);
                        }
                        Pattern::Number(n, _) => {
                            let num_reg = self.alloc_reg();
                            let const_idx = self.current_chunk.add_constant(ConstValue::Number(*n));
                            self.current_chunk.instructions.push(Opcode::LoadConst(num_reg, const_idx));
                            
                            let check_reg = self.alloc_reg();
                            self.current_chunk.instructions.push(Opcode::Eq(check_reg, val_reg, num_reg, true));
                            
                            let jmp_next = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::JumpIfFalse(check_reg, 0));
                            
                            let res_reg = self.compile_expr(expr);
                            self.current_chunk.instructions.push(Opcode::Move(dest, res_reg));
                            
                            let jmp_end = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::Jump(0));
                            end_jumps.push(jmp_end);
                            
                            let next_offset = self.current_chunk.instructions.len();
                            self.current_chunk.instructions[jmp_next] = Opcode::JumpIfFalse(check_reg, next_offset);
                        }
                        Pattern::Int(n, _) => {
                            let int_reg = self.alloc_reg();
                            let const_idx = self.current_chunk.add_constant(ConstValue::Int(*n));
                            self.current_chunk.instructions.push(Opcode::LoadConst(int_reg, const_idx));
                            
                            let check_reg = self.alloc_reg();
                            self.current_chunk.instructions.push(Opcode::Eq(check_reg, val_reg, int_reg, false));
                            
                            let jmp_next = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::JumpIfFalse(check_reg, 0));
                            
                            let res_reg = self.compile_expr(expr);
                            self.current_chunk.instructions.push(Opcode::Move(dest, res_reg));
                            
                            let jmp_end = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::Jump(0));
                            end_jumps.push(jmp_end);
                            
                            let next_offset = self.current_chunk.instructions.len();
                            self.current_chunk.instructions[jmp_next] = Opcode::JumpIfFalse(check_reg, next_offset);
                        }
                        Pattern::Bool(b, _) => {
                            let bool_reg = self.alloc_reg();
                            let const_idx = self.current_chunk.add_constant(ConstValue::Bool(*b));
                            self.current_chunk.instructions.push(Opcode::LoadConst(bool_reg, const_idx));

                            let check_reg = self.alloc_reg();
                            self.current_chunk.instructions.push(Opcode::Eq(check_reg, val_reg, bool_reg, false));

                            let jmp_next = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::JumpIfFalse(check_reg, 0));

                            let res_reg = self.compile_expr(expr);
                            self.current_chunk.instructions.push(Opcode::Move(dest, res_reg));

                            let jmp_end = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::Jump(0));
                            end_jumps.push(jmp_end);

                            let next_offset = self.current_chunk.instructions.len();
                            self.current_chunk.instructions[jmp_next] = Opcode::JumpIfFalse(check_reg, next_offset);
                        }
                        Pattern::String(s, _) => {
                            let str_reg = self.alloc_reg();
                            let const_idx = self.current_chunk.add_constant(ConstValue::String(s.clone()));
                            self.current_chunk.instructions.push(Opcode::LoadConst(str_reg, const_idx));

                            let check_reg = self.alloc_reg();
                            self.current_chunk.instructions.push(Opcode::Eq(check_reg, val_reg, str_reg, false));

                            let jmp_next = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::JumpIfFalse(check_reg, 0));

                            let res_reg = self.compile_expr(expr);
                            self.current_chunk.instructions.push(Opcode::Move(dest, res_reg));

                            let jmp_end = self.current_chunk.instructions.len();
                            self.current_chunk.instructions.push(Opcode::Jump(0));
                            end_jumps.push(jmp_end);

                            let next_offset = self.current_chunk.instructions.len();
                            self.current_chunk.instructions[jmp_next] = Opcode::JumpIfFalse(check_reg, next_offset);
                        }
                    }
                    self.locals = old_locals;
                }
                
                let end_offset = self.current_chunk.instructions.len();
                for jmp in end_jumps {
                    self.current_chunk.instructions[jmp] = Opcode::Jump(end_offset);
                }
                
                dest
            }
            Expr::Index { object, index, .. } => {
                let obj_reg = self.compile_expr(object);
                let index_reg = self.compile_expr(index);
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::ArrayIndex(dest, obj_reg, index_reg));
                dest
            }
            Expr::StructInit { name, fields, span, .. } => {
                let actual_name = self.resolved_names.get(span).unwrap_or(name).clone();
                let field_names = self.program_ir.struct_layouts.get(&actual_name).unwrap().clone();
                
                let mut compiled_fields = Vec::with_capacity(field_names.len());
                for expected_fname in &field_names {
                    let (_, expr) = fields.iter().find(|(n, _)| n == expected_fname).unwrap();
                    compiled_fields.push(self.compile_expr(expr));
                }

                let start_reg = self.next_reg;
                for val_reg in compiled_fields {
                    let slot_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::Move(slot_reg, val_reg));
                }
                
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::MakeStruct(dest, field_names.len(), start_reg));
                dest
            }
            Expr::ArrayInit { elements, .. } => {
                let mut elem_regs = Vec::new();
                for expr in elements {
                    elem_regs.push(self.compile_expr(expr));
                }
                
                let first_elem_reg = self.alloc_reg();
                for (i, reg) in elem_regs.iter().enumerate() {
                    if i > 0 { self.alloc_reg(); }
                    self.current_chunk.instructions.push(Opcode::Move(first_elem_reg + i, *reg));
                }
                
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::MakeArray(dest, first_elem_reg, elements.len()));
                dest
            }
            Expr::FieldAccess { object, field_name, span } => {
                let mut obj_reg = self.compile_expr(object);
                let dest = self.alloc_reg();
                
                let obj_ty = self.type_map.get(&object.span()).unwrap().clone();
                let struct_name = match obj_ty {
                    Type::Struct(n) => n,
                    Type::Reference(inner, _) => {
                        // Explicitly dereference before field access for AOT support
                        let deref_reg = self.alloc_reg();
                        self.current_chunk.instructions.push(Opcode::Dereference(deref_reg, obj_reg));
                        obj_reg = deref_reg;
                        
                        if let Type::Struct(n) = &*inner { n.clone() } else { panic!("FieldAccess on non-struct reference: {:?}", inner) }
                    }
                    _ => panic!("FieldAccess on non-struct type: {:?} at span {:?}", obj_ty, span),
                };
                let fields = self.program_ir.struct_layouts.get(&struct_name).unwrap();
                let field_idx = fields.iter().position(|f| f == field_name).unwrap();
                
                self.current_chunk.instructions.push(Opcode::FieldAccess(dest, obj_reg, field_idx));
                dest
            }
            Expr::FieldAssign { object, field_name, value, span: _span } => {
                let mut obj_reg = self.compile_expr(object);
                let val_reg = self.compile_expr(value);
                
                let obj_ty = self.type_map.get(&object.span()).unwrap().clone();
                let struct_name = match obj_ty {
                    Type::Struct(n) => n,
                    Type::Reference(inner, _) => {
                        let deref_reg = self.alloc_reg();
                        self.current_chunk.instructions.push(Opcode::Dereference(deref_reg, obj_reg));
                        obj_reg = deref_reg;
                        
                        if let Type::Struct(n) = &*inner { n.clone() } else { panic!("FieldAssign on non-struct reference") }
                    }
                    _ => panic!("FieldAssign on non-struct type"),
                };
                let fields = self.program_ir.struct_layouts.get(&struct_name).unwrap();
                let field_idx = fields.iter().position(|f| f == field_name).unwrap();

                self.current_chunk.instructions.push(Opcode::FieldAssign(obj_reg, field_idx, val_reg));
                val_reg
            }
            Expr::If { condition, then_branch, else_branch, .. } => {
                let cond_reg = self.compile_expr(condition);
                let dest = self.alloc_reg();
                
                let jump_if_false_idx = self.current_chunk.instructions.len();
                self.current_chunk.instructions.push(Opcode::JumpIfFalse(cond_reg, 0));
                
                let true_reg = self.compile_expr(then_branch);
                self.current_chunk.instructions.push(Opcode::Move(dest, true_reg));
                
                let jump_end_idx = self.current_chunk.instructions.len();
                self.current_chunk.instructions.push(Opcode::Jump(0));
                
                let false_start_offset = self.current_chunk.instructions.len();
                self.current_chunk.instructions[jump_if_false_idx] = Opcode::JumpIfFalse(cond_reg, false_start_offset);
                
                if let Some(else_branch) = else_branch {
                    let false_reg = self.compile_expr(else_branch);
                    self.current_chunk.instructions.push(Opcode::Move(dest, false_reg));
                } else {
                    let zero_idx = self.current_chunk.add_constant(ConstValue::Int(0));
                    self.current_chunk.instructions.push(Opcode::LoadConst(dest, zero_idx));
                }
                
                let end_offset = self.current_chunk.instructions.len();
                self.current_chunk.instructions[jump_end_idx] = Opcode::Jump(end_offset);
                
                dest
            }
            Expr::Assign { target, value, .. } => {
                if let Expr::Identifier(name, _) = &**target {
                    let val_reg = self.compile_expr(value);
                    let dest_reg = *self.locals.get(name).unwrap();
                    self.current_chunk.instructions.push(Opcode::Move(dest_reg, val_reg));
                    dest_reg
                } else if let Expr::Index { object, index, .. } = &**target {
                    let obj_reg = self.compile_expr(object);
                    let idx_reg = self.compile_expr(index);
                    let val_reg = self.compile_expr(value);
                    self.current_chunk.instructions.push(Opcode::ArrayAssign(obj_reg, idx_reg, val_reg));
                    val_reg
                } else if let Expr::Dereference { expr, .. } = &**target {
                    let ptr_reg = self.compile_expr(expr);
                    let val_reg = self.compile_expr(value);
                    self.current_chunk.instructions.push(Opcode::DerefAssign(ptr_reg, val_reg));
                    val_reg
                } else {
                    unimplemented!("Can only assign to identifiers, array indices, or dereferenced references");
                }
            }
            Expr::Block(statements, _) => {
                let saved_locals = self.locals.clone();
                let mut ret_reg = None;
                for (i, stmt) in statements.iter().enumerate() {
                    let is_last = i == statements.len() - 1;
                    match stmt {
                        Stmt::Expr(expr) if is_last => {
                            ret_reg = Some(self.compile_expr(expr));
                        }
                        _ => {
                            self.compile_stmt(stmt);
                        }
                    }
                }
                self.locals = saved_locals;
                if let Some(reg) = ret_reg {
                    reg
                } else {
                    let idx = self.current_chunk.add_constant(ConstValue::Number(0.0));
                    let reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(reg, idx));
                    reg
                }
            }
            Expr::Error(_) => { 0 },
            Expr::TupleInit { elements, .. } => {
                let mut val_regs = Vec::new();
                for el in elements {
                    val_regs.push(self.compile_expr(el));
                }
                let start_reg = self.alloc_reg();
                for (i, reg) in val_regs.iter().enumerate() {
                    if i > 0 { self.alloc_reg(); }
                    self.current_chunk.instructions.push(Opcode::Move(start_reg + i, *reg));
                }
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::MakeStruct(dest, val_regs.len(), start_reg));
                dest
            }
            Expr::TupleIndex { object, index, .. } => {
                let obj_reg = self.compile_expr(object);
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::FieldAccess(dest, obj_reg, *index));
                dest
            }
            Expr::Closure { params, body, .. } => {
                let mut bound: std::collections::HashSet<String> =
                    params.iter().map(|(n, _)| n.clone()).collect();
                let mut captures = Vec::new();
                Self::collect_captures_expr(body, &mut bound, &self.locals, &mut captures);

                let closure_id = self.async_counter;
                self.async_counter += 1;
                let fn_name = format!("__closure_{}", closure_id);

                let saved_chunk = std::mem::take(&mut self.current_chunk);
                let saved_next_reg = self.next_reg;
                let saved_locals = self.locals.clone();
                let saved_loops = std::mem::take(&mut self.loop_contexts);

                self.current_chunk = Chunk::default();
                self.next_reg = 0;
                self.locals.clear();

                let env_reg = self.alloc_reg();
                for (param_name, _) in params {
                    let r = self.alloc_reg();
                    self.locals.insert(param_name.clone(), r);
                }
                for (cap_idx, cap_name) in captures.iter().enumerate() {
                    let cap_reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadCapture(cap_reg, env_reg, cap_idx));
                    self.locals.insert(cap_name.clone(), cap_reg);
                }

                let body_reg = self.compile_expr(body);
                self.current_chunk.instructions.push(Opcode::Return(body_reg));
                let closure_chunk = std::mem::take(&mut self.current_chunk);
                self.program_ir.functions.insert(
                    fn_name.clone(),
                    (closure_chunk, false, 1 + params.len()),
                );

                self.current_chunk = saved_chunk;
                self.next_reg = saved_next_reg;
                self.locals = saved_locals;
                self.loop_contexts = saved_loops;

                let cap_start = self.alloc_reg();
                for (i, cap_name) in captures.iter().enumerate() {
                    if i > 0 { self.alloc_reg(); }
                    let src_reg = *self.locals.get(cap_name).unwrap();
                    self.current_chunk.instructions.push(Opcode::Move(cap_start + i, src_reg));
                }
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::MakeClosure(
                    dest,
                    fn_name,
                    cap_start,
                    captures.len(),
                ));
                dest
            }
            Expr::UnsafeBlock { statements, .. } => {
                let saved_locals = self.locals.clone();
                let mut ret_reg = None;
                for (i, stmt) in statements.iter().enumerate() {
                    let is_last = i == statements.len() - 1;
                    match stmt {
                        Stmt::Expr(expr) if is_last => {
                            ret_reg = Some(self.compile_expr(expr));
                        }
                        _ => {
                            self.compile_stmt(stmt);
                        }
                    }
                }
                self.locals = saved_locals;
                if let Some(reg) = ret_reg {
                    reg
                } else {
                    let idx = self.current_chunk.add_constant(ConstValue::Number(0.0));
                    let reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(reg, idx));
                    reg
                }
            }
            Expr::Group(expr, _) => {
                self.compile_expr(expr)
            }
            Expr::Range { .. } => {
                unimplemented!("Range expressions are currently only supported as iterables in for loops");
            }
            Expr::Borrow { expr, .. } => {
                let src_reg = self.compile_expr(expr);
                let dest_reg = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::Borrow(dest_reg, src_reg));
                dest_reg
            }
            Expr::Dereference { expr, .. } => {
                let src_reg = self.compile_expr(expr);
                let dest_reg = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::Dereference(dest_reg, src_reg));
                dest_reg
            }
            Expr::AsyncBlock { statements, .. } => {
                let id = self.async_counter;
                self.async_counter += 1;
                let synthetic_name = format!("__async_block_{}", id);
                let saved_chunk = std::mem::take(&mut self.current_chunk);
                let saved_next_reg = self.next_reg;
                let saved_locals = std::mem::take(&mut self.locals);

                self.next_reg = 0;
                let mut last_ret = None;
                for (i, stmt) in statements.iter().enumerate() {
                    let is_last = i == statements.len() - 1;
                    if let meridian_ast::Stmt::Expr(e) = stmt {
                        if is_last {
                            last_ret = Some(self.compile_expr(e));
                            continue;
                        }
                    }
                    self.compile_stmt(stmt);
                }
                let ret_reg = last_ret.unwrap_or_else(|| {
                    let idx = self.current_chunk.add_constant(ConstValue::Int(0));
                    let reg = self.alloc_reg();
                    self.current_chunk.instructions.push(Opcode::LoadConst(reg, idx));
                    reg
                });
                
                self.current_chunk.instructions.push(Opcode::Return(ret_reg));
                let compiled_fn = std::mem::take(&mut self.current_chunk);
                
                // insert it as an async function
                self.program_ir.functions.insert(synthetic_name.clone(), (compiled_fn, true, 0));

                self.current_chunk = saved_chunk;
                self.next_reg = saved_next_reg;
                self.locals = saved_locals;

                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::AsyncCall(dest, synthetic_name, 0, 0));
                dest
            }
            Expr::Await { expr, .. } => {
                let src_future = self.compile_expr(expr);
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::Await(dest, src_future));
                dest
            }
            Expr::Spawn { expr, .. } => {
                let inner = self.compile_expr(expr);
                let dest = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::Spawn(dest, inner));
                dest
            }
            Expr::Try(expr, _) => {
                let inner_reg = self.compile_expr(expr);
                let dest_reg = self.alloc_reg();
                self.current_chunk.instructions.push(Opcode::TryUnwrap(dest_reg, inner_reg));
                dest_reg
            }
            Expr::Cast { expr, target_type, .. } => {
                let inner_reg = self.compile_expr(expr);
                let src_ty = self.type_map.get(&expr.span()).cloned();
                if src_ty.as_ref() == Some(target_type) {
                    return inner_reg;
                }
                let dest_reg = self.alloc_reg();
                match target_type {
                    Type::Int => {
                        let from_float = src_ty == Some(Type::Number);
                        self.current_chunk.instructions.push(Opcode::CastInt(dest_reg, inner_reg, from_float));
                    }
                    Type::Number => self.current_chunk.instructions.push(Opcode::CastNumber(dest_reg, inner_reg)),
                    _ => self.current_chunk.instructions.push(Opcode::Move(dest_reg, inner_reg)),
                }
                dest_reg
            }
            Expr::MacroCall { macro_name, arguments, .. } => {
                if let Some((params, body)) = self.program_ir.macros.get(macro_name).cloned() {
                    let mut args_map = std::collections::HashMap::new();
                    for (param, arg) in params.iter().zip(arguments.iter()) {
                        args_map.insert(param.name.clone(), arg.clone());
                    }
                    let expanded = body.substitute(&args_map);
                    self.compile_expr(&expanded)
                } else {
                    panic!("Macro not found during IR compilation");
                }
            }
        }
    }

    fn collect_captures_stmt(
        stmt: &Stmt,
        bound: &mut std::collections::HashSet<String>,
        outer_locals: &HashMap<String, Register>,
        out: &mut Vec<String>,
    ) {
        match stmt {
            Stmt::Let { name, initializer, .. } => {
                Self::collect_captures_expr(initializer, bound, outer_locals, out);
                bound.insert(name.clone());
            }
            Stmt::LetTuple { names, initializer, .. } => {
                Self::collect_captures_expr(initializer, bound, outer_locals, out);
                for n in names {
                    bound.insert(n.clone());
                }
            }
            Stmt::Return(Some(e), _) | Stmt::Print(e, _) | Stmt::Expr(e) => {
                Self::collect_captures_expr(e, bound, outer_locals, out);
            }
            Stmt::While { condition, body, .. } => {
                Self::collect_captures_expr(condition, bound, outer_locals, out);
                Self::collect_captures_expr(body, bound, outer_locals, out);
            }
            Stmt::For { iterator, iterable, body, .. } => {
                Self::collect_captures_expr(iterable, bound, outer_locals, out);
                let mut inner_bound = bound.clone();
                inner_bound.insert(iterator.clone());
                Self::collect_captures_expr(body, &mut inner_bound, outer_locals, out);
            }
            _ => {}
        }
    }

    fn collect_captures_expr(
        expr: &Expr,
        bound: &mut std::collections::HashSet<String>,
        outer_locals: &HashMap<String, Register>,
        out: &mut Vec<String>,
    ) {
        match expr {
            Expr::Identifier(name, _) => {
                if !bound.contains(name)
                    && outer_locals.contains_key(name)
                    && !out.contains(name)
                {
                    out.push(name.clone());
                }
            }
            Expr::Binary { left, right, .. }
            | Expr::Assign { target: left, value: right, .. }
            | Expr::Index { object: left, index: right, .. }
            | Expr::Range { start: left, end: right, .. } => {
                Self::collect_captures_expr(left, bound, outer_locals, out);
                Self::collect_captures_expr(right, bound, outer_locals, out);
            }
            Expr::Unary { operand, .. }
            | Expr::Group(operand, _)
            | Expr::Try(operand, _)
            | Expr::Cast { expr: operand, .. }
            | Expr::Borrow { expr: operand, .. }
            | Expr::Dereference { expr: operand, .. }
            | Expr::Await { expr: operand, .. }
            | Expr::Spawn { expr: operand, .. }
            | Expr::FieldAccess { object: operand, .. }
            | Expr::TupleIndex { object: operand, .. } => {
                Self::collect_captures_expr(operand, bound, outer_locals, out);
            }
            Expr::FieldAssign { object, value, .. } => {
                Self::collect_captures_expr(object, bound, outer_locals, out);
                Self::collect_captures_expr(value, bound, outer_locals, out);
            }
            Expr::If { condition, then_branch, else_branch, .. } => {
                Self::collect_captures_expr(condition, bound, outer_locals, out);
                Self::collect_captures_expr(then_branch, bound, outer_locals, out);
                if let Some(eb) = else_branch {
                    Self::collect_captures_expr(eb, bound, outer_locals, out);
                }
            }
            Expr::Call { callee, arguments, .. } => {
                Self::collect_captures_expr(callee, bound, outer_locals, out);
                for arg in arguments {
                    Self::collect_captures_expr(arg, bound, outer_locals, out);
                }
            }
            Expr::MethodCall { object, arguments, .. } => {
                Self::collect_captures_expr(object, bound, outer_locals, out);
                for arg in arguments {
                    Self::collect_captures_expr(arg, bound, outer_locals, out);
                }
            }
            Expr::ArrayInit { elements, .. }
            | Expr::TupleInit { elements, .. }
            | Expr::EnumInit { values: elements, .. } => {
                for el in elements {
                    Self::collect_captures_expr(el, bound, outer_locals, out);
                }
            }
            Expr::StructInit { fields, .. } => {
                for (_, val) in fields {
                    Self::collect_captures_expr(val, bound, outer_locals, out);
                }
            }
            Expr::Match { value, arms, .. } => {
                Self::collect_captures_expr(value, bound, outer_locals, out);
                for (pat, arm_expr) in arms {
                    let mut arm_bound = bound.clone();
                    match pat {
                        meridian_ast::Pattern::Identifier(n, _) => {
                            arm_bound.insert(n.clone());
                        }
                        meridian_ast::Pattern::EnumVariant { binding_names, .. } => {
                            for b in binding_names {
                                arm_bound.insert(b.clone());
                            }
                        }
                        _ => {}
                    }
                    Self::collect_captures_expr(arm_expr, &mut arm_bound, outer_locals, out);
                }
            }
            Expr::Block(stmts, _)
            | Expr::AsyncBlock { statements: stmts, .. }
            | Expr::UnsafeBlock { statements: stmts, .. } => {
                let mut block_bound = bound.clone();
                for s in stmts {
                    Self::collect_captures_stmt(s, &mut block_bound, outer_locals, out);
                }
            }
            Expr::Closure { params, body, .. } => {
                let mut inner_bound = bound.clone();
                for (p, _) in params {
                    inner_bound.insert(p.clone());
                }
                Self::collect_captures_expr(body, &mut inner_bound, outer_locals, out);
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
    use meridian_semantic::SemanticAnalyzer;

    fn compile_src(src: &str) -> ProgramIR {
        let mut parser = Parser::new(Lexer::new(src));
        let mut program = parser.parse_program();
        assert!(parser.diagnostics.is_empty(), "Parser errors: {:?}", parser.diagnostics);
        let mut analyzer = SemanticAnalyzer::new();
        analyzer.analyze_program(&program);
        assert!(analyzer.diagnostics.is_empty(), "Semantic errors: {:?}", analyzer.diagnostics);
        program.statements.extend(analyzer.get_monomorphized_statements());
        let struct_layouts = analyzer.get_struct_layouts();
        let enum_layouts = analyzer.get_enum_layouts();
        let compiler = Compiler::new(
            analyzer.type_map,
            analyzer.resolved_names,
            analyzer.auto_borrows,
            struct_layouts,
            enum_layouts,
        );
        compiler.compile(&program)
    }

    #[test]
    fn test_let_does_not_alias_register() {
        let ir = compile_src(
            r#"
            let x = 5;
            let mut y = x;
            y = 10;
            "#,
        );
        let moves = ir
            .main_chunk
            .instructions
            .iter()
            .filter(|op| matches!(op, Opcode::Move(_, _)))
            .count();
        assert!(moves >= 2, "Expected Move for let bindings to avoid register aliasing");
    }

    #[test]
    fn test_float_comparison_sets_is_float_true() {
        let ir = compile_src(
            r#"
            let b = 1.5 < 2.5;
            "#,
        );
        assert!(ir
            .main_chunk
            .instructions
            .iter()
            .any(|op| matches!(op, Opcode::Lt(_, _, _, true))));
    }

    #[test]
    fn test_for_continue_jumps_to_increment_not_start() {
        let ir = compile_src(
            r#"
            for i in 0.0..3.0 {
                if i == 1.0 {
                    continue;
                }
            }
            "#,
        );
        let lt_idx = ir
            .main_chunk
            .instructions
            .iter()
            .position(|op| matches!(op, Opcode::Lt(_, _, _, true)))
            .expect("Expected float Lt");
        let add_idx = ir
            .main_chunk
            .instructions
            .iter()
            .position(|op| matches!(op, Opcode::Add(_, _, _, true)))
            .expect("Expected float Add increment");
        let continue_jumps_after_lt = ir.main_chunk.instructions.iter().any(|op| match op {
            Opcode::Jump(target) => *target > lt_idx && *target <= add_idx,
            _ => false,
        });
        assert!(continue_jumps_after_lt, "continue must jump to increment, not loop condition");
    }

    #[test]
    fn test_match_supports_bool_string_and_identifier_patterns() {
        let ir = compile_src(
            r#"
            let a = match true {
                true => { 1 }
                false => { 0 }
            };
            let b = match "hi" {
                "hi" => { 10 }
                other => { 20 }
            };
            "#,
        );
        assert!(!ir.main_chunk.instructions.is_empty());
    }
}
