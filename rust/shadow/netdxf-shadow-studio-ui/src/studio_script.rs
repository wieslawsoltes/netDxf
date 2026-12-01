use crate::studio_controller::{ActiveTool, StudioController};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Built-in sample CAD `.scr` script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleScript {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub source: &'static str,
}

/// Diagnostic error captured while executing a single line of a `.scr` script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptLineError {
    pub line_number: usize,
    pub line_text: String,
    pub message: String,
}

/// Summary returned by running or stepping a `.scr` script session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptRunResult {
    pub lines_executed: usize,
    pub commands_executed: usize,
    pub errors: Vec<ScriptLineError>,
    pub paused_for_delay_ms: Option<u64>,
    pub paused_at_line: Option<usize>,
    pub completed: bool,
}

/// Live `.scr` script execution session supporting stepping, `DELAY`, `RESUME`, and `RSCRIPT`.
#[derive(Debug, Clone)]
pub struct ScriptSession {
    pub name: String,
    pub lines: Vec<String>,
    pub cursor: usize,
    pub paused: bool,
    pub repeat_count: usize,
    pub max_repeats: usize,
    pub lines_executed: usize,
    pub commands_executed: usize,
    pub errors: Vec<ScriptLineError>,
}

impl ScriptSession {
    pub fn new(name: impl Into<String>, source: &str) -> Self {
        let lines = source
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .split('\n')
            .map(|s| s.to_string())
            .collect();
        Self {
            name: name.into(),
            lines,
            cursor: 0,
            paused: false,
            repeat_count: 0,
            max_repeats: 50,
            lines_executed: 0,
            commands_executed: 0,
            errors: Vec::new(),
        }
    }

    pub fn is_finished(&self) -> bool {
        self.cursor >= self.lines.len()
    }
}

/// Strips inline `;` comments outside double quotes.
pub fn strip_script_comment(raw: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in raw.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == ';' && !in_quotes {
            return &raw[..idx];
        }
    }
    raw
}

/// Splits a `.scr` line into command tokens while preserving double-quoted phrases
/// and keeping single-command arguments intact for commands like `TEXT`, `MTEXT`, `SETVAR`, `OPEN`, `SAVE`, `CAL`.
pub fn tokenize_script_line(raw: &str) -> Vec<String> {
    let clean = strip_script_comment(raw).trim();
    if clean.is_empty() {
        return Vec::new();
    }

    // Commands that take the remainder of the line as a single argument (text/path/expr/setvar)
    let first_word = clean
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if matches!(
        first_word.as_str(),
        "TEXT"
            | "T"
            | "DT"
            | "DTEXT"
            | "MTEXT"
            | "MT"
            | "SETVAR"
            | "SET"
            | "CAL"
            | "OPEN"
            | "SAVE"
            | "SAVEAS"
            | "EXPORTSVG"
            | "EXPORTPNG"
            | "EXPORTJSON"
            | "EXPORTDWG"
            | "LOADFONT"
            | "SCRIPT"
            | "SCR"
            | "BLOCK"
            | "B"
            | "INSERT"
            | "I"
            | "LAYERSTATE"
            | "DEMO"
    ) || clean.starts_with('=')
    {
        return vec![unquote_whole(clean)];
    }

    // Otherwise parse whitespace-separated tokens, respecting `"..."` groups.
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in clean.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }

    // If first token is a sysvar and there's a value token (e.g. `FILLETRAD 5`), keep as one line.
    if tokens.len() == 2
        && crate::studio_sysvars::SysVarRegistry::lookup(&tokens[0]).is_some()
    {
        return vec![format!("{} {}", tokens[0], tokens[1])];
    }

    // If first token is ZOOM/Z with a sub-arg (e.g. `Z E` or `ZOOM 2x`), keep together.
    if tokens.len() == 2
        && (tokens[0].eq_ignore_ascii_case("Z") || tokens[0].eq_ignore_ascii_case("ZOOM"))
    {
        return vec![format!("{} {}", tokens[0], tokens[1])];
    }

    // If first token is DELAY with duration, keep together.
    if tokens.len() == 2 && tokens[0].eq_ignore_ascii_case("DELAY") {
        return vec![format!("{} {}", tokens[0], tokens[1])];
    }

    // If first token is LAYOUT with subcommand/name (e.g. `LAYOUT NEW Sheet2`), keep together.
    if !tokens.is_empty() && tokens[0].eq_ignore_ascii_case("LAYOUT") {
        return vec![tokens.join(" ")];
    }

    tokens
}

fn unquote_whole(s: &str) -> String {
    // Strip quotes only around quoted argument segments while keeping command token intact.
    if let Some((cmd, rest)) = s.split_once(char::is_whitespace) {
        let r = rest.trim();
        if r.len() >= 2 && r.starts_with('"') && r.ends_with('"') {
            return format!("{cmd} {}", &r[1..r.len() - 1]);
        }
    }
    s.to_string()
}

/// Built-in sample `.scr` scripts for one-click loading and testing.
pub fn built_in_sample_scripts() -> &'static [SampleScript] {
    &SAMPLE_SCRIPTS
}

/// Formats command input history as a clean `.scr` script file.
pub fn export_history_as_script(history: &[String]) -> String {
    let mut out = String::from("; Exported Shadow CAD Studio Command History (.scr)\n");
    for line in history {
        let t = line.trim();
        if !t.is_empty() {
            out.push_str(t);
            out.push('\n');
        }
    }
    out
}

/// Formats recorded workflow steps as a deterministic `.scr` script file.
pub fn export_workflow_as_script(name: &str, steps: &[Value]) -> String {
    let mut out = format!("; Shadow CAD Studio Workflow Script: {name}\n");
    for step in steps {
        if let Some(cmd) = step.get("command").and_then(|v| v.as_str()) {
            let t = cmd.trim();
            if !t.is_empty() {
                out.push_str(t);
                out.push('\n');
            }
        }
    }
    out
}

impl StudioController {
    /// Runs a `.scr` script from source text synchronously to completion (or until paused).
    pub fn run_script_source(&mut self, name: &str, source: &str) -> ScriptRunResult {
        self.script_session = Some(ScriptSession::new(name, source));
        self.resume_script_session(false)
    }

    /// Loads a `.scr` script from disk and runs it.
    pub fn run_script_file(&mut self, path: &std::path::Path) -> Result<ScriptRunResult, String> {
        let source = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read script '{}': {e}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("script.scr")
            .to_string();
        Ok(self.run_script_source(&name, &source))
    }

    /// Executes a single line of the active `ScriptSession` (useful for interactive stepping).
    pub fn step_script_session(&mut self) -> ScriptRunResult {
        self.resume_script_session(true)
    }

    /// Resumes the currently loaded `ScriptSession` until completion, pause, or 1 step if `single_step`.
    pub fn resume_script_session(&mut self, single_step: bool) -> ScriptRunResult {
        let Some(mut session) = self.script_session.take() else {
            self.log_error("No active script session to resume.");
            return ScriptRunResult {
                completed: true,
                ..Default::default()
            };
        };
        session.paused = false;

        let mut paused_for_delay_ms = None;
        let mut paused_at_line = None;
        let max_steps = 10_000usize;
        let mut iter_count = 0usize;

        while session.cursor < session.lines.len() && iter_count < max_steps {
            iter_count += 1;
            let line_idx = session.cursor;
            let raw_line = session.lines[line_idx].clone();
            session.cursor += 1;
            session.lines_executed += 1;

            let stripped = strip_script_comment(&raw_line);
            let trimmed = stripped.trim();

            // Pure comment line (starts with `;`) -> skip without sending Enter
            if raw_line.trim_start().starts_with(';') {
                if single_step {
                    break;
                }
                continue;
            }

            // Blank line -> acts as Enter to finish an active multi-point tool or prompt
            if trimmed.is_empty() {
                if self.active_tool != ActiveTool::Select
                    || self.pending_sysvar_prompt.is_some()
                    || self.pending_tool_option_prompt.is_some()
                {
                    self.execute_command_line("");
                    session.commands_executed += 1;
                }
                if single_step {
                    break;
                }
                continue;
            }

            // Script directives
            let upper = trimmed.to_ascii_uppercase();
            if upper == "RSCRIPT" {
                if session.repeat_count < session.max_repeats {
                    session.repeat_count += 1;
                    session.cursor = 0;
                    self.log_info(format!(
                        "SCRIPT '{}': RSCRIPT restart ({}/{}).",
                        session.name, session.repeat_count, session.max_repeats
                    ));
                    if single_step {
                        break;
                    }
                    continue;
                } else {
                    let msg = format!(
                        "RSCRIPT stopped after reaching max {} iterations.",
                        session.max_repeats
                    );
                    session.errors.push(ScriptLineError {
                        line_number: line_idx + 1,
                        line_text: raw_line.clone(),
                        message: msg.clone(),
                    });
                    self.log_error(msg);
                    break;
                }
            }
            if upper == "PAUSE" {
                session.paused = true;
                paused_at_line = Some(line_idx + 1);
                self.log_info(format!(
                    "SCRIPT '{}': paused at line {}. Type RESUME to continue.",
                    session.name,
                    line_idx + 1
                ));
                break;
            }
            if let Some(delay_arg) = upper.strip_prefix("DELAY ") {
                let ms = delay_arg.trim().parse::<u64>().unwrap_or(0);
                self.log_info(format!("SCRIPT '{}': DELAY {ms} ms.", session.name));
                if single_step {
                    paused_for_delay_ms = Some(ms);
                    paused_at_line = Some(line_idx + 1);
                    break;
                }
                continue;
            }

            // Execute line tokens (supports both one-token-per-line and multi-token lines)
            let tokens = tokenize_script_line(&raw_line);
            let prev_log_len = self.command_log.len();
            for tok in tokens {
                self.execute_command_line(&tok);
                session.commands_executed += 1;
            }
            // Capture any newly emitted error log messages for per-line diagnostics
            for entry in self.command_log.iter().skip(prev_log_len) {
                if entry.kind == "error" {
                    session.errors.push(ScriptLineError {
                        line_number: line_idx + 1,
                        line_text: raw_line.clone(),
                        message: entry.text.clone(),
                    });
                }
            }

            if single_step {
                break;
            }
        }

        let completed = session.is_finished() && !session.paused;
        let result = ScriptRunResult {
            lines_executed: session.lines_executed,
            commands_executed: session.commands_executed,
            errors: session.errors.clone(),
            paused_for_delay_ms,
            paused_at_line,
            completed,
        };

        if completed {
            self.log_info(format!(
                "Script '{}' finished ({} line(s), {} command(s), {} error(s)).",
                session.name,
                result.lines_executed,
                result.commands_executed,
                result.errors.len()
            ));
        }
        // Keep session stored so user can step, resume, or inspect errors
        self.script_session = Some(session);
        result
    }
}

const SAMPLE_SCRIPTS: [SampleScript; 5] = [
    SampleScript {
        id: "floor-plan",
        name: "2-Room Floor Plan",
        description: "Creates WALLS, DOORS, and TEXT layers, draws an exterior perimeter, interior partition, door arc, and room labels.",
        source: "; Simple 2-Room Floor Plan (.scr)
CLAYER WALLS
CECOLOR 7
PLINE 0,0 120,0 120,80 0,80 C
LINE 60,0 60,30

LINE 60,50 60,80

CLAYER DOORS
CECOLOR 3
LINE 60,30 80,30

ARC 80,30 74.14,44.14 60,50
CLAYER TEXT
CECOLOR 2
TEXTSIZE 4
TEXT OFFICE A
20,40
TEXT OFFICE B
80,40
ZOOM E
",
    },
    SampleScript {
        id: "flange",
        name: "Bolted Mechanical Flange",
        description: "Draws concentric flange rings, centerlines, and 4 bolt holes using coordinates and expressions.",
        source: "; Bolted Mechanical Flange (.scr)
CLAYER GEOMETRY
CECOLOR 7
CIRCLE 0,0 40
CIRCLE 0,0 22
CIRCLE 0,0 14
CLAYER HOLES
CECOLOR 4
CIRCLE 31,0 3.5
CIRCLE -31,0 3.5
CIRCLE 0,31 3.5
CIRCLE 0,-31 3.5
CLAYER CENTER
CECOLOR 1
LINE -48,0 48,0

LINE 0,-48 0,48

ZOOM E
",
    },
    SampleScript {
        id: "title-block",
        name: "Engineering Title Block",
        description: "Draws a standard A3-proportion border frame, title strip, and project metadata labels.",
        source: "; Engineering Title Block (.scr)
CLAYER BORDER
CECOLOR 7
RECTANG 0,0 200,140
RECTANG 5,5 195,135
LINE 125,5 125,35

LINE 125,20 195,20

LINE 125,35 195,35

CLAYER TEXT
CECOLOR 2
TEXTSIZE 3.5
TEXT PROJECT: SHADOW CAD STUDIO
128,26
TEXT SCALE 1:1 | REV A
128,11
ZOOM E
",
    },
    SampleScript {
        id: "parametric-grid",
        name: "Parametric Frame & Polygons",
        description: "Uses math expressions and relative polar coordinates to build a precision mechanical grid.",
        source: "; Parametric Frame & Polygons (.scr)
CLAYER FRAME
CECOLOR 6
POLYSIDES 6
POLYGON 50,50 25
LINE 50,50 @25<0

LINE 50,50 @25<60

LINE 50,50 @25<120

LINE 50,50 @25<180

LINE 50,50 @25<240

LINE 50,50 @25<300

CIRCLE 50,50 =25*sqrt(3)/2
ZOOM E
",
    },
    SampleScript {
        id: "layer-setup",
        name: "Standard Layers & SysVars",
        description: "Configures standard CAD drafting layers and system variables (FILLETRAD, GRIDUNIT, LTSCALE, TEXTSIZE).",
        source: "; Standard Layer & System Variable Setup (.scr)
FILLETRAD 3
CHAMFERA 2.5
CHAMFERB 2.5
GRIDUNIT 10
SNAPUNIT 5
LTSCALE 1.0
TEXTSIZE 3.5
CLAYER A-WALL
CLAYER A-DOOR
CLAYER A-DIMS
CLAYER A-ANNO
CLAYER 0
CECOLOR BYLAYER
",
    },
];
