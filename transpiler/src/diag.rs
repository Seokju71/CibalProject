use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub code: &'static str,
    pub message: String,
}

impl Diagnostic {
    pub fn new(
        file: &str,
        line: usize,
        col: usize,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Error,
            file: file.to_string(),
            line,
            col,
            code,
            message: message.into(),
        }
    }

    pub fn warning(
        file: &str,
        line: usize,
        col: usize,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            file: file.to_string(),
            line,
            col,
            code,
            message: message.into(),
        }
    }
    pub fn help_hint(&self) -> Option<&'static str> {
        match self.code {
            "E1004" => Some("define entry point as `fn main() -> i32 { ... }`"),
            "E2001" => Some("Cibal has no implicit conversions; use an explicit `as` cast or check `.Variant` names"),
            "E2004" => Some("`if let` / `orelse` requires an optional `T?` or `Result<T, E>` value"),
            "E2006" => Some("`if let ok` / `if let err` requires a `Result<T, E>` value"),
            "E2007" => Some("remove `@copy` or replace move-only fields (`String`, `Vec<T>`, or structs with `destroy`)"),
            "E2009" => Some("initialize every `Result` field explicitly in the struct literal"),
            "E2011" => Some("range endpoints in `a..b` / `a..=b` must be `i32`"),
            "E3001" => Some("rename the variable or declare it in a separate sibling block"),
            "E3002" => Some("declare the binding with `var` instead of `let` to reassign it"),
            "E3005" => Some("end the existing `brw` or `mut` borrow scope before taking another `mut` borrow"),
            "E3006" => Some("use the value before `mov`, or reinitialize a `var` slot with `@raw(out x)`"),
            "E3007" => Some("`mov` is only allowed on owned `var` bindings (not `let`, expressions, or `destroy` fields)"),
            "E3008" => Some("wait until all active borrows end before assigning or moving this variable"),
            "E4001" => Some("break the cycle in `struct` inheritance or module `import` statements"),
            "E5001" => Some("avoid heap allocation inside `@realtime` functions (no `f\"...\"`, `String.from`, `Vec.new`, `push`), or isolate inside `@raw`"),
            "E5002" => Some("avoid owning/dropping heap types inside `@realtime` (use `brw`/`mut` parameters instead of owned values or locals)"),
            "E5003" => Some("mark the callee `@realtime` or avoid calling blocking builtins (`print`/`println`) inside `@realtime`"),
            "W2001" => Some("use `let _ = expr;` to explicitly discard unused return values"),
            "W2002" => Some("pass large `@copy` structs with `brw` or transfer ownership with `mov`"),
            "W2003" => Some("remove unreachable statements after `return`, `break`, or `continue`"),
            _ => None,
        }
    }

    pub fn format_with_source(&self, src: &str) -> String {
        let mut out = format!("{}", self);
        if self.line >= 1 {
            if let Some(text) = src.lines().nth(self.line - 1) {
                let gutter = format!("{}", self.line);
                let pad = " ".repeat(gutter.len());
                let caret_pos = self.col.saturating_sub(1);
                out.push_str(&format!(
                    "\n {} |\n {} | {}\n {} | {}^",
                    pad,
                    gutter,
                    text,
                    pad,
                    " ".repeat(caret_pos)
                ));
            }
        }
        if let Some(hint) = self.help_hint() {
            out.push_str(&format!("\n   = help: {}", hint));
        }
        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(
            f,
            "{}:{}:{}: {}[{}]: {}",
            self.file, self.line, self.col, level, self.code, self.message
        )
    }
}
