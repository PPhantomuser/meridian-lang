#![allow(unused)]
use cranelift_codegen::entity::EntityRef;
use cranelift_codegen::ir::{
    types, AbiParam, InstBuilder, MemFlags, StackSlotData, StackSlotKind,
};
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::settings;
use cranelift_codegen::settings::Configurable;
use cranelift_codegen::Context;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_object::{ObjectBuilder, ObjectModule};
use cranelift_module::{default_libcall_names, Linkage, Module, FuncId, DataId, DataDescription};
use meridian_ir::{Chunk, ConstValue, Opcode, ProgramIR, PrintType};
use std::collections::HashMap;

pub struct AOTCompiler {
    module: ObjectModule,
    ctx: Context,
    builder_context: FunctionBuilderContext,
    functions: HashMap<String, FuncId>,
    print_func_id: FuncId,
    print_i64_func_id: FuncId,
    print_bool_func_id: FuncId,
    print_str_func_id: FuncId,
    print_option_func_id: FuncId,
    print_result_func_id: FuncId,
    div_by_zero_func_id: FuncId,
    malloc_func_id: FuncId,
    release_func_id: FuncId,
    set_caps_func_id: FuncId,
    string_counter: usize,
    caps_mask: u64,
}

impl Default for AOTCompiler {
    fn default() -> Self {
        Self::new()
    }
}

impl AOTCompiler {
    pub fn new() -> Self {
        let mut flag_builder = settings::builder();
        flag_builder.set("is_pic", "true").unwrap();
        flag_builder.set("opt_level", "speed").unwrap();
        
        let isa_builder = cranelift_native::builder().unwrap();
        let isa = isa_builder.finish(settings::Flags::new(flag_builder)).unwrap();
        
        let builder = ObjectBuilder::new(
            isa,
            "meridian_binary",
            default_libcall_names(),
        ).unwrap();
        
        let mut module = ObjectModule::new(builder);
        
        // print_f64 returns nothing (void)
        let mut print_sig = module.make_signature();
        print_sig.params.push(AbiParam::new(types::F64));
        
        // For AOT, we expect print_f64 to be linked statically or dynamically.
        // It's usually imported from our C wrapper or standard library.
        let print_func_id = module
            .declare_function("print_f64", Linkage::Import, &print_sig)
            .unwrap();

        let mut print_i64_sig = module.make_signature();
        print_i64_sig.params.push(AbiParam::new(types::I64));
        let print_i64_func_id = module
            .declare_function("print_i64", Linkage::Import, &print_i64_sig)
            .unwrap();

        let mut print_bool_sig = module.make_signature();
        print_bool_sig.params.push(AbiParam::new(types::I64));
        let print_bool_func_id = module
            .declare_function("print_bool", Linkage::Import, &print_bool_sig)
            .unwrap();

        let mut malloc_sig = module.make_signature();
        malloc_sig.params.push(AbiParam::new(types::I64));
        malloc_sig.returns.push(AbiParam::new(types::I64));
        let malloc_func_id = module
            .declare_function("meridian_alloc", Linkage::Import, &malloc_sig)
            .unwrap();
        let mut release_sig = module.make_signature();
        release_sig.params.push(AbiParam::new(types::I64));
        let release_func_id = module
            .declare_function("meridian_release", Linkage::Import, &release_sig)
            .unwrap();
        let mut set_caps_sig = module.make_signature();
        set_caps_sig.params.push(AbiParam::new(types::I64));
        let set_caps_func_id = module
            .declare_function("meridian_set_caps", Linkage::Import, &set_caps_sig)
            .unwrap();
        let mut print_str_sig = module.make_signature();
        print_str_sig.params.push(AbiParam::new(types::I64)); // pointer to char
        let print_str_func_id = module
            .declare_function("print_str", Linkage::Import, &print_str_sig)
            .unwrap();
        let mut print_enum_sig = module.make_signature();
        print_enum_sig.params.push(AbiParam::new(types::I64));
        let print_option_func_id = module
            .declare_function("meridian_print_option", Linkage::Import, &print_enum_sig)
            .unwrap();
        let print_result_func_id = module
            .declare_function("meridian_print_result", Linkage::Import, &print_enum_sig)
            .unwrap();
        let div_zero_sig = module.make_signature();
        let div_by_zero_func_id = module
            .declare_function("meridian_div_by_zero", Linkage::Import, &div_zero_sig)
            .unwrap();

        let ctx = module.make_context();

        Self {
            module,
            ctx,
            builder_context: FunctionBuilderContext::new(),
            functions: HashMap::new(),
            print_func_id,
            print_i64_func_id,
            print_bool_func_id,
            print_str_func_id,
            print_option_func_id,
            print_result_func_id,
            div_by_zero_func_id,
            malloc_func_id,
            release_func_id,
            set_caps_func_id,
            string_counter: 0,
            caps_mask: 15,
        }
    }

    pub fn compile_to_object_with_caps(mut self, program_ir: &ProgramIR, caps_mask: u64) -> Result<Vec<u8>, String> {
        self.caps_mask = caps_mask;
        self.compile_to_object(program_ir)
    }

    pub fn compile_to_object(mut self, program_ir: &ProgramIR) -> Result<Vec<u8>, String> {
        for (name, (_chunk, _is_async, arg_count)) in &program_ir.functions {
            let mut sig = self.module.make_signature();
            for _ in 0..*arg_count {
                sig.params.push(AbiParam::new(types::I64));
            }
            sig.returns.push(AbiParam::new(types::I64));
            let export_name = if name == "main" { "meridian_user_main" } else { name.as_str() };
            let func_id = self.module.declare_function(export_name, Linkage::Export, &sig).unwrap();
            self.functions.insert(name.clone(), func_id);
        }

        for (name, arg_count) in &program_ir.extern_functions {
            let mut sig = self.module.make_signature();
            for _ in 0..*arg_count {
                sig.params.push(AbiParam::new(types::I64));
            }
            sig.returns.push(AbiParam::new(types::I64));
            let func_id = self.module.declare_function(name, Linkage::Import, &sig).unwrap();
            self.functions.insert(name.clone(), func_id);
        }

        let runtime_builtins: &[(&str, &str, usize)] = &[
            ("assert", "meridian_assert_i64", 1),
            ("assert_eq", "meridian_assert_eq_i64", 2),
            ("assert_eq_str", "meridian_assert_eq_str", 2),
            ("array_len", "meridian_array_len", 1),
            ("len", "meridian_array_len", 1),
            ("array_push", "meridian_array_push", 2),
            ("array_pop", "meridian_array_pop", 1),
            ("string_len", "meridian_string_len", 1),
            ("string_trim", "meridian_string_trim", 1),
            ("string_contains", "meridian_string_contains", 2),
            ("string_concat", "meridian_string_concat", 2),
            ("string_eq", "meridian_string_eq", 2),
            ("string_ne", "meridian_string_ne", 2),
            ("string_replace", "meridian_string_replace", 3),
            ("time_now_ms", "meridian_time_now_ms", 0),
            ("hashmap_new", "meridian_hashmap_new", 0),
            ("hashmap_insert_str", "meridian_hashmap_insert_str", 3),
            ("hashmap_insert_int", "meridian_hashmap_insert_int", 3),
            ("hashmap_get", "meridian_hashmap_get", 2),
            ("json_stringify", "meridian_json_stringify", 1),
            ("vecdeque_new", "meridian_vecdeque_new", 0),
            ("vecdeque_push_back", "meridian_vecdeque_push_back", 2),
        ];
        for &(mer_name, c_name, argc) in runtime_builtins {
            if !self.functions.contains_key(mer_name) {
                let mut sig = self.module.make_signature();
                for _ in 0..argc {
                    sig.params.push(AbiParam::new(types::I64));
                }
                sig.returns.push(AbiParam::new(types::I64));
                let func_id = self.module.declare_function(c_name, Linkage::Import, &sig).unwrap();
                self.functions.insert(mer_name.to_string(), func_id);
            }
        }
        let extra_ffi_builtins: &[(&str, &str, usize)] = &[
            ("vecdeque_pop_front", "meridian_vecdeque_pop_front", 1),
            ("dlopen", "meridian_dlopen", 1),
            ("dlsym", "meridian_dlsym", 3),
            ("dlcall", "meridian_dlcall", 2),
            ("int_to_string", "meridian_int_to_string", 1),
            ("number_to_string", "meridian_number_to_string", 1),
            ("bool_to_string", "meridian_bool_to_string", 1),
            ("string_to_string", "meridian_string_to_string", 1),
            ("sha256", "meridian_sha256", 1),
            ("hmac_sha256", "meridian_hmac_sha256", 2),
            ("uuid_v4", "meridian_uuid_v4", 0),
            ("http_get", "meridian_http_get", 1),
            ("http_post", "meridian_http_post", 3),
            ("sqlite_open", "meridian_sqlite_open", 1),
            ("sqlite_exec", "meridian_sqlite_exec", 2),
            ("sqlite_query", "meridian_sqlite_query", 2),
            ("spawn_thread", "meridian_spawn_thread", 1),
            ("thread_join", "meridian_thread_join", 1),
            ("channel_new", "meridian_channel_new", 0),
            ("send", "meridian_channel_send", 2),
            ("recv", "meridian_channel_recv", 1),
            ("py_eval", "meridian_py_eval", 1),
            ("py_call", "meridian_py_call", 3),
            ("regex_match", "meridian_regex_match", 2),
            ("regex_find", "meridian_regex_find", 2),
            ("regex_replace", "meridian_regex_replace", 3),
            ("time_format_iso", "meridian_time_format_iso", 2),
            ("time_parse_iso", "meridian_time_parse_iso", 1),
            ("time_add_days", "meridian_time_add_days", 2),
            ("time_diff_ms", "meridian_time_diff_ms", 2),
            ("math_sqrt", "meridian_math_sqrt", 1),
            ("math_pow", "meridian_math_pow", 2),
            ("math_floor", "meridian_math_floor", 1),
            ("math_ceil", "meridian_math_ceil", 1),
            ("hashset_new", "meridian_hashset_new", 0),
            ("hashset_insert", "meridian_hashset_insert", 2),
            ("hashset_contains", "meridian_hashset_contains", 2),
            ("string_split", "meridian_string_split", 2),
            ("string_substring", "meridian_string_substring", 3),
            ("json_parse", "meridian_json_parse", 1),
            ("read_file", "meridian_read_file", 1),
            ("file_write", "meridian_file_write", 2),
            ("file_append", "meridian_file_append", 2),
            ("file_delete", "meridian_file_delete", 1),
            ("file_exists", "meridian_file_exists", 1),
            ("read_dir", "meridian_read_dir", 1),
            ("env_var", "meridian_env_var", 1),
            ("env_args", "meridian_env_args", 0),
            ("sleep_ms", "meridian_sleep_ms", 1),
            ("process_output", "meridian_process_output", 2),
            ("tcp_bind", "meridian_tcp_bind", 1),
            ("tcp_accept", "meridian_tcp_accept", 1),
            ("tcp_read", "meridian_tcp_read", 1),
            ("tcp_write", "meridian_tcp_write", 2),
            ("weak_new", "meridian_weak_new", 1),
            ("weak_upgrade", "meridian_weak_upgrade", 1),
            ("weak_drop", "meridian_weak_drop", 1),
            ("arc_refcount", "meridian_arc_refcount", 1),
            ("http_serve_once", "meridian_http_serve_once", 3),
            ("ws_handshake", "meridian_ws_handshake", 1),
            ("redis_connect", "meridian_redis_connect", 1),
            ("redis_cmd", "meridian_redis_cmd", 2),
        ];
        for &(mer_name, c_name, argc) in extra_ffi_builtins {
            if !self.functions.contains_key(mer_name) {
                let mut sig = self.module.make_signature();
                for _ in 0..argc {
                    sig.params.push(AbiParam::new(types::I64));
                }
                sig.returns.push(AbiParam::new(types::I64));
                let func_id = self.module.declare_function(c_name, Linkage::Import, &sig).unwrap();
                self.functions.insert(mer_name.to_string(), func_id);
            }
        }

        for (name, (chunk, _is_async, arg_count)) in &program_ir.functions {
            let func_id = *self.functions.get(name).unwrap();
            self.compile_chunk(chunk, *arg_count, true)?;
            self.module.define_function(func_id, &mut self.ctx).unwrap();
            self.module.clear_context(&mut self.ctx);
        }

        let mut main_sig = self.module.make_signature();
        main_sig.returns.push(AbiParam::new(types::I32));
        let main_func_id = self.module.declare_function("meridian_main", Linkage::Export, &main_sig).unwrap();
        
        self.compile_chunk(&program_ir.main_chunk, 0, false)?;
        self.module.define_function(main_func_id, &mut self.ctx).unwrap();
        self.module.clear_context(&mut self.ctx);

        let product = self.module.finish();
        Ok(product.emit().unwrap())
    }

    #[allow(clippy::needless_range_loop)]
    fn compile_chunk(&mut self, chunk: &Chunk, arg_count: usize, has_return: bool) -> Result<(), String> {
        let mut builder = FunctionBuilder::new(&mut self.ctx.func, &mut self.builder_context);
        
        for _ in 0..arg_count {
            builder.func.signature.params.push(AbiParam::new(types::I64));
        }
        if has_return {
            builder.func.signature.returns.push(AbiParam::new(types::I64));
        } else {
            builder.func.signature.returns.push(AbiParam::new(types::I32));
        }

        let entry_block = builder.create_block();
        builder.append_block_params_for_function_params(entry_block);
        builder.switch_to_block(entry_block);
        builder.seal_block(entry_block);

        let num_slots = max_register_in_chunk(chunk).max(arg_count).max(100);
        let mut borrowed_regs = std::collections::HashSet::new();
        for inst in &chunk.instructions {
            if let Opcode::Borrow(_, src) = inst {
                borrowed_regs.insert(*src);
            }
        }
        let mut borrow_slots: HashMap<usize, cranelift_codegen::ir::StackSlot> = HashMap::new();
        // Sound linear-ownership analysis for non-escaping fresh string allocations.
        // Only registers proven to hold exclusively null or fresh meridian_alloc pointers
        // (never .rodata literals, never scalars, never escaping values) are auto-released.
        let fresh_alloc_fns: &[&str] = &[
            "string_concat",
            "string_trim",
            "string_replace",
            "string_substring",
            "int_to_string",
            "number_to_string",
            "bool_to_string",
            "string_to_string",
            "sha256",
            "hmac_sha256",
            "uuid_v4",
            "json_stringify",
            "regex_replace",
        ];
        let mut disqualified: std::collections::HashSet<usize> = (0..arg_count).collect();
        let mut candidate_owners: std::collections::HashSet<usize> = std::collections::HashSet::new();
        let mut move_edges: Vec<(usize, usize)> = Vec::new();
        for inst in &chunk.instructions {
            match inst {
                Opcode::Call(dest, name, arg_start, argc) => {
                    for a in 0..*argc {
                        disqualified.insert(arg_start + a);
                    }
                    if fresh_alloc_fns.contains(&name.as_str()) {
                        candidate_owners.insert(*dest);
                    } else {
                        disqualified.insert(*dest);
                    }
                }
                Opcode::Move(dst, src) => {
                    move_edges.push((*dst, *src));
                }
                Opcode::LoadConst(d, _)
                | Opcode::Add(d, _, _, _)
                | Opcode::Sub(d, _, _, _)
                | Opcode::Mul(d, _, _, _)
                | Opcode::Div(d, _, _, _)
                | Opcode::Mod(d, _, _, _)
                | Opcode::Eq(d, _, _, _)
                | Opcode::Ne(d, _, _, _)
                | Opcode::Lt(d, _, _, _)
                | Opcode::Le(d, _, _, _)
                | Opcode::Gt(d, _, _, _)
                | Opcode::Ge(d, _, _, _)
                | Opcode::Neg(d, _, _)
                | Opcode::Not(d, _)
                | Opcode::CastInt(d, _, _)
                | Opcode::CastNumber(d, _)
                | Opcode::CheckEnum(d, _, _) => {
                    disqualified.insert(*d);
                }
                Opcode::Print(_, _) | Opcode::Jump(_) | Opcode::JumpIfFalse(_, _) => {}
                Opcode::Return(r) => {
                    disqualified.insert(*r);
                }
                Opcode::Borrow(d, s) | Opcode::Dereference(d, s) | Opcode::DerefAssign(d, s) => {
                    disqualified.insert(*d);
                    disqualified.insert(*s);
                }
                Opcode::FieldAccess(d, o, _) | Opcode::FieldAssign(d, _, o) => {
                    disqualified.insert(*d);
                    disqualified.insert(*o);
                }
                Opcode::ArrayIndex(d, a, ix) | Opcode::ArrayAssign(d, a, ix) => {
                    disqualified.insert(*d);
                    disqualified.insert(*a);
                    disqualified.insert(*ix);
                }
                Opcode::MakeArray(d, s, c)
                | Opcode::MakeStruct(d, c, s)
                | Opcode::MakeEnum(d, _, s, c)
                | Opcode::MakeClosure(d, _, s, c) => {
                    disqualified.insert(*d);
                    for a in 0..*c {
                        disqualified.insert(s + a);
                    }
                }
                Opcode::ExtractEnum(d, o, c) => {
                    disqualified.insert(*o);
                    for a in 0..*c {
                        disqualified.insert(d + a);
                    }
                }
                Opcode::CallClosure(d, c_reg, s, c) => {
                    disqualified.insert(*d);
                    disqualified.insert(*c_reg);
                    for a in 0..*c {
                        disqualified.insert(s + a);
                    }
                }
                Opcode::LoadCapture(d, e, _) => {
                    disqualified.insert(*d);
                    disqualified.insert(*e);
                }
                Opcode::TryUnwrap(d, s) | Opcode::Await(d, s) | Opcode::Spawn(d, s) => {
                    disqualified.insert(*d);
                    disqualified.insert(*s);
                }
                Opcode::AsyncCall(d, _, s, c) => {
                    disqualified.insert(*d);
                    for a in 0..*c {
                        disqualified.insert(s + a);
                    }
                }
            }
        }
        // Fixed-point propagate: a Move(dst, src) preserves ownership only if both sides stay non-disqualified.
        let mut owned_regs: std::collections::HashSet<usize> = candidate_owners
            .into_iter()
            .filter(|r| !disqualified.contains(r))
            .collect();
        loop {
            let mut changed = false;
            for &(dst, src) in &move_edges {
                if owned_regs.contains(&dst) && !owned_regs.contains(&src) {
                    // dst can receive a non-owned value (e.g. .rodata literal or scalar), so disqualify dst
                    owned_regs.remove(&dst);
                    disqualified.insert(dst);
                    changed = true;
                } else if owned_regs.contains(&src) && disqualified.contains(&dst) {
                    // ownership escapes into a non-owned register, so disqualify src too
                    owned_regs.remove(&src);
                    disqualified.insert(src);
                    changed = true;
                } else if owned_regs.contains(&src) && !disqualified.contains(&dst) && !owned_regs.contains(&dst) {
                    owned_regs.insert(dst);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // Ensure a final pass disqualifies any dst that receives from a non-owned src
        loop {
            let mut changed = false;
            for &(dst, src) in &move_edges {
                if owned_regs.contains(&dst) && !owned_regs.contains(&src) {
                    owned_regs.remove(&dst);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let zero = builder.ins().f64const(0.0);
        let zero_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), zero);
        for r in 0..num_slots {
            if borrowed_regs.contains(&r) {
                let slot = builder.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8));
                builder.ins().stack_store(zero_i64, slot, 0);
                borrow_slots.insert(r, slot);
            } else {
                let var = Variable::new(r);
                builder.declare_var(var, types::I64);
                builder.def_var(var, zero_i64);
            }
        }

        for i in 0..arg_count {
            let val = builder.block_params(entry_block)[i];
            store_reg(&mut builder, &borrow_slots, i, val);
        }
        if !has_return {
            let local_set_caps = self.module.declare_func_in_func(self.set_caps_func_id, builder.func);
            let mask_val = builder.ins().iconst(types::I64, self.caps_mask as i64);
            builder.ins().call(local_set_caps, &[mask_val]);
        }

        let mut blocks = vec![entry_block];
        for _ in 1..chunk.instructions.len() {
            blocks.push(builder.create_block());
        }
        let end_block = builder.create_block();
        blocks.push(end_block);

        let mut current_block = entry_block;
        let mut block_terminated = false;

        for (i, inst) in chunk.instructions.iter().enumerate() {
            if i > 0 {
                if !block_terminated {
                    builder.ins().jump(blocks[i], &[]);
                }
                current_block = blocks[i];
                builder.switch_to_block(current_block);
                block_terminated = false;
            }

            match inst {
                Opcode::LoadConst(dest, const_idx) => {
                    let val_i64 = match &chunk.constants[*const_idx] {
                        ConstValue::Number(n) => {
                            let f = builder.ins().f64const(*n);
                            builder.ins().bitcast(types::I64, MemFlags::new(), f)
                        }
                        ConstValue::Int(n) => builder.ins().iconst(types::I64, *n),
                        ConstValue::Bool(b) => {
                            let f = builder.ins().f64const(if *b { 1.0 } else { 0.0 });
                            builder.ins().bitcast(types::I64, MemFlags::new(), f)
                        }
                        ConstValue::String(s) => {
                            let mut data_ctx = DataDescription::new();
                            let mut c_str = s.clone().into_bytes();
                            c_str.push(0); // null terminator
                            data_ctx.define(c_str.into_boxed_slice());
                            self.string_counter += 1;
                            let data_id = self.module.declare_data(
                                &format!("str_{}", self.string_counter),
                                Linkage::Local,
                                false,
                                false,
                            ).unwrap();
                            self.module.define_data(data_id, &data_ctx).unwrap();
                            let local_id = self.module.declare_data_in_func(data_id, builder.func);
                            builder.ins().symbol_value(types::I64, local_id)
                        }
                        _ => builder.ins().iconst(types::I64, 0),
                    };
                    store_reg(&mut builder, &borrow_slots, *dest, val_i64);
                }
                Opcode::Move(dest, src) => {
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *src);
                    if owned_regs.contains(dest) && owned_regs.contains(src) && dest != src {
                        let old_i64 = load_reg(&mut builder, &borrow_slots, *dest);
                        let local_rel = self.module.declare_func_in_func(self.release_func_id, builder.func);
                        builder.ins().call(local_rel, &[old_i64]);
                        store_reg(&mut builder, &borrow_slots, *dest, val_i64);
                        let z = builder.ins().iconst(types::I64, 0);
                        store_reg(&mut builder, &borrow_slots, *src, z);
                    } else {
                        store_reg(&mut builder, &borrow_slots, *dest, val_i64);
                    }
                }
                Opcode::MakeClosure(dest, fn_name, cap_start, cap_count) => {
                    let local_malloc = self.module.declare_func_in_func(self.malloc_func_id, builder.func);
                    let size_bytes = builder.ins().iconst(types::I64, ((1 + *cap_count) * 8) as i64);
                    let call_inst = builder.ins().call(local_malloc, &[size_bytes]);
                    let env_ptr = builder.inst_results(call_inst)[0];

                    let func_id = *self.functions.get(fn_name).expect("Closure function not declared in AOT");
                    let local_func = self.module.declare_func_in_func(func_id, builder.func);
                    let fn_addr = builder.ins().func_addr(types::I64, local_func);
                    builder.ins().store(MemFlags::new(), fn_addr, env_ptr, 0);

                    for i in 0..*cap_count {
                        let cap_val = load_reg(&mut builder, &borrow_slots, *cap_start + i);
                        builder.ins().store(MemFlags::new(), cap_val, env_ptr, ((i + 1) * 8) as i32);
                    }
                    store_reg(&mut builder, &borrow_slots, *dest, env_ptr);
                }
                Opcode::LoadCapture(dest, env_reg, cap_idx) => {
                    let env_ptr = load_reg(&mut builder, &borrow_slots, *env_reg);
                    let val = builder.ins().load(types::I64, MemFlags::new(), env_ptr, ((*cap_idx + 1) * 8) as i32);
                    store_reg(&mut builder, &borrow_slots, *dest, val);
                }
                Opcode::CallClosure(dest, closure_reg, arg_start, arg_count) => {
                    let env_ptr = load_reg(&mut builder, &borrow_slots, *closure_reg);
                    let fn_ptr = builder.ins().load(types::I64, MemFlags::new(), env_ptr, 0);

                    let mut sig = self.module.make_signature();
                    for _ in 0..(1 + *arg_count) {
                        sig.params.push(AbiParam::new(types::I64));
                    }
                    sig.returns.push(AbiParam::new(types::I64));
                    let sig_ref = builder.import_signature(sig);

                    let mut call_args = Vec::with_capacity(1 + *arg_count);
                    call_args.push(env_ptr);
                    for i in 0..*arg_count {
                        call_args.push(load_reg(&mut builder, &borrow_slots, *arg_start + i));
                    }
                    let call_inst = builder.ins().call_indirect(sig_ref, fn_ptr, &call_args);
                    let ret_val = builder.inst_results(call_inst)[0];
                    store_reg(&mut builder, &borrow_slots, *dest, ret_val);
                }
                Opcode::Neg(dest, src, is_float) => {
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *src);
                    if *is_float {
                        let val = builder.ins().bitcast(types::F64, MemFlags::new(), val_i64);
                        let res = builder.ins().fneg(val);
                        let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), res);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let res_i64 = builder.ins().ineg(val_i64);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Not(dest, src) => {
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *src);
                    let val_f64 = builder.ins().bitcast(types::F64, MemFlags::new(), val_i64);
                    let zero = builder.ins().f64const(0.0);
                    let is_zero = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::Equal, val_f64, zero);
                    let one = builder.ins().f64const(1.0);
                    let res_f64 = builder.ins().select(is_zero, one, zero);
                    let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), res_f64);
                    store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                }
                Opcode::CastInt(dest, src, _from_float) => {
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *src);
                    let val_f64 = builder.ins().bitcast(types::F64, MemFlags::new(), val_i64);
                    let res_i64 = builder.ins().fcvt_to_sint(types::I64, val_f64);
                    store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                }
                Opcode::CastNumber(dest, src) => {
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *src);
                    let val_f64 = builder.ins().fcvt_from_sint(types::F64, val_i64);
                    let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), val_f64);
                    store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                }
                Opcode::Add(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let res = builder.ins().fadd(l, r);
                        let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), res);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let res_i64 = builder.ins().iadd(l_i64, r_i64);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Sub(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let res = builder.ins().fsub(l, r);
                        let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), res);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let res_i64 = builder.ins().isub(l_i64, r_i64);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Print(src, print_type) => {
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *src);
                    match print_type {
                        PrintType::Float => {
                            let val = builder.ins().bitcast(types::F64, MemFlags::new(), val_i64);
                            let local_print = self.module.declare_func_in_func(self.print_func_id, builder.func);
                            builder.ins().call(local_print, &[val]);
                        }
                        PrintType::Int => {
                            let local_print_i64 = self.module.declare_func_in_func(self.print_i64_func_id, builder.func);
                            builder.ins().call(local_print_i64, &[val_i64]);
                        }
                        PrintType::Bool => {
                            let local_print_bool = self.module.declare_func_in_func(self.print_bool_func_id, builder.func);
                            builder.ins().call(local_print_bool, &[val_i64]);
                        }
                        PrintType::String => {
                            let local_print_str = self.module.declare_func_in_func(self.print_str_func_id, builder.func);
                            builder.ins().call(local_print_str, &[val_i64]);
                        }
                        PrintType::Option => {
                            let local_print_opt = self.module.declare_func_in_func(self.print_option_func_id, builder.func);
                            builder.ins().call(local_print_opt, &[val_i64]);
                        }
                        PrintType::Result => {
                            let local_print_res = self.module.declare_func_in_func(self.print_result_func_id, builder.func);
                            builder.ins().call(local_print_res, &[val_i64]);
                        }
                    }
                }
                Opcode::JumpIfFalse(cond_reg, offset) => {
                    let cond_i64 = load_reg(&mut builder, &borrow_slots, *cond_reg);
                    let cond = builder.ins().bitcast(types::F64, MemFlags::new(), cond_i64);
                    let zero = builder.ins().f64const(0.0);
                    let cmp = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::Equal, cond, zero);
                    let next_block = blocks[i + 1];
                    let is_false = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::Equal, cond, zero);
                    builder.ins().brif(is_false, blocks[*offset], &[], next_block, &[]);
                    block_terminated = true;
                }
                Opcode::Jump(offset) => {
                    builder.ins().jump(blocks[*offset], &[]);
                    block_terminated = true;
                }
                Opcode::Call(dest, name, arg_start, arg_count) => {
                    if let Some(func_id) = self.functions.get(name) {
                        let mut call_args = Vec::new();
                        for a in 0..*arg_count {
                            let arg_i64 = load_reg(&mut builder, &borrow_slots, *arg_start + a);
                            call_args.push(arg_i64);
                        }
                        if owned_regs.contains(dest) {
                            let old_i64 = load_reg(&mut builder, &borrow_slots, *dest);
                            let local_rel = self.module.declare_func_in_func(self.release_func_id, builder.func);
                            builder.ins().call(local_rel, &[old_i64]);
                        }
                        let local_func = self.module.declare_func_in_func(*func_id, builder.func);
                        let call = builder.ins().call(local_func, &call_args);
                        let res = builder.inst_results(call)[0];
                        store_reg(&mut builder, &borrow_slots, *dest, res);
                    } else {
                        panic!("Function not found in AOT: {}", name);
                    }
                }
                Opcode::Return(reg) => {
                    let local_rel = if !owned_regs.is_empty() {
                        Some(self.module.declare_func_in_func(self.release_func_id, builder.func))
                    } else {
                        None
                    };
                    if let Some(rel_fn) = local_rel {
                        let mut sorted_owners: Vec<usize> = owned_regs.iter().copied().collect();
                        sorted_owners.sort();
                        for r in sorted_owners {
                            if !has_return || r != *reg {
                                let v = load_reg(&mut builder, &borrow_slots, r);
                                builder.ins().call(rel_fn, &[v]);
                            }
                        }
                    }
                    if has_return {
                        let val_i64 = load_reg(&mut builder, &borrow_slots, *reg);
                        builder.ins().return_(&[val_i64]);
                    } else {
                        let zero = builder.ins().iconst(types::I32, 0);
                        builder.ins().return_(&[zero]);
                    }
                    block_terminated = true;
                }
                Opcode::Borrow(dest, src) => {
                    let ptr = builder.ins().stack_addr(types::I64, borrow_slots[src], 0);
                    store_reg(&mut builder, &borrow_slots, *dest, ptr);
                }
                Opcode::Dereference(dest, src) => {
                    let ptr = load_reg(&mut builder, &borrow_slots, *src);
                    let val_i64 = builder.ins().load(types::I64, MemFlags::new(), ptr, 0);
                    store_reg(&mut builder, &borrow_slots, *dest, val_i64);
                }
                Opcode::DerefAssign(ptr_reg, val_reg) => {
                    let ptr = load_reg(&mut builder, &borrow_slots, *ptr_reg);
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *val_reg);
                    builder.ins().store(MemFlags::new(), val_i64, ptr, 0);
                }
                Opcode::Eq(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    let bool_val = if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let cmp = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::Equal, l, r);
                        builder.ins().uextend(types::I64, cmp)
                    } else {
                        let cmp = builder.ins().icmp(cranelift_codegen::ir::condcodes::IntCC::Equal, l_i64, r_i64);
                        builder.ins().uextend(types::I64, cmp)
                    };
                    let val_f64 = builder.ins().fcvt_from_uint(types::F64, bool_val);
                    let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), val_f64);
                    store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                }
                Opcode::Lt(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    let bool_val = if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let cmp = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::LessThan, l, r);
                        builder.ins().uextend(types::I64, cmp)
                    } else {
                        let cmp = builder.ins().icmp(cranelift_codegen::ir::condcodes::IntCC::SignedLessThan, l_i64, r_i64);
                        builder.ins().uextend(types::I64, cmp)
                    };
                    let val_f64 = builder.ins().fcvt_from_uint(types::F64, bool_val);
                    let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), val_f64);
                    store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                }
                Opcode::MakeStruct(dest, field_count, first_field_reg) => {
                    let local_malloc = self.module.declare_func_in_func(self.malloc_func_id, builder.func);
                    let size = builder.ins().iconst(types::I64, (*field_count * 8) as i64);
                    let call = builder.ins().call(local_malloc, &[size]);
                    let ptr = builder.inst_results(call)[0];
                    
                    for i in 0..*field_count {
                        let val_i64 = load_reg(&mut builder, &borrow_slots, *first_field_reg + i);
                        builder.ins().store(MemFlags::new(), val_i64, ptr, (i * 8) as i32);
                    }
                    store_reg(&mut builder, &borrow_slots, *dest, ptr);
                }
                Opcode::FieldAccess(dest, obj_reg, field_idx) => {
                    let ptr = load_reg(&mut builder, &borrow_slots, *obj_reg);
                    let val_i64 = builder.ins().load(types::I64, MemFlags::new(), ptr, (*field_idx * 8) as i32);
                    store_reg(&mut builder, &borrow_slots, *dest, val_i64);
                }
                Opcode::FieldAssign(obj_reg, field_idx, val_reg) => {
                    let ptr = load_reg(&mut builder, &borrow_slots, *obj_reg);
                    let val_i64 = load_reg(&mut builder, &borrow_slots, *val_reg);
                    builder.ins().store(MemFlags::new(), val_i64, ptr, (*field_idx * 8) as i32);
                }
                Opcode::Mul(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let res = builder.ins().fmul(l, r);
                        let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), res);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let res_i64 = builder.ins().imul(l_i64, r_i64);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Div(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let res = builder.ins().fdiv(l, r);
                        let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), res);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let trap_blk = builder.create_block();
                        let ok_blk = builder.create_block();
                        let zero = builder.ins().iconst(types::I64, 0);
                        let is_zero = builder.ins().icmp(IntCC::Equal, r_i64, zero);
                        builder.ins().brif(is_zero, trap_blk, &[], ok_blk, &[]);
                        builder.switch_to_block(trap_blk);
                        builder.seal_block(trap_blk);
                        let div_zero = self.module.declare_func_in_func(self.div_by_zero_func_id, builder.func);
                        builder.ins().call(div_zero, &[]);
                        builder.ins().jump(ok_blk, &[]);
                        builder.switch_to_block(ok_blk);
                        builder.seal_block(ok_blk);
                        let res_i64 = builder.ins().sdiv(l_i64, r_i64);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Mod(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let div = builder.ins().fdiv(l, r);
                        let tr = builder.ins().trunc(div);
                        let prod = builder.ins().fmul(tr, r);
                        let res = builder.ins().fsub(l, prod);
                        let res_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), res);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let trap_blk = builder.create_block();
                        let ok_blk = builder.create_block();
                        let zero = builder.ins().iconst(types::I64, 0);
                        let is_zero = builder.ins().icmp(IntCC::Equal, r_i64, zero);
                        builder.ins().brif(is_zero, trap_blk, &[], ok_blk, &[]);
                        builder.switch_to_block(trap_blk);
                        builder.seal_block(trap_blk);
                        let div_zero = self.module.declare_func_in_func(self.div_by_zero_func_id, builder.func);
                        builder.ins().call(div_zero, &[]);
                        builder.ins().jump(ok_blk, &[]);
                        builder.switch_to_block(ok_blk);
                        builder.seal_block(ok_blk);
                        let res_i64 = builder.ins().srem(l_i64, r_i64);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Ne(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let cmp = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::NotEqual, l, r);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let cmp = builder.ins().icmp(cranelift_codegen::ir::condcodes::IntCC::NotEqual, l_i64, r_i64);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Le(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let cmp = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::LessThanOrEqual, l, r);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let cmp = builder.ins().icmp(cranelift_codegen::ir::condcodes::IntCC::SignedLessThanOrEqual, l_i64, r_i64);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Gt(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let cmp = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::GreaterThan, l, r);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let cmp = builder.ins().icmp(cranelift_codegen::ir::condcodes::IntCC::SignedGreaterThan, l_i64, r_i64);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::Ge(dest, left, right, is_float) => {
                    let l_i64 = load_reg(&mut builder, &borrow_slots, *left);
                    let r_i64 = load_reg(&mut builder, &borrow_slots, *right);
                    if *is_float {
                        let l = builder.ins().bitcast(types::F64, MemFlags::new(), l_i64);
                        let r = builder.ins().bitcast(types::F64, MemFlags::new(), r_i64);
                        let cmp = builder.ins().fcmp(cranelift_codegen::ir::condcodes::FloatCC::GreaterThanOrEqual, l, r);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    } else {
                        let cmp = builder.ins().icmp(cranelift_codegen::ir::condcodes::IntCC::SignedGreaterThanOrEqual, l_i64, r_i64);
                        let res_i64 = builder.ins().uextend(types::I64, cmp);
                        store_reg(&mut builder, &borrow_slots, *dest, res_i64);
                    }
                }
                Opcode::MakeEnum(dest, variant_idx, start_reg, count) => {
                    let local_malloc = self.module.declare_func_in_func(self.malloc_func_id, builder.func);
                    let size = builder.ins().iconst(types::I64, ((*count + 1) * 8) as i64);
                    let call = builder.ins().call(local_malloc, &[size]);
                    let ptr = builder.inst_results(call)[0];
                    
                    let tag = builder.ins().iconst(types::I64, *variant_idx as i64);
                    builder.ins().store(MemFlags::new(), tag, ptr, 0);
                    
                    for i in 0..*count {
                        let val_i64 = load_reg(&mut builder, &borrow_slots, *start_reg + i);
                        builder.ins().store(MemFlags::new(), val_i64, ptr, ((i + 1) * 8) as i32);
                    }
                    store_reg(&mut builder, &borrow_slots, *dest, ptr);
                }
                Opcode::CheckEnum(dest, obj_reg, expected_variant) => {
                    let ptr = load_reg(&mut builder, &borrow_slots, *obj_reg);
                    let actual_variant = builder.ins().load(types::I64, MemFlags::new(), ptr, 0);
                    let expected_val = builder.ins().iconst(types::I64, *expected_variant as i64);
                    let cmp = builder.ins().icmp(IntCC::Equal, actual_variant, expected_val);
                    let cmp_i64 = builder.ins().uextend(types::I64, cmp);
                    store_reg(&mut builder, &borrow_slots, *dest, cmp_i64);
                }
                Opcode::ExtractEnum(dest_start, obj_reg, count) => {
                    let ptr = load_reg(&mut builder, &borrow_slots, *obj_reg);
                    for i in 0..*count {
                        let val = builder.ins().load(types::I64, MemFlags::new(), ptr, ((i + 1) * 8) as i32);
                        store_reg(&mut builder, &borrow_slots, *dest_start + i, val);
                    }
                }
                Opcode::MakeArray(dest, first_elem_reg, count) => {
                    let local_malloc = self.module.declare_func_in_func(self.malloc_func_id, builder.func);
                    
                    let data_size = builder.ins().iconst(types::I64, (*count as i64) * 8);
                    let data_call = builder.ins().call(local_malloc, &[data_size]);
                    let data_ptr = builder.inst_results(data_call)[0];
                    
                    for i in 0..*count {
                        let val = load_reg(&mut builder, &borrow_slots, *first_elem_reg + i);
                        builder.ins().store(MemFlags::new(), val, data_ptr, (i * 8) as i32);
                    }
                    
                    let struct_size = builder.ins().iconst(types::I64, 24);
                    let struct_call = builder.ins().call(local_malloc, &[struct_size]);
                    let struct_ptr = builder.inst_results(struct_call)[0];
                    
                    let len_val = builder.ins().iconst(types::I64, *count as i64);
                    builder.ins().store(MemFlags::new(), data_ptr, struct_ptr, 0);
                    builder.ins().store(MemFlags::new(), len_val, struct_ptr, 8);
                    builder.ins().store(MemFlags::new(), len_val, struct_ptr, 16);
                    
                    store_reg(&mut builder, &borrow_slots, *dest, struct_ptr);
                }
                Opcode::ArrayIndex(dest, array_reg, index_reg) => {
                    let struct_ptr = load_reg(&mut builder, &borrow_slots, *array_reg);
                    let data_ptr = builder.ins().load(types::I64, MemFlags::new(), struct_ptr, 0);
                    let index_i64 = load_reg(&mut builder, &borrow_slots, *index_reg);
                    
                    let eight = builder.ins().iconst(types::I64, 8);
                    let offset = builder.ins().imul(index_i64, eight);
                    let elem_addr = builder.ins().iadd(data_ptr, offset);
                    
                    let val = builder.ins().load(types::I64, MemFlags::new(), elem_addr, 0);
                    store_reg(&mut builder, &borrow_slots, *dest, val);
                }
                Opcode::ArrayAssign(array_reg, index_reg, value_reg) => {
                    let struct_ptr = load_reg(&mut builder, &borrow_slots, *array_reg);
                    let data_ptr = builder.ins().load(types::I64, MemFlags::new(), struct_ptr, 0);
                    
                    let index_i64 = load_reg(&mut builder, &borrow_slots, *index_reg);
                    
                    let val = load_reg(&mut builder, &borrow_slots, *value_reg);
                    
                    let eight = builder.ins().iconst(types::I64, 8);
                    let offset = builder.ins().imul(index_i64, eight);
                    let elem_addr = builder.ins().iadd(data_ptr, offset);
                    
                    builder.ins().store(MemFlags::new(), val, elem_addr, 0);
                }
                Opcode::TryUnwrap(dest, src) => {
                    let ptr = load_reg(&mut builder, &borrow_slots, *src);
                    let tag = builder.ins().load(types::I64, MemFlags::new(), ptr, 0);
                    let expected_ok = builder.ins().iconst(types::I64, 0);
                    let is_err = builder.ins().icmp(IntCC::NotEqual, tag, expected_ok);
                    
                    let err_block = builder.create_block();
                    let ok_block = builder.create_block();
                    let next_block = blocks[i + 1];
                    
                    builder.ins().brif(is_err, err_block, &[], ok_block, &[]);
                    
                    builder.switch_to_block(err_block);
                    builder.ins().return_(&[ptr]);
                    
                    builder.switch_to_block(ok_block);
                    let val = builder.ins().load(types::I64, MemFlags::new(), ptr, 8);
                    store_reg(&mut builder, &borrow_slots, *dest, val);
                    builder.ins().jump(next_block, &[]);
                    
                    block_terminated = true;
                }
                Opcode::AsyncCall(dest, name, arg_start, arg_count) => {
                    if let Some(func_id) = self.functions.get(name) {
                        let mut call_args = Vec::new();
                        for a in 0..*arg_count {
                            call_args.push(load_reg(&mut builder, &borrow_slots, *arg_start + a));
                        }
                        let local_func = self.module.declare_func_in_func(*func_id, builder.func);
                        let call = builder.ins().call(local_func, &call_args);
                        let res = builder.inst_results(call)[0];
                        store_reg(&mut builder, &borrow_slots, *dest, res);
                    } else {
                        return Err(format!("Async function not found in AOT: {}", name));
                    }
                }
                Opcode::Spawn(dest, expr_reg) | Opcode::Await(dest, expr_reg) => {
                    let val = load_reg(&mut builder, &borrow_slots, *expr_reg);
                    store_reg(&mut builder, &borrow_slots, *dest, val);
                }
                _ => {
                    return Err(format!("Unsupported opcode in AOT prototype: {:?}", inst));
                }
            }
        }
        
        if !block_terminated {
            if has_return {
                // Return unit/zero if missing
                let zero = builder.ins().f64const(0.0);
                let zero_i64 = builder.ins().bitcast(types::I64, MemFlags::new(), zero);
                builder.ins().return_(&[zero_i64]);
            } else {
                builder.ins().jump(end_block, &[]);
            }
        }
        
        builder.switch_to_block(end_block);
        if !has_return {
            if !owned_regs.is_empty() {
                let rel_fn = self.module.declare_func_in_func(self.release_func_id, builder.func);
                let mut sorted_owners: Vec<usize> = owned_regs.iter().copied().collect();
                sorted_owners.sort();
                for r in sorted_owners {
                    let v = load_reg(&mut builder, &borrow_slots, r);
                    builder.ins().call(rel_fn, &[v]);
                }
            }
            let zero = builder.ins().iconst(types::I32, 0);
            builder.ins().return_(&[zero]);
        }

        builder.seal_all_blocks();
        builder.finalize();
        Ok(())
    }
}

fn load_reg(
    builder: &mut FunctionBuilder,
    borrow_slots: &HashMap<usize, cranelift_codegen::ir::StackSlot>,
    reg: usize,
) -> cranelift_codegen::ir::Value {
    if let Some(&slot) = borrow_slots.get(&reg) {
        builder.ins().stack_load(types::I64, slot, 0)
    } else {
        builder.use_var(Variable::new(reg))
    }
}

fn store_reg(
    builder: &mut FunctionBuilder,
    borrow_slots: &HashMap<usize, cranelift_codegen::ir::StackSlot>,
    reg: usize,
    val: cranelift_codegen::ir::Value,
) {
    if let Some(&slot) = borrow_slots.get(&reg) {
        builder.ins().stack_store(val, slot, 0);
    } else {
        builder.def_var(Variable::new(reg), val);
    }
}

fn max_register_in_chunk(chunk: &Chunk) -> usize {
    let mut max_reg = 0usize;
    for op in &chunk.instructions {
        let candidate = match op {
            Opcode::LoadConst(d, _) | Opcode::Return(d) | Opcode::Print(d, _) => *d,
            Opcode::Move(d, s)
            | Opcode::Neg(d, s, _)
            | Opcode::Not(d, s)
            | Opcode::CastInt(d, s, _)
            | Opcode::CastNumber(d, s)
            | Opcode::Borrow(d, s)
            | Opcode::Dereference(d, s)
            | Opcode::DerefAssign(d, s)
            | Opcode::Await(d, s)
            | Opcode::Spawn(d, s)
            | Opcode::CheckEnum(d, s, _)
            | Opcode::TryUnwrap(d, s)
            | Opcode::FieldAccess(d, s, _)
            | Opcode::FieldAssign(d, _, s)
            | Opcode::LoadCapture(d, s, _) => (*d).max(*s),
            Opcode::MakeClosure(d, _, start, count) => (*d).max(start + count),
            Opcode::CallClosure(d, c, start, count) => (*d).max(*c).max(start + count),
            Opcode::Add(d, l, r, _)
            | Opcode::Sub(d, l, r, _)
            | Opcode::Mul(d, l, r, _)
            | Opcode::Div(d, l, r, _)
            | Opcode::Mod(d, l, r, _)
            | Opcode::Eq(d, l, r, _)
            | Opcode::Ne(d, l, r, _)
            | Opcode::Lt(d, l, r, _)
            | Opcode::Le(d, l, r, _)
            | Opcode::Gt(d, l, r, _)
            | Opcode::Ge(d, l, r, _)
            | Opcode::ArrayIndex(d, l, r)
            | Opcode::ArrayAssign(d, l, r) => (*d).max(*l).max(*r),
            Opcode::JumpIfFalse(c, _) => *c,
            Opcode::Jump(_) => 0,
            Opcode::Call(d, _, s, c) | Opcode::AsyncCall(d, _, s, c) => (*d).max(s + c),
            Opcode::MakeStruct(d, c, s) | Opcode::MakeArray(d, s, c) | Opcode::MakeEnum(d, _, s, c) => {
                (*d).max(s + c)
            }
            Opcode::ExtractEnum(ds, o, c) => (ds + c).max(*o),
        };
        max_reg = max_reg.max(candidate);
    }
    max_reg + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aot_compiles_arithmetic_and_over_100_registers() {
        let ir = ProgramIR {
            main_chunk: Chunk {
                constants: vec![ConstValue::Int(21), ConstValue::Int(2)],
                instructions: vec![
                    Opcode::LoadConst(120, 0),
                    Opcode::LoadConst(121, 1),
                    Opcode::Mul(122, 120, 121, false),
                    Opcode::Print(122, PrintType::Int),
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        let aot = AOTCompiler::new();
        let bytes = aot.compile_to_object(&ir).expect("AOT should compile >100 regs");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn test_aot_compiles_struct_array_and_enum() {
        let ir = ProgramIR {
            main_chunk: Chunk {
                constants: vec![ConstValue::Int(7)],
                instructions: vec![
                    Opcode::LoadConst(0, 0),
                    Opcode::MakeStruct(1, 1, 0),
                    Opcode::MakeArray(2, 0, 1),
                    Opcode::MakeEnum(3, 0, 0, 1),
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        let aot = AOTCompiler::new();
        let bytes = aot.compile_to_object(&ir).expect("AOT should compile composites");
        assert!(!bytes.is_empty());
    }
}
