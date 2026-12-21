use meridian_ir::{Chunk, ConstValue, Opcode, PrintType, ProgramIR};
use std::collections::{BTreeSet, HashMap};

const WASM_MAGIC_VERSION: [u8; 8] = [0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
const TYPE_I32: u8 = 0x7F;
const TYPE_I64: u8 = 0x7E;
const TYPE_F64: u8 = 0x7C;

fn write_uleb128(buf: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn write_sleb128(buf: &mut Vec<u8>, mut val: i64) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if done {
            buf.push(byte);
            break;
        } else {
            buf.push(byte | 0x80);
        }
    }
}

fn write_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    write_uleb128(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

fn write_name(buf: &mut Vec<u8>, s: &str) {
    write_uleb128(buf, s.len() as u64);
    buf.extend_from_slice(s.as_bytes());
}

fn max_register_in_chunk(chunk: &Chunk, min_regs: usize) -> usize {
    let mut max_r = min_regs;
    for op in &chunk.instructions {
        let m = match op {
            Opcode::LoadConst(d, _)
            | Opcode::Return(d)
            | Opcode::Print(d, _)
            | Opcode::JumpIfFalse(d, _) => *d + 1,
            Opcode::Move(d, s)
            | Opcode::Neg(d, s, _)
            | Opcode::Not(d, s)
            | Opcode::CastInt(d, s, _)
            | Opcode::CastNumber(d, s) => (*d).max(*s) + 1,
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
            | Opcode::Ge(d, l, r, _) => (*d).max(*l).max(*r) + 1,
            Opcode::Call(d, _, start, count) => (*d).max(start + count) + 1,
            Opcode::MakeArray(d, start, count)
            | Opcode::MakeStruct(d, count, start) => (*d).max(start + count) + 1,
            Opcode::MakeEnum(d, _, start, count) => (*d).max(start + count) + 1,
            Opcode::ArrayIndex(d, a, i) | Opcode::ArrayAssign(d, a, i) => (*d).max(*a).max(*i) + 1,
            Opcode::FieldAccess(d, o, _) | Opcode::FieldAssign(d, _, o) => (*d).max(*o) + 1,
            Opcode::CheckEnum(d, o, _) => (*d).max(*o) + 1,
            Opcode::ExtractEnum(d, o, count) => (d + count).max(*o + 1),
            Opcode::DerefAssign(p, v) => (*p).max(*v) + 1,
            Opcode::MakeClosure(d, _, s, count) => (*d).max(s + count) + 1,
            Opcode::CallClosure(d, c, s, count) => (*d).max(*c).max(s + count) + 1,
            Opcode::LoadCapture(d, e, _) => (*d).max(*e) + 1,
            _ => 0,
        };
        if m > max_r {
            max_r = m;
        }
    }
    max_r
}

pub struct WasmCompiler {
    data_buf: Vec<u8>,
    string_offsets: HashMap<String, i32>,
}

impl Default for WasmCompiler {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmCompiler {
    pub fn new() -> Self {
        Self {
            data_buf: vec![0u8; 16], // reserve 0..16 so 0 is never a valid string pointer
            string_offsets: HashMap::new(),
        }
    }

    fn intern_string(&mut self, s: &str) -> i32 {
        if let Some(&off) = self.string_offsets.get(s) {
            return off;
        }
        let off = self.data_buf.len() as i32;
        self.data_buf.extend_from_slice(s.as_bytes());
        self.data_buf.push(0);
        self.string_offsets.insert(s.to_string(), off);
        off
    }

    pub fn compile_to_wasm(&mut self, program_ir: &ProgramIR) -> Result<Vec<u8>, String> {
        // Pre-intern all string constants
        for c in &program_ir.main_chunk.constants {
            if let ConstValue::String(s) = c {
                self.intern_string(s);
            }
        }
        for (chunk, _, _) in program_ir.functions.values() {
            for c in &chunk.constants {
                if let ConstValue::String(s) = c {
                    self.intern_string(s);
                }
            }
        }

        // Import indices:
        // 0: env.print_i64(i64) -> ()
        // 1: env.print_f64(f64) -> ()
        // 2: env.print_str(i32) -> ()
        // 3: env.print_bool(i64) -> ()
        let num_imports = 4u32;

        // Collect user functions deterministically
        let mut user_funcs: Vec<(String, Chunk, usize)> = program_ir
            .functions
            .iter()
            .map(|(name, (chunk, _, argc))| (name.clone(), chunk.clone(), *argc))
            .collect();
        user_funcs.sort_by(|a, b| a.0.cmp(&b.0));

        let mut func_indices: HashMap<String, u32> = HashMap::new();
        for (i, (name, _, _)) in user_funcs.iter().enumerate() {
            func_indices.insert(name.clone(), num_imports + i as u32);
        }
        let main_func_idx = num_imports + user_funcs.len() as u32;
        let str_concat_func_idx = main_func_idx + 1;
        func_indices.insert("string_concat".to_string(), str_concat_func_idx);

        // Type section:
        // 0: (i64) -> ()
        // 1: (f64) -> ()
        // 2: (i32) -> ()
        // 3: () -> i64 (meridian_main)
        // 4..11: (i64 * (1 + arity)) -> i64 for CallClosure indirect calls (arity 0..=7)
        // 12..: per-user-function (i64 * argc) -> i64
        let mut type_sec = Vec::new();
        let mut type_entries: Vec<(Vec<u8>, Vec<u8>)> = vec![
            (vec![TYPE_I64], vec![]),
            (vec![TYPE_F64], vec![]),
            (vec![TYPE_I32], vec![]),
            (vec![], vec![TYPE_I64]),
        ];
        for n_params in 1..=8usize {
            type_entries.push((vec![TYPE_I64; n_params], vec![TYPE_I64]));
        }
        // string_concat helper has signature (i64, i64) -> i64 = type index 5 (4 + 1)
        let str_concat_type_idx = 5u32;
        let mut user_type_indices = Vec::with_capacity(user_funcs.len());
        for (_, _, argc) in &user_funcs {
            let idx = type_entries.len() as u32;
            type_entries.push((vec![TYPE_I64; *argc], vec![TYPE_I64]));
            user_type_indices.push(idx);
        }
        write_uleb128(&mut type_sec, type_entries.len() as u64);
        for (params, results) in &type_entries {
            type_sec.push(0x60);
            write_uleb128(&mut type_sec, params.len() as u64);
            type_sec.extend_from_slice(params);
            write_uleb128(&mut type_sec, results.len() as u64);
            type_sec.extend_from_slice(results);
        }

        // Import section
        let mut import_sec = Vec::new();
        write_uleb128(&mut import_sec, 4);
        for (name, type_idx) in [
            ("print_i64", 0u32),
            ("print_f64", 1u32),
            ("print_str", 2u32),
            ("print_bool", 0u32),
        ] {
            write_name(&mut import_sec, "env");
            write_name(&mut import_sec, name);
            import_sec.push(0x00); // func import
            write_uleb128(&mut import_sec, type_idx as u64);
        }

        // Function section
        let mut func_sec = Vec::new();
        write_uleb128(&mut func_sec, (user_funcs.len() + 2) as u64);
        for &t_idx in &user_type_indices {
            write_uleb128(&mut func_sec, t_idx as u64);
        }
        write_uleb128(&mut func_sec, 3); // meridian_main: () -> i64
        write_uleb128(&mut func_sec, str_concat_type_idx as u64); // __meridian_str_concat: (i64, i64) -> i64

        // Table section (funcref table for MakeClosure / CallClosure)
        let table_len = user_funcs.len().max(1) as u64;
        let mut table_sec = Vec::new();
        write_uleb128(&mut table_sec, 1);
        table_sec.push(0x70); // funcref
        table_sec.push(0x00); // min only
        write_uleb128(&mut table_sec, table_len);

        // Element section populating table slots 0..user_funcs.len()
        let mut elem_sec = Vec::new();
        if !user_funcs.is_empty() {
            write_uleb128(&mut elem_sec, 1);
            elem_sec.push(0x00); // active segment, table 0
            elem_sec.push(0x41); // i32.const 0
            write_sleb128(&mut elem_sec, 0);
            elem_sec.push(0x0B); // end
            write_uleb128(&mut elem_sec, user_funcs.len() as u64);
            for i in 0..user_funcs.len() {
                write_uleb128(&mut elem_sec, (num_imports + i as u32) as u64);
            }
        } else {
            write_uleb128(&mut elem_sec, 0);
        }

        // Memory section (4 pages min = 256 KB for bump-allocated arrays/structs/enums)
        let mut mem_sec = Vec::new();
        write_uleb128(&mut mem_sec, 1);
        mem_sec.push(0x00);
        write_uleb128(&mut mem_sec, 4);

        // Global section: global 0 = mutable i32 bump allocator (__heap_ptr)
        let heap_start = ((self.data_buf.len() + 7) & !7) as i64;
        let mut global_sec = Vec::new();
        write_uleb128(&mut global_sec, 1);
        global_sec.push(TYPE_I32);
        global_sec.push(0x01); // mutable
        global_sec.push(0x41); // i32.const
        write_sleb128(&mut global_sec, heap_start);
        global_sec.push(0x0B); // end

        // Export section
        let mut export_sec = Vec::new();
        let mut exports: Vec<(&str, u8, u32)> = vec![
            ("memory", 0x02, 0),
            ("meridian_main", 0x00, main_func_idx),
        ];
        if let Some(&idx) = func_indices.get("main") {
            exports.push(("main", 0x00, idx));
        }
        write_uleb128(&mut export_sec, exports.len() as u64);
        for (name, kind, idx) in exports {
            write_name(&mut export_sec, name);
            export_sec.push(kind);
            write_uleb128(&mut export_sec, idx as u64);
        }

        // Code section
        let mut code_sec = Vec::new();
        write_uleb128(&mut code_sec, (user_funcs.len() + 2) as u64);
        for (_, chunk, argc) in &user_funcs {
            let body = self.compile_chunk(chunk, *argc, &func_indices)?;
            write_uleb128(&mut code_sec, body.len() as u64);
            code_sec.extend_from_slice(&body);
        }
        let main_body = self.compile_chunk(&program_ir.main_chunk, 0, &func_indices)?;
        write_uleb128(&mut code_sec, main_body.len() as u64);
        code_sec.extend_from_slice(&main_body);
        let str_concat_body = build_wasm_string_concat_helper();
        write_uleb128(&mut code_sec, str_concat_body.len() as u64);
        code_sec.extend_from_slice(&str_concat_body);

        // Data section
        let mut data_sec = Vec::new();
        write_uleb128(&mut data_sec, 1);
        data_sec.push(0x00); // active segment, mem 0
        data_sec.push(0x41); // i32.const 0
        write_sleb128(&mut data_sec, 0);
        data_sec.push(0x0B); // end
        write_uleb128(&mut data_sec, self.data_buf.len() as u64);
        data_sec.extend_from_slice(&self.data_buf);

        let mut out = Vec::from(WASM_MAGIC_VERSION);
        write_section(&mut out, 1, &type_sec);
        write_section(&mut out, 2, &import_sec);
        write_section(&mut out, 3, &func_sec);
        write_section(&mut out, 4, &table_sec);
        write_section(&mut out, 5, &mem_sec);
        write_section(&mut out, 6, &global_sec);
        write_section(&mut out, 7, &export_sec);
        if !user_funcs.is_empty() {
            write_section(&mut out, 9, &elem_sec);
        }
        write_section(&mut out, 10, &code_sec);
        write_section(&mut out, 11, &data_sec);
        Ok(out)
    }

    fn compile_chunk(
        &self,
        chunk: &Chunk,
        argc: usize,
        func_indices: &HashMap<String, u32>,
    ) -> Result<Vec<u8>, String> {
        let total_regs = max_register_in_chunk(chunk, argc.max(1));
        let extra_i64_locals = total_regs.saturating_sub(argc);
        let pc_local = total_regs as u32;

        let mut body = Vec::new();
        // Local declarations: [extra i64 regs, 1 i32 $pc]
        let mut local_groups = Vec::new();
        if extra_i64_locals > 0 {
            local_groups.push((extra_i64_locals as u32, TYPE_I64));
        }
        local_groups.push((1u32, TYPE_I32));
        write_uleb128(&mut body, local_groups.len() as u64);
        for (count, ty) in local_groups {
            write_uleb128(&mut body, count as u64);
            body.push(ty);
        }

        let n = chunk.instructions.len();
        if n == 0 {
            body.push(0x42);
            write_sleb128(&mut body, 0);
            body.push(0x0F);
            body.push(0x0B);
            return Ok(body);
        }

        let mut boundaries = BTreeSet::new();
        boundaries.insert(0);
        for (i, op) in chunk.instructions.iter().enumerate() {
            match op {
                Opcode::Jump(t) | Opcode::JumpIfFalse(_, t) => {
                    boundaries.insert(*t);
                    if i + 1 < n {
                        boundaries.insert(i + 1);
                    }
                }
                Opcode::Return(_) if i + 1 < n => {
                    boundaries.insert(i + 1);
                }
                _ => {}
            }
        }
        let block_starts: Vec<usize> = boundaries.into_iter().filter(|&x| x < n).collect();
        let num_blocks = block_starts.len();
        let mut start_to_block = HashMap::new();
        for (b_idx, &ip) in block_starts.iter().enumerate() {
            start_to_block.insert(ip, b_idx);
        }

        // $pc = 0
        body.push(0x41);
        write_sleb128(&mut body, 0);
        body.push(0x21);
        write_uleb128(&mut body, pc_local as u64);

        // loop $dispatch (void = 0x40)
        body.push(0x03);
        body.push(0x40);

        // block $exit + nested block $b_{num_blocks-1} .. block $b_0
        for _ in 0..=num_blocks {
            body.push(0x02);
            body.push(0x40);
        }
        body.push(0x20); // local.get $pc
        write_uleb128(&mut body, pc_local as u64);
        body.push(0x0E); // br_table
        write_uleb128(&mut body, num_blocks as u64);
        for b_idx in 0..num_blocks {
            write_uleb128(&mut body, b_idx as u64);
        }
        write_uleb128(&mut body, num_blocks as u64); // default -> $exit
        body.push(0x0B); // end $b_0

        for b_idx in 0..num_blocks {
            let start_ip = block_starts[b_idx];
            let end_ip = block_starts.get(b_idx + 1).copied().unwrap_or(n);
            let dispatch_depth = (num_blocks - b_idx) as u32;
            let exit_depth = (num_blocks - b_idx - 1) as u32;
            let mut terminated = false;

            for ip in start_ip..end_ip {
                let op = &chunk.instructions[ip];
                match op {
                    Opcode::Jump(target) => {
                        let next_b = start_to_block.get(target).copied().unwrap_or(num_blocks);
                        body.push(0x41);
                        write_sleb128(&mut body, next_b as i64);
                        body.push(0x21);
                        write_uleb128(&mut body, pc_local as u64);
                        body.push(0x0C);
                        write_uleb128(&mut body, dispatch_depth as u64);
                        terminated = true;
                        break;
                    }
                    Opcode::JumpIfFalse(cond_reg, target) => {
                        let next_b = start_to_block.get(target).copied().unwrap_or(num_blocks);
                        // In Meridian IR, booleans/conditions are stored as f64 bitpatterns or 0/1 i64.
                        // Check both: (val & 0x7FFFFFFFFFFFFFFF) == 0 covers 0, +0.0, and -0.0!
                        body.push(0x20);
                        write_uleb128(&mut body, *cond_reg as u64);
                        body.push(0x42);
                        write_sleb128(&mut body, i64::MAX);
                        body.push(0x83); // i64.and
                        body.push(0x50); // i64.eqz
                        body.push(0x04); // if
                        body.push(0x40);
                        body.push(0x41);
                        write_sleb128(&mut body, next_b as i64);
                        body.push(0x21);
                        write_uleb128(&mut body, pc_local as u64);
                        body.push(0x0C);
                        write_uleb128(&mut body, (dispatch_depth + 1) as u64);
                        body.push(0x0B); // end if
                    }
                    Opcode::Return(src) => {
                        body.push(0x20);
                        write_uleb128(&mut body, *src as u64);
                        body.push(0x0F); // return
                        terminated = true;
                        break;
                    }
                    _ => self.emit_linear_op(&mut body, op, chunk, func_indices)?,
                }
            }

            if !terminated {
                if b_idx + 1 < num_blocks {
                    body.push(0x41);
                    write_sleb128(&mut body, (b_idx + 1) as i64);
                    body.push(0x21);
                    write_uleb128(&mut body, pc_local as u64);
                    body.push(0x0C);
                    write_uleb128(&mut body, dispatch_depth as u64);
                } else {
                    body.push(0x0C);
                    write_uleb128(&mut body, exit_depth as u64);
                }
            }
            body.push(0x0B); // end block
        }

        body.push(0x0B); // end loop $dispatch

        // Default return 0
        body.push(0x42);
        write_sleb128(&mut body, 0);
        body.push(0x0B); // end function
        Ok(body)
    }

    fn emit_linear_op(
        &self,
        body: &mut Vec<u8>,
        op: &Opcode,
        chunk: &Chunk,
        func_indices: &HashMap<String, u32>,
    ) -> Result<(), String> {
        match op {
            Opcode::LoadConst(dest, idx) => {
                match &chunk.constants[*idx] {
                    ConstValue::Int(v) => {
                        body.push(0x42);
                        write_sleb128(body, *v);
                    }
                    ConstValue::Number(f) => {
                        body.push(0x44);
                        body.extend_from_slice(&f.to_le_bytes());
                        body.push(0xBD); // i64.reinterpret_f64
                    }
                    ConstValue::Bool(b) => {
                        body.push(0x44);
                        body.extend_from_slice(&(if *b { 1.0f64 } else { 0.0f64 }).to_le_bytes());
                        body.push(0xBD);
                    }
                    ConstValue::String(s) => {
                        let off = self.string_offsets.get(s).copied().unwrap_or(0);
                        body.push(0x42);
                        write_sleb128(body, off as i64);
                    }
                }
                body.push(0x21);
                write_uleb128(body, *dest as u64);
            }
            Opcode::Move(dest, src) => {
                body.push(0x20);
                write_uleb128(body, *src as u64);
                body.push(0x21);
                write_uleb128(body, *dest as u64);
            }
            Opcode::Add(d, l, r, is_f)
            | Opcode::Sub(d, l, r, is_f)
            | Opcode::Mul(d, l, r, is_f)
            | Opcode::Div(d, l, r, is_f) => {
                body.push(0x20);
                write_uleb128(body, *l as u64);
                if *is_f {
                    body.push(0xBF);
                }
                body.push(0x20);
                write_uleb128(body, *r as u64);
                if *is_f {
                    body.push(0xBF);
                }
                let opcode_byte = match (op, *is_f) {
                    (Opcode::Add(..), false) => 0x7C,
                    (Opcode::Sub(..), false) => 0x7D,
                    (Opcode::Mul(..), false) => 0x7E,
                    (Opcode::Div(..), false) => 0x7F,
                    (Opcode::Add(..), true) => 0xA0,
                    (Opcode::Sub(..), true) => 0xA1,
                    (Opcode::Mul(..), true) => 0xA2,
                    (Opcode::Div(..), true) => 0xA3,
                    _ => unreachable!(),
                };
                body.push(opcode_byte);
                if *is_f {
                    body.push(0xBD);
                }
                body.push(0x21);
                write_uleb128(body, *d as u64);
            }
            Opcode::Mod(d, l, r, is_f) => {
                if *is_f {
                    // f64 modulo: l - trunc(l / r) * r
                    body.push(0x20);
                    write_uleb128(body, *l as u64);
                    body.push(0xBF);
                    body.push(0x20);
                    write_uleb128(body, *l as u64);
                    body.push(0xBF);
                    body.push(0x20);
                    write_uleb128(body, *r as u64);
                    body.push(0xBF);
                    body.push(0xA3); // f64.div
                    body.push(0x9E); // f64.trunc
                    body.push(0x20);
                    write_uleb128(body, *r as u64);
                    body.push(0xBF);
                    body.push(0xA2); // f64.mul
                    body.push(0xA1); // f64.sub
                    body.push(0xBD); // i64.reinterpret_f64
                } else {
                    body.push(0x20);
                    write_uleb128(body, *l as u64);
                    body.push(0x20);
                    write_uleb128(body, *r as u64);
                    body.push(0x81); // i64.rem_s
                }
                body.push(0x21);
                write_uleb128(body, *d as u64);
            }
            Opcode::Eq(d, l, r, is_f)
            | Opcode::Ne(d, l, r, is_f)
            | Opcode::Lt(d, l, r, is_f)
            | Opcode::Le(d, l, r, is_f)
            | Opcode::Gt(d, l, r, is_f)
            | Opcode::Ge(d, l, r, is_f) => {
                body.push(0x20);
                write_uleb128(body, *l as u64);
                if *is_f {
                    body.push(0xBF);
                }
                body.push(0x20);
                write_uleb128(body, *r as u64);
                if *is_f {
                    body.push(0xBF);
                }
                let cmp_byte = match (op, *is_f) {
                    (Opcode::Eq(..), false) => 0x51,
                    (Opcode::Ne(..), false) => 0x52,
                    (Opcode::Lt(..), false) => 0x53,
                    (Opcode::Gt(..), false) => 0x55,
                    (Opcode::Le(..), false) => 0x57,
                    (Opcode::Ge(..), false) => 0x59,
                    (Opcode::Eq(..), true) => 0x61,
                    (Opcode::Ne(..), true) => 0x62,
                    (Opcode::Lt(..), true) => 0x63,
                    (Opcode::Gt(..), true) => 0x64,
                    (Opcode::Le(..), true) => 0x65,
                    (Opcode::Ge(..), true) => 0x66,
                    _ => unreachable!(),
                };
                body.push(cmp_byte); // pushes i32 (0 or 1)
                // Convert i32 to f64 bitpattern (0.0 or 1.0) matching Meridian's JumpIfFalse convention
                body.push(0xB7); // f64.convert_i32_s
                body.push(0xBD); // i64.reinterpret_f64
                body.push(0x21);
                write_uleb128(body, *d as u64);
            }
            Opcode::Neg(d, s, is_f) => {
                if *is_f {
                    body.push(0x20);
                    write_uleb128(body, *s as u64);
                    body.push(0xBF);
                    body.push(0x9A); // f64.neg
                    body.push(0xBD);
                } else {
                    body.push(0x42);
                    write_sleb128(body, 0);
                    body.push(0x20);
                    write_uleb128(body, *s as u64);
                    body.push(0x7D); // i64.sub
                }
                body.push(0x21);
                write_uleb128(body, *d as u64);
            }
            Opcode::Not(d, s) => {
                body.push(0x20);
                write_uleb128(body, *s as u64);
                body.push(0xBF); // f64.reinterpret_i64
                body.push(0x44); // f64.const 0.0
                body.extend_from_slice(&0.0_f64.to_le_bytes());
                body.push(0x61); // f64.eq -> i32 (1 if 0.0 else 0)
                body.push(0xB7); // f64.convert_i32_s
                body.push(0xBD); // i64.reinterpret_f64
                body.push(0x21);
                write_uleb128(body, *d as u64);
            }
            Opcode::CastInt(d, s, from_float) => {
                body.push(0x20);
                write_uleb128(body, *s as u64);
                if *from_float {
                    body.push(0xBF);
                    body.push(0xB0); // i64.trunc_f64_s
                }
                body.push(0x21);
                write_uleb128(body, *d as u64);
            }
            Opcode::CastNumber(d, s) => {
                body.push(0x20);
                write_uleb128(body, *s as u64);
                body.push(0xB9); // f64.convert_i64_s
                body.push(0xBD);
                body.push(0x21);
                write_uleb128(body, *d as u64);
            }
            Opcode::Print(src, pty) => {
                body.push(0x20);
                write_uleb128(body, *src as u64);
                match pty {
                    PrintType::Int | PrintType::Option | PrintType::Result => {
                        body.push(0x10);
                        write_uleb128(body, 0); // print_i64
                    }
                    PrintType::Float => {
                        body.push(0xBF); // f64.reinterpret_i64
                        body.push(0x10);
                        write_uleb128(body, 1); // print_f64
                    }
                    PrintType::String => {
                        body.push(0xA7); // i32.wrap_i64
                        body.push(0x10);
                        write_uleb128(body, 2); // print_str
                    }
                    PrintType::Bool => {
                        body.push(0x10);
                        write_uleb128(body, 3); // print_bool
                    }
                }
            }
            Opcode::Call(dest, name, arg_start, arg_count) => {
                if name == "len" && *arg_count == 1 {
                    // Read array header length: i64.load offset=0 (i32.wrap_i64(arr))
                    body.push(0x20);
                    write_uleb128(body, *arg_start as u64);
                    body.push(0xA7); // i32.wrap_i64
                    body.push(0x29); // i64.load
                    body.push(0x03); // align 8
                    write_uleb128(body, 0);
                    body.push(0x21);
                    write_uleb128(body, *dest as u64);
                } else if let Some(&f_idx) = func_indices.get(name) {
                    for j in 0..*arg_count {
                        body.push(0x20);
                        write_uleb128(body, (arg_start + j) as u64);
                    }
                    body.push(0x10);
                    write_uleb128(body, f_idx as u64);
                    body.push(0x21);
                    write_uleb128(body, *dest as u64);
                } else {
                    return Err(format!("Unsupported call '{}' for wasm32 target", name));
                }
            }
            Opcode::MakeArray(dest, first_elem, count) => {
                let bytes = ((1 + *count) * 8) as i64;
                // dest = __heap_ptr; __heap_ptr += bytes
                body.push(0x23); // global.get 0
                write_uleb128(body, 0);
                body.push(0xAD); // i64.extend_i32_u
                body.push(0x21); // local.set dest
                write_uleb128(body, *dest as u64);
                body.push(0x23); // global.get 0
                write_uleb128(body, 0);
                body.push(0x41); // i32.const bytes
                write_sleb128(body, bytes);
                body.push(0x6A); // i32.add
                body.push(0x24); // global.set 0
                write_uleb128(body, 0);
                // Store length at offset 0
                body.push(0x20);
                write_uleb128(body, *dest as u64);
                body.push(0xA7);
                body.push(0x42); // i64.const count
                write_sleb128(body, *count as i64);
                body.push(0x37); // i64.store
                body.push(0x03);
                write_uleb128(body, 0);
                for i in 0..*count {
                    body.push(0x20);
                    write_uleb128(body, *dest as u64);
                    body.push(0xA7);
                    body.push(0x20);
                    write_uleb128(body, (first_elem + i) as u64);
                    body.push(0x37); // i64.store
                    body.push(0x03);
                    write_uleb128(body, ((i + 1) * 8) as u64);
                }
            }
            Opcode::ArrayIndex(dest, arr, idx) => {
                // i64.load(i32.wrap_i64(arr) + 8 + i32.wrap_i64(idx) * 8)
                body.push(0x20);
                write_uleb128(body, *arr as u64);
                body.push(0xA7);
                body.push(0x20);
                write_uleb128(body, *idx as u64);
                body.push(0xA7);
                body.push(0x41);
                write_sleb128(body, 8);
                body.push(0x6C); // i32.mul
                body.push(0x6A); // i32.add
                body.push(0x29); // i64.load offset=8
                body.push(0x03);
                write_uleb128(body, 8);
                body.push(0x21);
                write_uleb128(body, *dest as u64);
            }
            Opcode::ArrayAssign(arr, idx, val) => {
                body.push(0x20);
                write_uleb128(body, *arr as u64);
                body.push(0xA7);
                body.push(0x20);
                write_uleb128(body, *idx as u64);
                body.push(0xA7);
                body.push(0x41);
                write_sleb128(body, 8);
                body.push(0x6C);
                body.push(0x6A);
                body.push(0x20);
                write_uleb128(body, *val as u64);
                body.push(0x37); // i64.store offset=8
                body.push(0x03);
                write_uleb128(body, 8);
            }
            Opcode::MakeStruct(dest, count, first_field) => {
                let bytes = ((*count).max(1) * 8) as i64;
                body.push(0x23);
                write_uleb128(body, 0);
                body.push(0xAD);
                body.push(0x21);
                write_uleb128(body, *dest as u64);
                body.push(0x23);
                write_uleb128(body, 0);
                body.push(0x41);
                write_sleb128(body, bytes);
                body.push(0x6A);
                body.push(0x24);
                write_uleb128(body, 0);
                for i in 0..*count {
                    body.push(0x20);
                    write_uleb128(body, *dest as u64);
                    body.push(0xA7);
                    body.push(0x20);
                    write_uleb128(body, (first_field + i) as u64);
                    body.push(0x37);
                    body.push(0x03);
                    write_uleb128(body, (i * 8) as u64);
                }
            }
            Opcode::FieldAccess(dest, obj, idx) => {
                body.push(0x20);
                write_uleb128(body, *obj as u64);
                body.push(0xA7);
                body.push(0x29);
                body.push(0x03);
                write_uleb128(body, (*idx * 8) as u64);
                body.push(0x21);
                write_uleb128(body, *dest as u64);
            }
            Opcode::FieldAssign(obj, idx, val) => {
                body.push(0x20);
                write_uleb128(body, *obj as u64);
                body.push(0xA7);
                body.push(0x20);
                write_uleb128(body, *val as u64);
                body.push(0x37);
                body.push(0x03);
                write_uleb128(body, (*idx * 8) as u64);
            }
            Opcode::MakeEnum(dest, tag, val_start, count) => {
                let bytes = ((1 + *count) * 8) as i64;
                body.push(0x23);
                write_uleb128(body, 0);
                body.push(0xAD);
                body.push(0x21);
                write_uleb128(body, *dest as u64);
                body.push(0x23);
                write_uleb128(body, 0);
                body.push(0x41);
                write_sleb128(body, bytes);
                body.push(0x6A);
                body.push(0x24);
                write_uleb128(body, 0);
                // Store tag at offset 0
                body.push(0x20);
                write_uleb128(body, *dest as u64);
                body.push(0xA7);
                body.push(0x42);
                write_sleb128(body, *tag as i64);
                body.push(0x37);
                body.push(0x03);
                write_uleb128(body, 0);
                for i in 0..*count {
                    body.push(0x20);
                    write_uleb128(body, *dest as u64);
                    body.push(0xA7);
                    body.push(0x20);
                    write_uleb128(body, (val_start + i) as u64);
                    body.push(0x37);
                    body.push(0x03);
                    write_uleb128(body, ((i + 1) * 8) as u64);
                }
            }
            Opcode::CheckEnum(dest, obj, tag) => {
                body.push(0x20);
                write_uleb128(body, *obj as u64);
                body.push(0xA7);
                body.push(0x29);
                body.push(0x03);
                write_uleb128(body, 0);
                body.push(0x42);
                write_sleb128(body, *tag as i64);
                body.push(0x51); // i64.eq -> i32
                body.push(0xAD); // i64.extend_i32_u
                body.push(0x21);
                write_uleb128(body, *dest as u64);
            }
            Opcode::ExtractEnum(dest, obj, count) => {
                for i in 0..*count {
                    body.push(0x20);
                    write_uleb128(body, *obj as u64);
                    body.push(0xA7);
                    body.push(0x29);
                    body.push(0x03);
                    write_uleb128(body, ((i + 1) * 8) as u64);
                    body.push(0x21);
                    write_uleb128(body, (dest + i) as u64);
                }
            }
            Opcode::MakeClosure(dest, fn_name, cap_start, cap_count) => {
                let f_idx = *func_indices
                    .get(fn_name)
                    .ok_or_else(|| format!("Closure target '{}' not found in wasm32", fn_name))?;
                let table_slot = (f_idx - 4) as i64; // num_imports == 4
                let bytes = ((1 + *cap_count) * 8) as i64;
                body.push(0x23); // global.get 0
                write_uleb128(body, 0);
                body.push(0xAD); // i64.extend_i32_u
                body.push(0x21); // local.set dest
                write_uleb128(body, *dest as u64);
                body.push(0x23);
                write_uleb128(body, 0);
                body.push(0x41);
                write_sleb128(body, bytes);
                body.push(0x6A);
                body.push(0x24);
                write_uleb128(body, 0);
                // Store table slot at offset 0
                body.push(0x20);
                write_uleb128(body, *dest as u64);
                body.push(0xA7);
                body.push(0x42);
                write_sleb128(body, table_slot);
                body.push(0x37);
                body.push(0x03);
                write_uleb128(body, 0);
                for i in 0..*cap_count {
                    body.push(0x20);
                    write_uleb128(body, *dest as u64);
                    body.push(0xA7);
                    body.push(0x20);
                    write_uleb128(body, (cap_start + i) as u64);
                    body.push(0x37);
                    body.push(0x03);
                    write_uleb128(body, ((i + 1) * 8) as u64);
                }
            }
            Opcode::LoadCapture(dest, env_reg, cap_idx) => {
                body.push(0x20);
                write_uleb128(body, *env_reg as u64);
                body.push(0xA7);
                body.push(0x29);
                body.push(0x03);
                write_uleb128(body, ((*cap_idx + 1) * 8) as u64);
                body.push(0x21);
                write_uleb128(body, *dest as u64);
            }
            Opcode::CallClosure(dest, closure_reg, arg_start, arg_count) => {
                let total_params = 1 + *arg_count;
                if total_params > 8 {
                    return Err("wasm32 CallClosure supports up to 7 arguments".to_string());
                }
                let type_idx = 4 + (total_params - 1) as u64;
                // Push env_ptr as first argument
                body.push(0x20);
                write_uleb128(body, *closure_reg as u64);
                for j in 0..*arg_count {
                    body.push(0x20);
                    write_uleb128(body, (arg_start + j) as u64);
                }
                // Push table slot index (i32)
                body.push(0x20);
                write_uleb128(body, *closure_reg as u64);
                body.push(0xA7);
                body.push(0x29);
                body.push(0x03);
                write_uleb128(body, 0);
                body.push(0xA7); // i32.wrap_i64
                body.push(0x11); // call_indirect
                write_uleb128(body, type_idx);
                write_uleb128(body, 0); // table 0
                body.push(0x21);
                write_uleb128(body, *dest as u64);
            }
            _ => {
                return Err(format!("Opcode {:?} is not yet supported on wasm32 target", op));
            }
        }
        Ok(())
    }
}

/// Builds a self-contained WASM function `(a: i64, b: i64) -> i64` that concatenates two
/// NUL-terminated strings in linear memory using bump allocator global 0 (`__heap_ptr`).
fn build_wasm_string_concat_helper() -> Vec<u8> {
    // Params: local 0 = a (i64), local 1 = b (i64)
    // Extra locals (all i32):
    //   2 = pa, 3 = pb, 4 = len_a, 5 = len_b, 6 = out, 7 = i
    let mut b = Vec::new();
    b.push(1); // 1 local decl group
    write_uleb128(&mut b, 6);
    b.push(TYPE_I32);

    // pa = i32.wrap_i64(a); pb = i32.wrap_i64(b)
    b.extend_from_slice(&[0x20, 0x00, 0xA7, 0x21, 0x02]);
    b.extend_from_slice(&[0x20, 0x01, 0xA7, 0x21, 0x03]);

    // len_a loop: while mem[pa + len_a] != 0 { len_a++ }
    b.extend_from_slice(&[0x02, 0x40, 0x03, 0x40]); // block, loop
    b.extend_from_slice(&[0x20, 0x02, 0x20, 0x04, 0x6A, 0x2D, 0x00, 0x00, 0x45, 0x0D, 0x01]); // if i32.load8_u == 0 br 1
    b.extend_from_slice(&[0x20, 0x04, 0x41, 0x01, 0x6A, 0x21, 0x04, 0x0C, 0x00]); // len_a++; br 0
    b.extend_from_slice(&[0x0B, 0x0B]); // end loop, end block

    // len_b loop: while mem[pb + len_b] != 0 { len_b++ }
    b.extend_from_slice(&[0x02, 0x40, 0x03, 0x40]);
    b.extend_from_slice(&[0x20, 0x03, 0x20, 0x05, 0x6A, 0x2D, 0x00, 0x00, 0x45, 0x0D, 0x01]);
    b.extend_from_slice(&[0x20, 0x05, 0x41, 0x01, 0x6A, 0x21, 0x05, 0x0C, 0x00]);
    b.extend_from_slice(&[0x0B, 0x0B]);

    // out = __heap_ptr; __heap_ptr += (len_a + len_b + 8) & !7
    b.extend_from_slice(&[0x23, 0x00, 0x21, 0x06]); // out = global.get 0
    b.extend_from_slice(&[0x23, 0x00, 0x20, 0x04, 0x20, 0x05, 0x6A, 0x41, 0x08, 0x6A, 0x41, 0x78, 0x71, 0x6A, 0x24, 0x00]);

    // Copy a[0..len_a] to out[0..len_a]
    b.extend_from_slice(&[0x41, 0x00, 0x21, 0x07]); // i = 0
    b.extend_from_slice(&[0x02, 0x40, 0x03, 0x40]);
    b.extend_from_slice(&[0x20, 0x07, 0x20, 0x04, 0x4F, 0x0D, 0x01]); // if i >= len_a br 1 (i32.ge_u)
    b.extend_from_slice(&[0x20, 0x06, 0x20, 0x07, 0x6A, 0x20, 0x02, 0x20, 0x07, 0x6A, 0x2D, 0x00, 0x00, 0x3A, 0x00, 0x00]); // mem[out+i]=mem[pa+i]
    b.extend_from_slice(&[0x20, 0x07, 0x41, 0x01, 0x6A, 0x21, 0x07, 0x0C, 0x00]);
    b.extend_from_slice(&[0x0B, 0x0B]);

    // Copy b[0..len_b] to out[len_a..len_a+len_b]
    b.extend_from_slice(&[0x41, 0x00, 0x21, 0x07]); // i = 0
    b.extend_from_slice(&[0x02, 0x40, 0x03, 0x40]);
    b.extend_from_slice(&[0x20, 0x07, 0x20, 0x05, 0x4F, 0x0D, 0x01]); // if i >= len_b br 1
    b.extend_from_slice(&[0x20, 0x06, 0x20, 0x04, 0x6A, 0x20, 0x07, 0x6A, 0x20, 0x03, 0x20, 0x07, 0x6A, 0x2D, 0x00, 0x00, 0x3A, 0x00, 0x00]);
    b.extend_from_slice(&[0x20, 0x07, 0x41, 0x01, 0x6A, 0x21, 0x07, 0x0C, 0x00]);
    b.extend_from_slice(&[0x0B, 0x0B]);

    // NUL-terminate at out + len_a + len_b
    b.extend_from_slice(&[0x20, 0x06, 0x20, 0x04, 0x6A, 0x20, 0x05, 0x6A, 0x41, 0x00, 0x3A, 0x00, 0x00]);
    // Return i64.extend_i32_u(out)
    b.extend_from_slice(&[0x20, 0x06, 0xAD, 0x0B]);
    b
}
