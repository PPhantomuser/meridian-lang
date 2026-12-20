use meridian_ir::{Chunk, ConstValue, Opcode, ProgramIR, Register};
use std::collections::{HashMap, VecDeque, HashSet};

#[derive(Debug, Clone)]
pub enum Value {
    Number(f64),
    Int(i64),
    String(String),
    Bool(bool),
    Null,
    NativeFunction(usize),
    Reference(usize), // Index into the current task's registers
    Future(usize),    // TaskId
    NativeObject(String, std::sync::Arc<std::sync::Mutex<dyn std::any::Any + Send + Sync>>),
    Struct(String, std::sync::Arc<std::sync::Mutex<Vec<Value>>>),
    Array(std::sync::Arc<std::sync::Mutex<Vec<Value>>>),
    Enum(usize, Vec<Value>),
    Closure(String, std::sync::Arc<Vec<Value>>),
    Error(String),
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Number(n) => write!(f, "{}", n),
            Value::Int(n) => write!(f, "{}", n),
            Value::String(s) => write!(f, "{}", s),
            Value::Bool(b) => write!(f, "{}", b),
            Value::Null => write!(f, "null"),
            Value::NativeFunction(_) => write!(f, "<native fn>"),
            Value::Reference(ptr) => write!(f, "<reference to {}>", ptr),
            Value::Future(id) => write!(f, "<Future task_id={}>", id),
            Value::NativeObject(tag, _) => write!(f, "<NativeObject: {}>", tag),
            Value::Struct(name, fields_arc) => {
                let fields = fields_arc.lock().unwrap();
                write!(f, "{} {{ ", name)?;
                let mut first = true;
                for v in fields.iter() {
                    if !first {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", v)?;
                    first = false;
                }
                write!(f, " }}")
            }
            Value::Array(items_arc) => {
                let items = items_arc.lock().unwrap();
                write!(f, "[")?;
                let mut first = true;
                for item in items.iter() {
                    if !first {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", item)?;
                    first = false;
                }
                write!(f, "]")
            }
            Value::Enum(variant_idx, values) => {
                write!(f, "Enum(Variant {}) {{ ", variant_idx)?;
                let mut first = true;
                for v in values {
                    if !first {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", v)?;
                    first = false;
                }
                write!(f, " }}")
            }
            Value::Closure(name, _) => write!(f, "<closure {}>", name),
            Value::Error(msg) => write!(f, "<Error: {}>", msg),
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Null, Value::Null) => true,
            (Value::NativeFunction(a), Value::NativeFunction(b)) => a == b,
            (Value::Reference(a), Value::Reference(b)) => a == b,
            (Value::Future(a), Value::Future(b)) => a == b,
            (Value::NativeObject(tag_a, a), Value::NativeObject(tag_b, b)) => tag_a == tag_b && std::sync::Arc::ptr_eq(a, b),
            (Value::Struct(_, a), Value::Struct(_, b)) => std::sync::Arc::ptr_eq(a, b),
            (Value::Array(a), Value::Array(b)) => std::sync::Arc::ptr_eq(a, b),
            (Value::Enum(idx1, val1), Value::Enum(idx2, val2)) => idx1 == idx2 && val1 == val2,
            (Value::Closure(n1, c1), Value::Closure(n2, c2)) => n1 == n2 && std::sync::Arc::ptr_eq(c1, c2),
            (Value::Error(a), Value::Error(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepMode {
    Continue,
    StepIn,
    StepOver(usize),
    StepOut(usize),
}

#[derive(Debug, Clone)]
pub struct DebugState {
    pub breakpoints: HashSet<usize>,
    pub line_starts: Vec<usize>,
    pub step_mode: StepMode,
    pub last_paused_line: Option<usize>,
}

impl DebugState {
    pub fn compute_line_starts(src: &str) -> Vec<usize> {
        let mut starts = vec![0];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        starts
    }

    pub fn offset_to_line(&self, offset: usize) -> usize {
        if self.line_starts.is_empty() {
            return 0;
        }
        match self.line_starts.binary_search(&offset) {
            Ok(idx) => idx + 1,
            Err(idx) => idx,
        }
    }

    fn pause_reason(&self, line: usize, frame_depth: usize) -> Option<&'static str> {
        if line == 0 || self.last_paused_line == Some(line) {
            return None;
        }
        match self.step_mode {
            StepMode::Continue => {
                if self.breakpoints.contains(&line) {
                    Some("breakpoint")
                } else {
                    None
                }
            }
            StepMode::StepIn => Some("step"),
            StepMode::StepOver(target) if frame_depth <= target => Some("step"),
            StepMode::StepOut(target) if frame_depth < target => Some("step"),
            _ => {
                if self.breakpoints.contains(&line) {
                    Some("breakpoint")
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DebugStop {
    Paused { line: usize, reason: String },
    Completed,
}

#[derive(Debug, Clone)]
pub struct DebugFrameInfo {
    pub id: usize,
    pub name: String,
    pub line: usize,
    pub locals: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct RuntimeError {
    pub message: String,
    pub stack_trace: Vec<(String, usize)>,
}

#[derive(Clone)]
struct CallFrame {
    function_name: String,
    chunk: Chunk,
    ip: usize,
    base_register: usize,
    dest_register: Register,
}

#[derive(Clone)]
struct Task {
    id: usize,
    frames: Vec<CallFrame>,
    registers: Vec<Value>,
    result: Option<Value>,
    waiting_on: Option<(usize, usize)>,
}

pub struct VM {
    functions: HashMap<String, (Chunk, bool, usize)>,
    extern_functions: HashMap<String, usize>,
    #[allow(clippy::type_complexity)]
    native_functions: Vec<Box<dyn Fn(&[Value]) -> Value>>,
    global_env: HashMap<String, Value>,
    
    tasks: HashMap<usize, Task>,
    ready_queue: VecDeque<usize>,
    next_task_id: usize,
    channels: HashMap<i64, VecDeque<Value>>,
    next_channel_id: i64,
    
    pub coverage: HashMap<String, HashSet<usize>>,
}

impl Default for VM {
    fn default() -> Self {
        Self::new()
    }
}

impl VM {
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
            extern_functions: HashMap::new(),
            native_functions: Vec::new(),
            global_env: HashMap::new(),
            tasks: HashMap::new(),
            ready_queue: VecDeque::new(),
            next_task_id: 1,
            channels: HashMap::new(),
            next_channel_id: 1,
            coverage: HashMap::new(),
        }
    }

    #[allow(clippy::type_complexity)]
    pub fn register_native_function(&mut self, name: &str, func: Box<dyn Fn(&[Value]) -> Value>) {
        let idx = self.native_functions.len();
        self.native_functions.push(func);
        self.global_env.insert(name.to_string(), Value::NativeFunction(idx));
    }

    pub fn init_debug(&mut self, program_ir: &ProgramIR) {
        self.functions = program_ir.functions.clone();
        self.extern_functions = program_ir.extern_functions.clone();
        self.tasks.clear();
        self.ready_queue.clear();
        self.coverage.clear();
        self.next_task_id = 1;

        let main_task = Task {
            id: 0,
            frames: vec![CallFrame {
                function_name: "main".to_string(),
                chunk: program_ir.main_chunk.clone(),
                ip: 0,
                base_register: 0,
                dest_register: 0,
            }],
            registers: vec![Value::Null; 10000],
            result: None,
            waiting_on: None,
        };

        self.tasks.insert(0, main_task);
        self.ready_queue.push_back(0);
    }

    pub fn debug_frames(&self, dbg: &DebugState) -> Vec<DebugFrameInfo> {
        let task_id = match self.ready_queue.front().copied() {
            Some(id) => id,
            None => return Vec::new(),
        };
        let task = match self.tasks.get(&task_id) {
            Some(t) => t,
            None => return Vec::new(),
        };
        let mut out = Vec::new();
        for (idx, frame) in task.frames.iter().rev().enumerate() {
            let off = frame.chunk.byte_offsets.get(frame.ip).copied().unwrap_or(0);
            let line = dbg.offset_to_line(off);
            let mut locals = Vec::new();
            for (name, reg) in &frame.chunk.local_names {
                let abs_reg = frame.base_register + *reg;
                if let Some(val) = task.registers.get(abs_reg) {
                    if !matches!(val, Value::Null) {
                        locals.push((name.clone(), format!("{}", val)));
                    }
                }
            }
            out.push(DebugFrameInfo {
                id: idx + 1,
                name: frame.function_name.clone(),
                line,
                locals,
            });
        }
        out
    }

    pub fn debug_frame_depth(&self) -> usize {
        self.ready_queue
            .front()
            .and_then(|id| self.tasks.get(id))
            .map(|t| t.frames.len())
            .unwrap_or(0)
    }

    pub fn run(&mut self, program_ir: &ProgramIR) -> Result<(), RuntimeError> {
        self.init_debug(program_ir);
        self.execute()
    }

    fn spawn_task(&mut self, function_name: String, chunk: Chunk, args: &[Value]) -> usize {
        let id = self.next_task_id;
        self.next_task_id += 1;
        
        let mut registers = vec![Value::Null; 10000];
        for (i, arg) in args.iter().enumerate() {
            registers[i] = arg.clone();
        }
        
        let task = Task {
            id,
            frames: vec![CallFrame {
                function_name,
                chunk,
                ip: 0,
                base_register: 0,
                dest_register: 0,
            }],
            registers,
            result: None,
            waiting_on: None,
        };
        
        self.tasks.insert(id, task);
        self.ready_queue.push_back(id);
        id
    }

    fn generate_stack_trace(&self, task: &Task, frame: &CallFrame) -> Vec<(String, usize)> {
        let mut trace = Vec::new();
        trace.push((frame.function_name.clone(), frame.ip));
        for f in task.frames.iter().rev() {
            trace.push((f.function_name.clone(), f.ip));
        }
        trace
    }

    fn execute(&mut self) -> Result<(), RuntimeError> {
        self.execute_with_debug(None).map(|_| ())
    }

    pub fn execute_with_debug(&mut self, mut debug: Option<&mut DebugState>) -> Result<DebugStop, RuntimeError> {
        while let Some(task_id) = self.ready_queue.pop_front() {
            let mut task = match self.tasks.remove(&task_id) {
                Some(t) => t,
                None => continue,
            };
            
            if let Some((wait_id, dest_reg)) = task.waiting_on {
                if wait_id == task_id {
                    return Err(RuntimeError {
                        message: "Task cannot await itself".to_string(),
                        stack_trace: vec![],
                    });
                }
                let wait_res = match self.tasks.get(&wait_id) {
                    Some(wait_task) => wait_task.result.clone(),
                    None => {
                        return Err(RuntimeError {
                            message: format!("Awaited task {} not found", wait_id),
                            stack_trace: vec![],
                        });
                    }
                };
                if let Some(res) = wait_res {
                    task.registers[dest_reg] = res;
                    task.waiting_on = None;
                } else {
                    self.tasks.insert(task_id, task);
                    self.ready_queue.push_back(task_id);
                    continue;
                }
            }

            let mut yielded = false;

            while let Some(mut frame) = task.frames.pop() {
                let mut try_return_val = None;
                while frame.ip < frame.chunk.instructions.len() {
                    if let Some(dbg) = debug.as_deref_mut() {
                        let off = frame.chunk.byte_offsets.get(frame.ip).copied().unwrap_or(0);
                        let line = dbg.offset_to_line(off);
                        let depth = task.frames.len() + 1;
                        if let Some(reason) = dbg.pause_reason(line, depth) {
                            dbg.last_paused_line = Some(line);
                            task.frames.push(frame);
                            self.tasks.insert(task_id, task);
                            self.ready_queue.push_front(task_id);
                            return Ok(DebugStop::Paused {
                                line,
                                reason: reason.to_string(),
                            });
                        }
                    }

                    // Code coverage tracking
                    self.coverage
                        .entry(frame.function_name.clone())
                        .or_default()
                        .insert(frame.ip);

                    let instruction = frame.chunk.instructions[frame.ip].clone();
                    frame.ip += 1;

                    let base = frame.base_register;

                    match instruction {
                        Opcode::LoadConst(dest, const_idx) => {
                            let c = &frame.chunk.constants[const_idx];
                            let val = match c {
                                ConstValue::Number(n) => Value::Number(*n),
                                ConstValue::Int(n) => Value::Int(*n),
                                ConstValue::String(s) => Value::String(s.clone()),
                                ConstValue::Bool(b) => Value::Bool(*b),
                            };
                            task.registers[base + dest] = val;
                        }

                        Opcode::Move(dest, src) => {
                            task.registers[base + dest] = task.registers[base + src].clone();
                        }
                        Opcode::MakeClosure(dest, ref fn_name, cap_start, cap_count) => {
                            let mut caps = Vec::with_capacity(cap_count);
                            for j in 0..cap_count {
                                caps.push(task.registers[base + cap_start + j].clone());
                            }
                            task.registers[base + dest] = Value::Closure(fn_name.clone(), std::sync::Arc::new(caps));
                        }
                        Opcode::LoadCapture(dest, env_reg, cap_idx) => {
                            if let Value::Closure(_, caps) = &task.registers[base + env_reg] {
                                task.registers[base + dest] = caps[cap_idx].clone();
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid closure environment in LoadCapture".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::CallClosure(dest, closure_reg, arg_start, arg_count) => {
                            let closure_val = task.registers[base + closure_reg].clone();
                            let fn_name = if let Value::Closure(ref name, _) = closure_val {
                                name.clone()
                            } else {
                                return Err(RuntimeError {
                                    message: format!("Attempted to call non-closure value {:?}", closure_val),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            };
                            if let Some((func_chunk, _, _)) = self.functions.get(&fn_name) {
                                if task.frames.len() >= 1024 {
                                    return Err(RuntimeError {
                                        message: "Maximum call stack depth exceeded".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                let frame_stride = (frame.chunk.instructions.len() * 3).max(256);
                                let new_base = base + frame_stride;
                                let needed_regs = new_base + (func_chunk.instructions.len() * 3).max(512);
                                if needed_regs >= task.registers.len() {
                                    task.registers.resize(needed_regs + 512, Value::Null);
                                }
                                task.registers[new_base] = closure_val;
                                for j in 0..arg_count {
                                    task.registers[new_base + 1 + j] = task.registers[base + arg_start + j].clone();
                                }
                                task.frames.push(frame);
                                frame = CallFrame {
                                    function_name: fn_name,
                                    chunk: func_chunk.clone(),
                                    ip: 0,
                                    base_register: new_base,
                                    dest_register: base + dest,
                                };
                            } else {
                                return Err(RuntimeError {
                                    message: format!("Closure function '{}' not found", fn_name),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Neg(dest, src, _) => {
                            if let Value::Number(v) = &task.registers[base + src] {
                                task.registers[base + dest] = Value::Number(-v);
                            } else if let Value::Int(v) = &task.registers[base + src] {
                                let res = v.checked_neg().ok_or_else(|| RuntimeError {
                                    message: "Integer overflow in negation".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                })?;
                                task.registers[base + dest] = Value::Int(res);
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid type for negation".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Not(dest, src) => {
                            if let Value::Bool(b) = &task.registers[base + src] {
                                task.registers[base + dest] = Value::Bool(!b);
                            } else if let Value::Int(v) = &task.registers[base + src] {
                                task.registers[base + dest] = Value::Bool(*v == 0);
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid type for logical NOT".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::CastInt(dest, src, _) => {
                            let val = match &task.registers[base + src] {
                                Value::Int(v) => Value::Int(*v),
                                Value::Number(v) => Value::Int(*v as i64),
                                Value::Bool(b) => Value::Int(if *b { 1 } else { 0 }),
                                other => {
                                    return Err(RuntimeError {
                                        message: format!("Cannot cast {:?} to Int", other),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            };
                            task.registers[base + dest] = val;
                        }
                        Opcode::CastNumber(dest, src) => {
                            let val = match &task.registers[base + src] {
                                Value::Number(v) => Value::Number(*v),
                                Value::Int(v) => Value::Number(*v as f64),
                                other => {
                                    return Err(RuntimeError {
                                        message: format!("Cannot cast {:?} to Number", other),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            };
                            task.registers[base + dest] = val;
                        }
                        Opcode::Add(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Number(l + r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                let res = l.checked_add(*r).ok_or_else(|| RuntimeError {
                                    message: "Integer overflow in addition".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                })?;
                                task.registers[base + dest] = Value::Int(res);
                            } else if let (Value::String(l), Value::String(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::String(format!("{}{}", l, r));
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid types for addition".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Sub(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Number(l - r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                let res = l.checked_sub(*r).ok_or_else(|| RuntimeError {
                                    message: "Integer overflow in subtraction".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                })?;
                                task.registers[base + dest] = Value::Int(res);
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid types for subtraction".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Mul(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Number(l * r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                let res = l.checked_mul(*r).ok_or_else(|| RuntimeError {
                                    message: "Integer overflow in multiplication".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                })?;
                                task.registers[base + dest] = Value::Int(res);
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid types for multiplication".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Div(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                if *r == 0.0 {
                                    return Err(RuntimeError {
                                        message: "Division by zero".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                task.registers[base + dest] = Value::Number(l / r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                if *r == 0 {
                                    return Err(RuntimeError {
                                        message: "Division by zero".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                let res = l.checked_div(*r).ok_or_else(|| RuntimeError {
                                    message: "Integer overflow in division".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                })?;
                                task.registers[base + dest] = Value::Int(res);
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid types for division".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Mod(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                if *r == 0.0 {
                                    return Err(RuntimeError {
                                        message: "Modulo by zero".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                task.registers[base + dest] = Value::Number(l % r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                if *r == 0 {
                                    return Err(RuntimeError {
                                        message: "Modulo by zero".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                let res = l.checked_rem(*r).ok_or_else(|| RuntimeError {
                                    message: "Integer overflow in modulo".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                })?;
                                task.registers[base + dest] = Value::Int(res);
                            } else {
                                return Err(RuntimeError {
                                    message: "Invalid types for modulo".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Eq(dest, left, right, _) => {
                            let eq = task.registers[base + left] == task.registers[base + right];
                            task.registers[base + dest] = Value::Bool(eq);
                        }
                        Opcode::Ne(dest, left, right, _) => {
                            let eq = task.registers[base + left] == task.registers[base + right];
                            task.registers[base + dest] = Value::Bool(!eq);
                        }
                        Opcode::Lt(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l < r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l < r);
                            } else {
                                task.registers[base + dest] = Value::Bool(false);
                            }
                        }
                        Opcode::Le(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l <= r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l <= r);
                            } else {
                                task.registers[base + dest] = Value::Bool(false);
                            }
                        }
                        Opcode::Gt(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l > r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l > r);
                            } else {
                                task.registers[base + dest] = Value::Bool(false);
                            }
                        }
                        Opcode::Ge(dest, left, right, _) => {
                            if let (Value::Number(l), Value::Number(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l >= r);
                            } else if let (Value::Int(l), Value::Int(r)) = (&task.registers[base + left], &task.registers[base + right]) {
                                task.registers[base + dest] = Value::Bool(l >= r);
                            } else {
                                task.registers[base + dest] = Value::Bool(false);
                            }
                        }
                        Opcode::JumpIfFalse(cond, offset) => {
                            if let Value::Bool(b) = &task.registers[base + cond] {
                                if !b {
                                    frame.ip = offset;
                                }
                            } else {
                                return Err(RuntimeError {
                                    message: "JumpIfFalse expected a Bool condition".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Jump(offset) => {
                            frame.ip = offset;
                        }
                        Opcode::Print(src, _) => {
                            println!("{}", &task.registers[base + src]);
                        }
                        Opcode::Call(dest, ref name, arg_start, arg_count) => {
                            if name == "channel_new" {
                                let id = self.next_channel_id;
                                self.next_channel_id += 1;
                                self.channels.insert(id, VecDeque::new());
                                task.registers[base + dest] = Value::Int(id);
                            } else if name == "send" && arg_count >= 2 {
                                if let Value::Int(ch_id) = task.registers[base + arg_start] {
                                    let val = task.registers[base + arg_start + 1].clone();
                                    if let Some(q) = self.channels.get_mut(&ch_id) {
                                        q.push_back(val);
                                    }
                                    task.registers[base + dest] = Value::Int(0);
                                } else {
                                    return Err(RuntimeError {
                                        message: "send expects Int channel handle".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            } else if name == "recv" && arg_count >= 1 {
                                if let Value::Int(ch_id) = task.registers[base + arg_start] {
                                    if let Some(val) = self.channels.get_mut(&ch_id).and_then(|q| q.pop_front()) {
                                        task.registers[base + dest] = val;
                                    } else if self.ready_queue.is_empty() {
                                        return Err(RuntimeError {
                                            message: "recv on empty channel with no active sender tasks".to_string(),
                                            stack_trace: self.generate_stack_trace(&task, &frame),
                                        });
                                    } else {
                                        frame.ip -= 1;
                                        task.frames.push(frame.clone());
                                        yielded = true;
                                        break;
                                    }
                                } else {
                                    return Err(RuntimeError {
                                        message: "recv expects Int channel handle".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            } else if name == "spawn_thread" && arg_count >= 1 {
                                let closure_val = task.registers[base + arg_start].clone();
                                if let Value::Closure(ref fn_name, _) = closure_val {
                                    if let Some((func_chunk, _, _)) = self.functions.get(fn_name).cloned() {
                                        let new_task_id = self.spawn_task(fn_name.clone(), func_chunk, &[closure_val]);
                                        task.registers[base + dest] = Value::Int(new_task_id as i64);
                                    } else {
                                        return Err(RuntimeError {
                                            message: format!("spawn_thread closure '{}' not found", fn_name),
                                            stack_trace: self.generate_stack_trace(&task, &frame),
                                        });
                                    }
                                } else {
                                    return Err(RuntimeError {
                                        message: "spawn_thread expects a closure".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            } else if name == "thread_join" && arg_count >= 1 {
                                if let Value::Int(wait_id) = task.registers[base + arg_start] {
                                    task.waiting_on = Some((wait_id as usize, base + dest));
                                    task.frames.push(frame.clone());
                                    yielded = true;
                                    break;
                                } else {
                                    return Err(RuntimeError {
                                        message: "thread_join expects Int thread handle".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            } else if let Some(Value::NativeFunction(func_id)) = self.global_env.get(name) {
                                let mut args = Vec::new();
                                for j in 0..arg_count {
                                    args.push(task.registers[base + arg_start + j].clone());
                                }
                                let res = (self.native_functions[*func_id])(&args);
                                if let Value::Error(msg) = &res {
                                    return Err(RuntimeError {
                                        message: msg.clone(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                task.registers[base + dest] = res;
                            } else if let Some((func_chunk, is_async, _)) = self.functions.get(name) {
                                if *is_async {
                                    let new_base = base + arg_start;
                                    let args = task.registers[new_base..new_base + arg_count].to_vec();
                                    let new_task_id = self.spawn_task(name.clone(), func_chunk.clone(), &args);
                                    task.registers[base + dest] = Value::Future(new_task_id);
                                } else {
                                    if task.frames.len() >= 1024 {
                                        return Err(RuntimeError {
                                            message: "Maximum call stack depth exceeded".to_string(),
                                            stack_trace: self.generate_stack_trace(&task, &frame),
                                        });
                                    }
                                    let frame_stride = (frame.chunk.instructions.len() * 3).max(256);
                                    let new_base = base + frame_stride;
                                    let needed_regs = new_base + (func_chunk.instructions.len() * 3).max(512);
                                    if needed_regs >= task.registers.len() {
                                        task.registers.resize(needed_regs + 512, Value::Null);
                                    }
                                    for j in 0..arg_count {
                                        task.registers[new_base + j] = task.registers[base + arg_start + j].clone();
                                    }
                                    task.frames.push(frame);
                                    
                                    frame = CallFrame {
                                        function_name: name.clone(),
                                        chunk: func_chunk.clone(),
                                        ip: 0,
                                        base_register: new_base,
                                        dest_register: base + dest,
                                    };
                                }
                            } else if self.extern_functions.contains_key(name) {
                                return Err(RuntimeError {
                                    message: format!("Cannot execute external C function '{}' in interpreter mode.", name),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            } else {
                                return Err(RuntimeError {
                                    message: format!("Function {} not found", name),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::AsyncCall(dest, func_name, arg_start, arg_count) => {
                            if let Some((func_chunk, _, _)) = self.functions.get(&func_name) {
                                let new_base = base + arg_start;
                                let args = task.registers[new_base..new_base + arg_count].to_vec();
                                let new_task_id = self.spawn_task(func_name.clone(), func_chunk.clone(), &args);
                                task.registers[base + dest] = Value::Future(new_task_id);
                            } else {
                                return Err(RuntimeError {
                                    message: format!("Async Block Function {} not found", func_name),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Return(_) => {
                            break;
                        }
                        Opcode::Await(dest, src_future) => {
                            if let Value::Future(wait_id) = task.registers[base + src_future] {
                                task.waiting_on = Some((wait_id, base + dest));
                                task.frames.push(frame.clone()); // Save current frame
                                yielded = true;
                                break;
                            } else {
                                return Err(RuntimeError {
                                    message: "Awaiting a non-future".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::Spawn(dest, src_future) => {
                            task.registers[base + dest] = task.registers[base + src_future].clone();
                        }
                        Opcode::Borrow(dest, src_reg) => {
                            let ptr_idx = base + src_reg;
                            task.registers[base + dest] = Value::Reference(ptr_idx);
                        }
                        Opcode::Dereference(dest, src_reg) => {
                            if let Value::Reference(ptr) = task.registers[base + src_reg] {
                                if ptr >= task.registers.len() {
                                    return Err(RuntimeError {
                                        message: "Dangling reference out of bounds".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                task.registers[base + dest] = task.registers[ptr].clone();
                            } else {
                                return Err(RuntimeError {
                                    message: "Dereferencing a non-reference value".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::DerefAssign(ptr_reg, val_reg) => {
                            if let Value::Reference(ptr) = task.registers[base + ptr_reg] {
                                if ptr >= task.registers.len() {
                                    return Err(RuntimeError {
                                        message: "Dangling reference out of bounds".to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                task.registers[ptr] = task.registers[base + val_reg].clone();
                            } else {
                                return Err(RuntimeError {
                                    message: "Dereference-assigning a non-reference value".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::MakeStruct(dest, field_count, first_field_reg) => {
                            let mut map = Vec::new();
                            for i in 0..field_count {
                                map.push(task.registers[base + first_field_reg + i].clone());
                            }
                            task.registers[base + dest] = Value::Struct("".to_string(), std::sync::Arc::new(std::sync::Mutex::new(map)));
                        }
                        Opcode::FieldAccess(dest, obj_reg, field_idx) => {
                            let mut obj_val = task.registers[base + obj_reg].clone();
                            while let Value::Reference(ptr) = obj_val {
                                obj_val = task.registers[ptr].clone();
                            }
                            if let Value::Struct(_, map) = obj_val {
                                let map = map.lock().unwrap();
                                if field_idx < map.len() {
                                    task.registers[base + dest] = map[field_idx].clone();
                                } else {
                                    return Err(RuntimeError {
                                        message: format!("Struct missing field index {}", field_idx),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            } else {
                                return Err(RuntimeError {
                                    message: "FieldAccess on non-struct".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::FieldAssign(obj_reg, field_idx, val_reg) => {
                            let val = task.registers[base + val_reg].clone();
                            let mut obj_ptr = base + obj_reg;
                            while let Value::Reference(inner) = &task.registers[obj_ptr] {
                                obj_ptr = *inner;
                            }
                            
                            if let Value::Struct(_, map) = &task.registers[obj_ptr] {
                                let mut map = map.lock().unwrap();
                                if field_idx < map.len() {
                                    map[field_idx] = val;
                                }
                            } else {
                                return Err(RuntimeError {
                                    message: "FieldAssign on non-struct".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::MakeArray(dest, first_elem_reg, count) => {
                            let mut elements = Vec::with_capacity(count);
                            for i in 0..count {
                                elements.push(task.registers[base + first_elem_reg + i].clone());
                            }
                            task.registers[base + dest] = Value::Array(std::sync::Arc::new(std::sync::Mutex::new(elements)));
                        }
                        Opcode::ArrayIndex(dest, obj_reg, index_reg) => {
                            let obj_val = task.registers[base + obj_reg].clone();
                            let index_val = task.registers[base + index_reg].clone();
                            
                            let idx = match resolve_array_index(&index_val) {
                                Ok(i) => i,
                                Err(msg) => {
                                    return Err(RuntimeError {
                                        message: msg.to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            };

                            if let Value::Array(arr) = obj_val {
                                let arr = arr.lock().unwrap();
                                if idx < arr.len() {
                                    task.registers[base + dest] = arr[idx].clone();
                                } else {
                                    return Err(RuntimeError {
                                        message: format!("Array index out of bounds: {} >= {}", idx, arr.len()),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            } else {
                                return Err(RuntimeError {
                                    message: "ArrayIndex on non-array".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::ArrayAssign(obj_reg, index_reg, val_reg) => {
                            let val = task.registers[base + val_reg].clone();
                            let index_val = task.registers[base + index_reg].clone();
                            
                            let idx = match resolve_array_index(&index_val) {
                                Ok(i) => i,
                                Err(msg) => {
                                    return Err(RuntimeError {
                                        message: msg.to_string(),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            };

                            let obj_val = task.registers[base + obj_reg].clone();
                            if let Value::Array(arr) = obj_val {
                                let mut arr = arr.lock().unwrap();
                                if idx < arr.len() {
                                    arr[idx] = val;
                                } else {
                                    return Err(RuntimeError {
                                        message: format!("Array index out of bounds: {} >= {}", idx, arr.len()),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                            } else {
                                return Err(RuntimeError {
                                    message: "ArrayAssign on non-array".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::MakeEnum(dest, variant_idx, start_reg, count) => {
                            let mut values = Vec::new();
                            for i in 0..count {
                                values.push(task.registers[base + start_reg + i].clone());
                            }
                            task.registers[base + dest] = Value::Enum(variant_idx, values);
                        }
                        Opcode::CheckEnum(dest, obj, expected_variant) => {
                            let obj_val = &task.registers[base + obj];
                            if let Value::Enum(actual_variant, _) = obj_val {
                                task.registers[base + dest] = Value::Bool(*actual_variant == expected_variant);
                            } else {
                                task.registers[base + dest] = Value::Bool(false);
                            }
                        }
                        Opcode::ExtractEnum(dest_start, obj, count) => {
                            let obj_val = task.registers[base + obj].clone();
                            if let Value::Enum(_, values) = obj_val {
                                if values.len() != count {
                                    return Err(RuntimeError {
                                        message: format!("ExtractEnum expected {} values, found {}", count, values.len()),
                                        stack_trace: self.generate_stack_trace(&task, &frame),
                                    });
                                }
                                for (i, v) in values.iter().enumerate() {
                                    task.registers[base + dest_start + i] = v.clone();
                                }
                            } else {
                                return Err(RuntimeError {
                                    message: "ExtractEnum on invalid enum".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                        Opcode::TryUnwrap(dest, src) => {
                            let result_val = task.registers[base + src].clone();
                            if let Value::Enum(variant_idx, values) = result_val {
                                if variant_idx == 0 { // Ok
                                    task.registers[base + dest] = values.first().cloned().unwrap_or(Value::Null);
                                } else { // Err
                                    try_return_val = Some(Value::Enum(variant_idx, values));
                                    break;
                                }
                            } else {
                                return Err(RuntimeError {
                                    message: "TryUnwrap expected Result".to_string(),
                                    stack_trace: self.generate_stack_trace(&task, &frame),
                                });
                            }
                        }
                    }
                }
                
                if yielded {
                    break;
                }

                // If we exit the inner loop without yielding, we either finished the chunk or hit Return
                // Wait, if we hit Return, we need to extract the return value.
                // Let's get the last executed instruction.
                let mut ret_val = Value::Null;
                if let Some(val) = try_return_val {
                    ret_val = val;
                } else if frame.ip > 0 {
                    if let Opcode::Return(src) = frame.chunk.instructions[frame.ip - 1] {
                        ret_val = task.registers[frame.base_register + src].clone();
                    }
                }

                if let Some(caller_frame) = task.frames.pop() {
                    task.registers[frame.dest_register] = ret_val;
                    task.frames.push(caller_frame);
                } else {
                    task.result = Some(ret_val);
                    break;
                }
            }

            if task.result.is_none() {
                self.tasks.insert(task_id, task);
                self.ready_queue.push_back(task_id);
            } else {
                if task.id == 0 {
                    return Ok(DebugStop::Completed);
                } else {
                    self.tasks.insert(task_id, task);
                }
            }
        }
        
        Ok(DebugStop::Completed)
    }
}

fn resolve_array_index(val: &Value) -> Result<usize, &'static str> {
    match val {
        Value::Int(i) => {
            if *i < 0 {
                Err("Array index cannot be negative")
            } else {
                Ok(*i as usize)
            }
        }
        Value::Number(f) => {
            if !f.is_finite() || *f < 0.0 {
                Err("Array index cannot be negative or non-finite")
            } else {
                Ok(*f as usize)
            }
        }
        _ => Err("Array index must be an Int or Number"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_chunk(constants: Vec<ConstValue>, instructions: Vec<Opcode>) -> Chunk {
        Chunk { constants, instructions, ..Default::default() }
    }

    #[test]
    fn test_vm_chained_async_await_completes() {
        let mut ir = ProgramIR::default();
        // inner(): returns 42
        ir.functions.insert(
            "inner".to_string(),
            (
                make_chunk(
                    vec![ConstValue::Int(42)],
                    vec![Opcode::LoadConst(0, 0), Opcode::Return(0)],
                ),
                true,
                0,
            ),
        );
        // outer(): calls inner(), awaits it, returns result + 8
        ir.functions.insert(
            "outer".to_string(),
            (
                make_chunk(
                    vec![ConstValue::Int(8)],
                    vec![
                        Opcode::AsyncCall(0, "inner".to_string(), 0, 0),
                        Opcode::Await(1, 0),
                        Opcode::LoadConst(2, 0),
                        Opcode::Add(3, 1, 2, false),
                        Opcode::Return(3),
                    ],
                ),
                true,
                0,
            ),
        );
        // main: awaits outer(), checks result == 50 via assert
        ir.main_chunk = make_chunk(
            vec![ConstValue::Int(50)],
            vec![
                Opcode::AsyncCall(0, "outer".to_string(), 0, 0),
                Opcode::Await(1, 0),
                Opcode::LoadConst(2, 0),
                Opcode::Eq(3, 1, 2, false),
                Opcode::Call(4, "assert".to_string(), 3, 1),
                Opcode::Return(4),
            ],
        );
        let mut vm = VM::new();
        vm.register_native_function(
            "assert",
            Box::new(|args| match args.first() {
                Some(Value::Bool(true)) => Value::Null,
                _ => Value::Error("assertion failed".to_string()),
            }),
        );
        assert!(vm.run(&ir).is_ok());
    }

    #[test]
    fn test_vm_checked_int_overflow_and_div_min_neg_one() {
        let mut ir = ProgramIR {
            main_chunk: make_chunk(
                vec![ConstValue::Int(i64::MIN), ConstValue::Int(-1)],
                vec![
                    Opcode::LoadConst(0, 0),
                    Opcode::LoadConst(1, 1),
                    Opcode::Div(2, 0, 1, false),
                ],
            ),
            ..Default::default()
        };
        let mut vm = VM::new();
        let err = vm.run(&ir).unwrap_err();
        assert!(err.message.contains("overflow"));

        ir.main_chunk = make_chunk(
            vec![ConstValue::Int(i64::MAX), ConstValue::Int(1)],
            vec![
                Opcode::LoadConst(0, 0),
                Opcode::LoadConst(1, 1),
                Opcode::Add(2, 0, 1, false),
            ],
        );
        let err2 = vm.run(&ir).unwrap_err();
        assert!(err2.message.contains("overflow"));
    }

    #[test]
    fn test_vm_negative_array_index_rejected() {
        let ir = ProgramIR {
            main_chunk: make_chunk(
                vec![ConstValue::Int(10), ConstValue::Int(-1)],
                vec![
                    Opcode::LoadConst(0, 0),
                    Opcode::MakeArray(1, 0, 1),
                    Opcode::LoadConst(2, 1),
                    Opcode::ArrayIndex(3, 1, 2),
                ],
            ),
            ..Default::default()
        };
        let mut vm = VM::new();
        let err = vm.run(&ir).unwrap_err();
        assert!(err.message.contains("negative"));
    }

    #[test]
    fn test_vm_recursion_depth_limit() {
        let mut ir = ProgramIR::default();
        ir.functions.insert(
            "rec".to_string(),
            (
                make_chunk(
                    vec![],
                    vec![Opcode::Call(0, "rec".to_string(), 0, 0), Opcode::Return(0)],
                ),
                false,
                0,
            ),
        );
        ir.main_chunk = make_chunk(vec![], vec![Opcode::Call(0, "rec".to_string(), 0, 0)]);
        let mut vm = VM::new();
        let err = vm.run(&ir).unwrap_err();
        assert!(err.message.contains("Maximum call stack depth"));
    }

    #[test]
    fn test_vm_try_unwrap_empty_payload_does_not_panic() {
        let ir = ProgramIR {
            main_chunk: make_chunk(
                vec![],
                vec![
                    Opcode::MakeEnum(0, 0, 0, 0),
                    Opcode::TryUnwrap(1, 0),
                    Opcode::Return(1),
                ],
            ),
            ..Default::default()
        };
        let mut vm = VM::new();
        assert!(vm.run(&ir).is_ok());
    }
}
