use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;

use meridian_ir::Compiler;
use meridian_lexer::Lexer;
use meridian_parser::Parser;
use meridian_semantic::SemanticAnalyzer;
use meridian_stdlib::{register_with_capabilities, RuntimeCapabilities};
use meridian_vm::{DebugState, DebugStop, StepMode, VM};

struct DapSession {
    vm: Option<VM>,
    dbg: DebugState,
    program_path: Option<PathBuf>,
    seq: i64,
}

impl DapSession {
    fn new() -> Self {
        Self {
            vm: None,
            dbg: DebugState {
                breakpoints: HashSet::new(),
                line_starts: Vec::new(),
                step_mode: StepMode::Continue,
                last_paused_line: None,
            },
            program_path: None,
            seq: 1,
        }
    }

    fn next_seq(&mut self) -> i64 {
        let s = self.seq;
        self.seq += 1;
        s
    }

    fn send_msg<W: Write>(&mut self, writer: &mut W, msg: &Value) -> std::io::Result<()> {
        let body = serde_json::to_string(msg).unwrap_or_default();
        write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
        writer.flush()
    }

    fn send_response<W: Write>(
        &mut self,
        writer: &mut W,
        req_seq: i64,
        command: &str,
        success: bool,
        body: Option<Value>,
        message: Option<&str>,
    ) -> std::io::Result<()> {
        let mut resp = json!({
            "seq": self.next_seq(),
            "type": "response",
            "request_seq": req_seq,
            "success": success,
            "command": command,
        });
        if let Some(b) = body {
            resp["body"] = b;
        }
        if let Some(m) = message {
            resp["message"] = json!(m);
        }
        self.send_msg(writer, &resp)
    }

    fn send_event<W: Write>(
        &mut self,
        writer: &mut W,
        event: &str,
        body: Option<Value>,
    ) -> std::io::Result<()> {
        let mut ev = json!({
            "seq": self.next_seq(),
            "type": "event",
            "event": event,
        });
        if let Some(b) = body {
            ev["body"] = b;
        }
        self.send_msg(writer, &ev)
    }

    fn launch_program(&mut self, args: &Value) -> Result<(), String> {
        let prog_str = args
            .get("program")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing 'program' path in launch arguments".to_string())?;
        let path = PathBuf::from(prog_str);
        let source = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;

        let mut parser = Parser::new(Lexer::new(&source));
        let mut ast = parser.parse_program();
        if !parser.diagnostics.is_empty() {
            return Err(format!("Parse error: {}", parser.diagnostics[0].message));
        }

        let allow_all = args.get("allowAll").and_then(|v| v.as_bool()).unwrap_or(true);
        let mut semantic = SemanticAnalyzer::new();
        if allow_all {
            semantic.capabilities.insert("--allow-all".to_string());
        }
        semantic.analyze_program(&ast);
        if !semantic.diagnostics.is_empty() {
            return Err(format!("Semantic error: {}", semantic.diagnostics[0].message));
        }

        ast.statements.extend(semantic.get_monomorphized_statements());
        let struct_layouts = semantic.get_struct_layouts();
        let enum_layouts = semantic.get_enum_layouts();
        let mut compiler = Compiler::new(
            semantic.type_map,
            semantic.resolved_names,
            semantic.auto_borrows,
            struct_layouts,
            enum_layouts,
        );
        let ir = compiler.compile(&ast);

        let caps = RuntimeCapabilities {
            allow_fs: allow_all,
            allow_net: allow_all,
            allow_run: allow_all,
            allow_ffi: allow_all,
        };
        let mut vm = VM::new();
        register_with_capabilities(&mut vm, caps);
        vm.init_debug(&ir);

        self.dbg.line_starts = DebugState::compute_line_starts(&source);
        self.dbg.last_paused_line = None;
        self.dbg.step_mode = StepMode::Continue;
        self.program_path = Some(path);
        self.vm = Some(vm);
        Ok(())
    }

    fn resume<W: Write>(&mut self, writer: &mut W, mode: StepMode) -> std::io::Result<()> {
        self.dbg.step_mode = mode;
        let stop = match self.vm.as_mut() {
            Some(vm) => vm.execute_with_debug(Some(&mut self.dbg)),
            None => return self.send_event(writer, "terminated", None),
        };
        match stop {
            Ok(DebugStop::Paused { reason, .. }) => self.send_event(
                writer,
                "stopped",
                Some(json!({
                    "reason": reason,
                    "threadId": 1,
                    "allThreadsStopped": true,
                })),
            ),
            Ok(DebugStop::Completed) => {
                self.send_event(writer, "terminated", None)?;
                self.send_event(writer, "exited", Some(json!({ "exitCode": 0 })))
            }
            Err(e) => {
                self.send_event(
                    writer,
                    "output",
                    Some(json!({ "category": "stderr", "output": format!("Runtime Error: {}\n", e.message) })),
                )?;
                self.send_event(writer, "terminated", None)?;
                self.send_event(writer, "exited", Some(json!({ "exitCode": 1 })))
            }
        }
    }
}

fn read_dap_message<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Value>> {
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_length = rest.trim().parse::<usize>().unwrap_or(0);
        }
    }
    if content_length == 0 {
        return Ok(None);
    }
    let mut buf = vec![0u8; content_length];
    reader.read_exact(&mut buf)?;
    let val = serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(Some(val))
}

pub fn run_dap_loop<R: BufRead, W: Write>(reader: &mut R, writer: &mut W) -> std::io::Result<()> {
    let mut session = DapSession::new();
    while let Some(msg) = read_dap_message(reader)? {
        let req_seq = msg.get("seq").and_then(|v| v.as_i64()).unwrap_or(0);
        let cmd = msg.get("command").and_then(|v| v.as_str()).unwrap_or("");
        let args = msg.get("arguments").cloned().unwrap_or(json!({}));

        match cmd {
            "initialize" => {
                session.send_response(
                    writer,
                    req_seq,
                    cmd,
                    true,
                    Some(json!({
                        "supportsConfigurationDoneRequest": true,
                        "supportsTerminateRequest": true,
                    })),
                    None,
                )?;
                session.send_event(writer, "initialized", None)?;
            }
            "launch" => match session.launch_program(&args) {
                Ok(()) => session.send_response(writer, req_seq, cmd, true, None, None)?,
                Err(e) => session.send_response(writer, req_seq, cmd, false, None, Some(&e))?,
            },
            "setBreakpoints" => {
                session.dbg.breakpoints.clear();
                let mut verified = Vec::new();
                if let Some(bps) = args.get("breakpoints").and_then(|v| v.as_array()) {
                    for bp in bps {
                        if let Some(line) = bp.get("line").and_then(|v| v.as_u64()) {
                            session.dbg.breakpoints.insert(line as usize);
                            verified.push(json!({ "verified": true, "line": line }));
                        }
                    }
                }
                session.send_response(
                    writer,
                    req_seq,
                    cmd,
                    true,
                    Some(json!({ "breakpoints": verified })),
                    None,
                )?;
            }
            "configurationDone" => {
                session.send_response(writer, req_seq, cmd, true, None, None)?;
                session.resume(writer, StepMode::Continue)?;
            }
            "threads" => {
                session.send_response(
                    writer,
                    req_seq,
                    cmd,
                    true,
                    Some(json!({ "threads": [{ "id": 1, "name": "main" }] })),
                    None,
                )?;
            }
            "stackTrace" => {
                let frames = session
                    .vm
                    .as_ref()
                    .map(|vm| vm.debug_frames(&session.dbg))
                    .unwrap_or_default();
                let path_str = session
                    .program_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let stack_frames: Vec<Value> = frames
                    .into_iter()
                    .map(|f| {
                        json!({
                            "id": f.id,
                            "name": f.name,
                            "line": f.line.max(1),
                            "column": 1,
                            "source": { "path": path_str },
                        })
                    })
                    .collect();
                let total = stack_frames.len();
                session.send_response(
                    writer,
                    req_seq,
                    cmd,
                    true,
                    Some(json!({ "stackFrames": stack_frames, "totalFrames": total })),
                    None,
                )?;
            }
            "scopes" => {
                let frame_id = args.get("frameId").and_then(|v| v.as_u64()).unwrap_or(1);
                session.send_response(
                    writer,
                    req_seq,
                    cmd,
                    true,
                    Some(json!({
                        "scopes": [{
                            "name": "Locals",
                            "variablesReference": frame_id,
                            "expensive": false,
                        }]
                    })),
                    None,
                )?;
            }
            "variables" => {
                let var_ref = args
                    .get("variablesReference")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1) as usize;
                let vars: Vec<Value> = session
                    .vm
                    .as_ref()
                    .map(|vm| vm.debug_frames(&session.dbg))
                    .unwrap_or_default()
                    .into_iter()
                    .find(|f| f.id == var_ref)
                    .map(|f| {
                        f.locals
                            .into_iter()
                            .map(|(n, v)| json!({ "name": n, "value": v, "variablesReference": 0 }))
                            .collect()
                    })
                    .unwrap_or_default();
                session.send_response(
                    writer,
                    req_seq,
                    cmd,
                    true,
                    Some(json!({ "variables": vars })),
                    None,
                )?;
            }
            "continue" => {
                session.send_response(
                    writer,
                    req_seq,
                    cmd,
                    true,
                    Some(json!({ "allThreadsContinued": true })),
                    None,
                )?;
                session.resume(writer, StepMode::Continue)?;
            }
            "next" => {
                let depth = session.vm.as_ref().map(|vm| vm.debug_frame_depth()).unwrap_or(1);
                session.send_response(writer, req_seq, cmd, true, None, None)?;
                session.resume(writer, StepMode::StepOver(depth))?;
            }
            "stepIn" => {
                session.send_response(writer, req_seq, cmd, true, None, None)?;
                session.resume(writer, StepMode::StepIn)?;
            }
            "stepOut" => {
                let depth = session.vm.as_ref().map(|vm| vm.debug_frame_depth()).unwrap_or(1);
                session.send_response(writer, req_seq, cmd, true, None, None)?;
                session.resume(writer, StepMode::StepOut(depth))?;
            }
            "disconnect" | "terminate" => {
                session.send_response(writer, req_seq, cmd, true, None, None)?;
                break;
            }
            _ => {
                session.send_response(writer, req_seq, cmd, true, None, None)?;
            }
        }
    }
    Ok(())
}

pub fn start_dap_stdio() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = std::io::BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let _ = run_dap_loop(&mut reader, &mut writer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame_dap(msg: Value) -> String {
        let s = serde_json::to_string(&msg).unwrap();
        format!("Content-Length: {}\r\n\r\n{}", s.len(), s)
    }

    #[test]
    fn test_dap_breakpoint_stack_variables_continue() {
        let mer_path = std::env::temp_dir().join("meridian_dap_test.mer");
        let src = "fn main() {\n    let x: Int = 42;\n    let y: Int = x + 1;\n    print(y);\n}\n";
        fs::write(&mer_path, src).unwrap();

        let input = [
            frame_dap(json!({"seq": 1, "type": "request", "command": "initialize"})),
            frame_dap(json!({"seq": 2, "type": "request", "command": "launch", "arguments": {"program": mer_path.to_str().unwrap()}})),
            frame_dap(json!({"seq": 3, "type": "request", "command": "setBreakpoints", "arguments": {"breakpoints": [{"line": 3}]}})),
            frame_dap(json!({"seq": 4, "type": "request", "command": "configurationDone"})),
            frame_dap(json!({"seq": 5, "type": "request", "command": "stackTrace", "arguments": {"threadId": 1}})),
            frame_dap(json!({"seq": 6, "type": "request", "command": "variables", "arguments": {"variablesReference": 1}})),
            frame_dap(json!({"seq": 7, "type": "request", "command": "continue", "arguments": {"threadId": 1}})),
            frame_dap(json!({"seq": 8, "type": "request", "command": "disconnect"})),
        ]
        .concat();

        let mut reader = std::io::BufReader::new(Cursor::new(input.into_bytes()));
        let mut out = Vec::new();
        run_dap_loop(&mut reader, &mut out).unwrap();
        let _ = fs::remove_file(&mer_path);

        let out_str = String::from_utf8(out).unwrap();
        assert!(out_str.contains("\"event\":\"stopped\""), "Expected stopped event: {}", out_str);
        assert!(out_str.contains("\"line\":3"), "Expected line 3 in stackTrace: {}", out_str);
        assert!(out_str.contains("\"name\":\"x\""), "Expected variable x: {}", out_str);
        assert!(out_str.contains("\"value\":\"42\""), "Expected x = 42: {}", out_str);
        assert!(out_str.contains("\"event\":\"exited\""), "Expected exited event: {}", out_str);
    }
}
