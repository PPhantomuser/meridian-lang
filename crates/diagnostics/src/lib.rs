use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub id: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end, id: 0 }
    }

    pub fn with_id(self, id: u32) -> Self {
        Self { start: self.start, end: self.end, id }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticCategory {
    Lexical,
    Syntax,
    Semantic,
    Type,
    Lint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub message: String,
    pub machine_code: String,
    pub span: Span,
    pub category: DiagnosticCategory,
    pub suggestion: Option<String>,
}

impl Diagnostic {
    pub fn new(
        message: String,
        machine_code: String,
        span: Span,
        category: DiagnosticCategory,
        suggestion: Option<String>,
    ) -> Self {
        Self {
            message,
            machine_code,
            span,
            category,
            suggestion,
        }
    }

    pub fn render(&self, file: Option<&str>, source: Option<&str>) -> String {
        let cat = match self.category {
            DiagnosticCategory::Lexical => "Lexical Error",
            DiagnosticCategory::Syntax => "Syntax Error",
            DiagnosticCategory::Semantic => "Semantic Error",
            DiagnosticCategory::Type => "Type Error",
            DiagnosticCategory::Lint => "Lint Warning",
        };
        let mut out = format!("{}: [{}] {}", cat, self.machine_code, self.message);
        if let Some(src) = source {
            if self.span.start <= src.len() {
                let (line_num, col_num, line_text) = line_col_and_text(src, self.span.start);
                let loc = match file {
                    Some(f) => format!("{}:{}:{}", f, line_num, col_num),
                    None => format!("{}:{}", line_num, col_num),
                };
                let underline_len = self
                    .span
                    .end
                    .saturating_sub(self.span.start)
                    .max(1)
                    .min(line_text.len().saturating_sub(col_num - 1).max(1));
                let pad = " ".repeat(col_num - 1);
                let carets = "^".repeat(underline_len);
                out.push_str(&format!(
                    "\n  --> {}\n   |\n{:>3} | {}\n   | {}{}",
                    loc, line_num, line_text, pad, carets
                ));
            }
        }
        if let Some(sugg) = &self.suggestion {
            out.push_str(&format!("\n  Suggestion: {}", sugg));
        }
        out
    }
}

fn line_col_and_text(source: &str, byte_offset: usize) -> (usize, usize, &str) {
    let clamped = byte_offset.min(source.len());
    let prefix = &source[..clamped];
    let line_num = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col_num = source[line_start..clamped].chars().count() + 1;
    let line_end = source[line_start..]
        .find('\n')
        .map(|i| line_start + i)
        .unwrap_or(source.len());
    (line_num, col_num, &source[line_start..line_end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_diagnostic_with_source_snippet() {
        let src = "let x: Int = 1;\nlet y: Int = \"oops\";\n";
        let start = src.find("\"oops\"").unwrap();
        let diag = Diagnostic::new(
            "Type mismatch".to_string(),
            "MER0102".to_string(),
            Span::new(start, start + 6),
            DiagnosticCategory::Type,
            Some("Use an Int literal".to_string()),
        );
        let rendered = diag.render(Some("main.mer"), Some(src));
        assert!(rendered.contains("--> main.mer:2:14"));
        assert!(rendered.contains("2 | let y: Int = \"oops\";"));
        assert!(rendered.contains("^^^^^^"));
        assert!(rendered.contains("Suggestion: Use an Int literal"));
    }
}
