//! AST-lowering bytecode compiler and non-blocking coroutine Virtual Machine ([`MacroVm`])
//! for VZ-compatible macros.

use crate::macro_engine::ast::{
    AssignOp, AssignTarget, BinaryOp, CommandCode, CommandKeyDef, DefFile, DefOption,
    DefOptionValue, Expr, FunctionKeyLabels, MacroDef, MacroKind, PopupItemAction, PopupMenu,
    PopupMenuItem, Stmt, UnaryOp,
};
use crate::macro_engine::bridge::{
    char_to_vz_code, command_code_to_num, command_code_to_vz_keycode, vz_code_to_char,
    vz_command_label, EditorBridge,
};
use chrono::{Datelike, Local, Timelike};
use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};

/// Maximum macro subroutine call nesting depth (`VZ` 1.6 specification).
pub const MAX_CALL_DEPTH: usize = 16;

/// Base offset of user work array `pu` in the 64 KB virtual data segment.
pub const PU_WORK_ADDR: u16 = 0x0200;
/// Base offset of line-input work buffer `pw` in the 64 KB virtual data segment.
pub const PW_WORK_ADDR: u16 = 0x0600;
/// Base offset where interned string literals are allocated in the 64 KB virtual data segment.
const STRING_POOL_START: u16 = 0x1000;

/// Duration of a single `&w(1)` wait tick (~12 ms => 40 ticks = 480 ms per Tetris gravity drop).
pub const WAIT_TICK_MS: u64 = 12;

/// Execution lifecycle state of [`MacroVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmState {
    /// No macro is currently running.
    Idle,
    /// Actively executing instructions (yielded at frame step budget).
    Running,
    /// Suspended on `&w(n)` timer wait until `until`.
    WaitingTimer { until: Instant },
    /// Suspended on `!nn` pop-up menu display awaiting user selection (`r`).
    WaitingPopup { menu_id: u8, scope_id: u32 },
    /// Suspended on `&p` blocking key input awaiting next key press (`r`).
    WaitingKeyPause,
    /// Suspended on `&g(prompt)` single-line string input awaiting submission into `pw` (`r`).
    WaitingLineInput { prompt: String },
    /// Suspended on `&a(msg)` Yes/No confirmation dialog awaiting user choice (`r = 1` or `0`).
    WaitingConfirm { message: String },
    /// Current macro invocation completed cleanly (`.`, `/`, `&q`, or end of body).
    Finished,
}

/// Outcome returned when the host dispatches a selected pop-up menu item via [`MacroVm::select_popup_item`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupSelectOutcome {
    /// Pop-up closed and VM resumed (e.g. plain selection, command, or macro launch).
    Closed,
    /// Transitioned to a nested submenu (`!nn`) while remaining in [`VmState::WaitingPopup`].
    SubMenu { menu_id: u8 },
    /// Toggled a boolean editor option in-place while keeping the pop-up open.
    ToggledOption { name: String, new_value: i16 },
    /// Selected a numeric option requiring inline numeric input from the UI.
    RequestNumericInput { name: String, current_value: i16 },
}

/// Runtime error raised by [`MacroVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError {
    pub message: String,
}

impl RuntimeError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "macro runtime error: {}", self.message)
    }
}

impl std::error::Error for RuntimeError {}

/// Flattened instruction for a single compiled macro body, enabling O(1) `:A`/`>A` label jumps
/// across nested blocks and zero-overhead coroutine suspension/resumption across GUI frames.
#[derive(Debug, Clone)]
enum VmOp {
    Command(CommandCode),
    CommandCall {
        cmd: CommandCode,
        arg: Expr,
    },
    InsertString(String),
    InsertChar(char),
    PopupMenu(u8),
    Call(u8),
    CallRelative(i8),
    CallNext,
    CallLast,
    JumpMacro(u8),
    JumpRelative(i8),
    JumpNext,
    JumpTop,
    JumpLast,
    JumpLabel(char),
    Return,
    Exit,
    CheckReturn,
    EvalExpr(Expr),
    SystemFuncCall {
        name: String,
        args: Vec<Expr>,
    },
    EvalCondJumpIfZero {
        cond: Expr,
        target_pc: usize,
    },
    JumpPc(usize),
    LoopInit {
        count: Expr,
    },
    LoopEnd {
        body_start_pc: usize,
    },
    BranchSwitch {
        expr: Expr,
        case_pcs: Vec<usize>,
        end_pc: usize,
    },
    MatchSwitch {
        target: Expr,
        arm_pcs: Vec<(i16, usize)>,
        default_pc: Option<usize>,
        end_pc: usize,
    },
}

#[derive(Debug, Clone)]
struct CompiledMacro {
    id: u8,
    kind: MacroKind,
    /// Section block scope ID pairing this macro with its `* P` pop-up menu block.
    scope_id: u32,
    /// Index of the owning global/event macro definition (scopes local `nn:` subroutines).
    owner_global_idx: usize,
    ops: Vec<VmOp>,
    /// Maps local label character `'A'..'Z'` -> `(target_pc, enclosing_loop_depth)`.
    labels: HashMap<char, (usize, usize)>,
}

impl CompiledMacro {
    fn compile(def: &MacroDef, owner_global_idx: usize) -> Self {
        let mut compiler = MacroCompiler {
            ops: Vec::new(),
            labels: HashMap::new(),
            loop_depth: 0,
        };
        compiler.lower_stmts(&def.body);
        Self {
            id: def.id,
            kind: def.kind.clone(),
            scope_id: def.scope_id,
            owner_global_idx,
            ops: compiler.ops,
            labels: compiler.labels,
        }
    }
}

struct MacroCompiler {
    ops: Vec<VmOp>,
    labels: HashMap<char, (usize, usize)>,
    loop_depth: usize,
}

impl MacroCompiler {
    fn lower_stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.lower_stmt(stmt);
        }
    }

    fn lower_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Command(c) => self.ops.push(VmOp::Command(*c)),
            Stmt::CommandCall { cmd, arg } => self.ops.push(VmOp::CommandCall {
                cmd: *cmd,
                arg: arg.clone(),
            }),
            Stmt::InsertString(s) => self.ops.push(VmOp::InsertString(s.clone())),
            Stmt::InsertChar(c) => self.ops.push(VmOp::InsertChar(*c)),
            Stmt::Label(ch) => {
                self.labels
                    .insert(ch.to_ascii_uppercase(), (self.ops.len(), self.loop_depth));
            }
            Stmt::PopupMenu(id) => self.ops.push(VmOp::PopupMenu(*id)),
            Stmt::Call(id) => self.ops.push(VmOp::Call(*id)),
            Stmt::CallRelative(rel) => self.ops.push(VmOp::CallRelative(*rel)),
            Stmt::CallNext => self.ops.push(VmOp::CallNext),
            Stmt::CallLast => self.ops.push(VmOp::CallLast),
            Stmt::JumpMacro(id) => self.ops.push(VmOp::JumpMacro(*id)),
            Stmt::JumpRelative(rel) => self.ops.push(VmOp::JumpRelative(*rel)),
            Stmt::JumpNext => self.ops.push(VmOp::JumpNext),
            Stmt::JumpLabel(ch) => self.ops.push(VmOp::JumpLabel(ch.to_ascii_uppercase())),
            Stmt::JumpTop => self.ops.push(VmOp::JumpTop),
            Stmt::JumpLast => self.ops.push(VmOp::JumpLast),
            Stmt::Return => self.ops.push(VmOp::Return),
            Stmt::Exit => self.ops.push(VmOp::Exit),
            Stmt::CheckReturn => self.ops.push(VmOp::CheckReturn),
            Stmt::Block(inner) => self.lower_stmts(inner),
            Stmt::EvalExpr(expr) => self.ops.push(VmOp::EvalExpr(expr.clone())),
            Stmt::SystemFuncCall { name, args } => self.ops.push(VmOp::SystemFuncCall {
                name: name.clone(),
                args: args.clone(),
            }),
            Stmt::Condition {
                cond,
                then_branch,
                else_branch,
            } => {
                let jz_idx = self.ops.len();
                self.ops.push(VmOp::EvalCondJumpIfZero {
                    cond: cond.clone(),
                    target_pc: usize::MAX,
                });
                self.lower_stmts(then_branch);

                if let Some(else_stmts) = else_branch {
                    let jmp_end_idx = self.ops.len();
                    self.ops.push(VmOp::JumpPc(usize::MAX));
                    let else_pc = self.ops.len();
                    if let VmOp::EvalCondJumpIfZero { target_pc, .. } = &mut self.ops[jz_idx] {
                        *target_pc = else_pc;
                    }
                    self.lower_stmts(else_stmts);
                    let end_pc = self.ops.len();
                    if let VmOp::JumpPc(target) = &mut self.ops[jmp_end_idx] {
                        *target = end_pc;
                    }
                } else {
                    let end_pc = self.ops.len();
                    if let VmOp::EvalCondJumpIfZero { target_pc, .. } = &mut self.ops[jz_idx] {
                        *target_pc = end_pc;
                    }
                }
            }
            Stmt::Loop { count, body } => {
                self.ops.push(VmOp::LoopInit {
                    count: count.clone(),
                });
                let body_start_pc = self.ops.len();
                self.loop_depth += 1;
                self.lower_stmts(body);
                self.loop_depth -= 1;
                self.ops.push(VmOp::LoopEnd { body_start_pc });
            }
            Stmt::BranchSwitch { expr, cases } => {
                let sw_idx = self.ops.len();
                self.ops.push(VmOp::BranchSwitch {
                    expr: expr.clone(),
                    case_pcs: Vec::new(),
                    end_pc: usize::MAX,
                });
                let mut case_pcs = Vec::with_capacity(cases.len());
                let mut end_jumps = Vec::with_capacity(cases.len());
                for case_stmts in cases {
                    case_pcs.push(self.ops.len());
                    self.lower_stmts(case_stmts);
                    end_jumps.push(self.ops.len());
                    self.ops.push(VmOp::JumpPc(usize::MAX));
                }
                let end_pc = self.ops.len();
                for j_idx in end_jumps {
                    if let VmOp::JumpPc(target) = &mut self.ops[j_idx] {
                        *target = end_pc;
                    }
                }
                if let VmOp::BranchSwitch {
                    case_pcs: slot_cases,
                    end_pc: slot_end,
                    ..
                } = &mut self.ops[sw_idx]
                {
                    *slot_cases = case_pcs;
                    *slot_end = end_pc;
                }
            }
            Stmt::MatchSwitch {
                target,
                branches,
                default,
            } => {
                let sw_idx = self.ops.len();
                self.ops.push(VmOp::MatchSwitch {
                    target: target.clone(),
                    arm_pcs: Vec::new(),
                    default_pc: None,
                    end_pc: usize::MAX,
                });
                let mut arm_pcs = Vec::with_capacity(branches.len());
                let mut end_jumps = Vec::new();
                for (ch, arm_stmts) in branches {
                    let arm_pc = self.ops.len();
                    arm_pcs.push((char_to_vz_code(*ch), arm_pc));
                    self.lower_stmts(arm_stmts);
                    end_jumps.push(self.ops.len());
                    self.ops.push(VmOp::JumpPc(usize::MAX));
                }
                let default_pc = if let Some(def_stmts) = default {
                    let d_pc = self.ops.len();
                    self.lower_stmts(def_stmts);
                    Some(d_pc)
                } else {
                    None
                };
                let end_pc = self.ops.len();
                for j_idx in end_jumps {
                    if let VmOp::JumpPc(target) = &mut self.ops[j_idx] {
                        *target = end_pc;
                    }
                }
                if let VmOp::MatchSwitch {
                    arm_pcs: slot_arms,
                    default_pc: slot_def,
                    end_pc: slot_end,
                    ..
                } = &mut self.ops[sw_idx]
                {
                    *slot_arms = arm_pcs;
                    *slot_def = default_pc;
                    *slot_end = end_pc;
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum LoopCounter {
    Infinite,
    Remaining(u16),
}

#[derive(Debug, Clone)]
struct CallFrame {
    macro_idx: usize,
    pc: usize,
    loop_counters: Vec<LoopCounter>,
}

/// VZ-compatible Macro Virtual Machine.
pub struct MacroVm {
    macros: Vec<CompiledMacro>,
    raw_macros: Vec<MacroDef>,
    menus: Vec<PopupMenu>,
    /// Monotonically increasing scope offset so multiple loaded `.DEF` files never collide.
    next_scope_base: u32,
    /// Case-insensitive general, register, and option variables (`a`..`y`, `aa`..`yy`, `ax`..`di`, etc.).
    vars: HashMap<String, i16>,
    /// Return value register `r`.
    reg_r: i16,
    /// Internal condition register initialized to `s` on macro launch and updated by `(expr)`.
    internal_reg: i16,
    /// Last executed basic command number `cm`.
    last_cmd_num: i16,
    /// 16-bit PRNG state `rn` (`&r`).
    rng_seed: u16,
    /// User/system variable save stack (`mr[`, `du]`).
    user_stack: Vec<i16>,
    /// Subroutine call stack (maximum [`MAX_CALL_DEPTH`] = 16 frames).
    call_stack: Vec<CallFrame>,
    /// 64 KB virtual data segment supporting `p.i`, `q..i`, `&f`, `&m("%s")`, `pu`, and `pw`.
    memory: Vec<u8>,
    next_str_offset: u16,
    string_pool: HashMap<String, u16>,
    /// Loaded `* C` command key definitions in declaration order.
    command_keys: Vec<CommandKeyDef>,
    /// Lookup map from VZ command number (`0..=98`) to `* C` display label.
    command_labels: HashMap<u8, String>,
    /// Loaded `* F` function key bar labels (normal & Shift rows).
    function_keys: Option<FunctionKeyLabels>,
    /// Loaded `* O` initial option definitions.
    loaded_options: Vec<DefOption>,
    state: VmState,
}

impl Default for MacroVm {
    fn default() -> Self {
        Self::new()
    }
}

impl MacroVm {
    pub fn new() -> Self {
        Self {
            macros: Vec::new(),
            raw_macros: Vec::new(),
            menus: Vec::new(),
            next_scope_base: 0,
            vars: HashMap::new(),
            reg_r: 0,
            internal_reg: 0,
            last_cmd_num: 0,
            rng_seed: 0x5A3C,
            user_stack: Vec::new(),
            call_stack: Vec::new(),
            memory: vec![0u8; 65536],
            next_str_offset: STRING_POOL_START,
            string_pool: HashMap::new(),
            command_keys: Vec::new(),
            command_labels: HashMap::new(),
            function_keys: None,
            loaded_options: Vec::new(),
            state: VmState::Idle,
        }
    }

    pub fn state(&self) -> &VmState {
        &self.state
    }

    pub fn is_active(&self) -> bool {
        !matches!(self.state, VmState::Idle | VmState::Finished)
    }

    pub fn macros(&self) -> &[MacroDef] {
        &self.raw_macros
    }

    pub fn menus(&self) -> &[PopupMenu] {
        &self.menus
    }

    pub fn command_keys(&self) -> &[CommandKeyDef] {
        &self.command_keys
    }

    pub fn command_label(&self, cmd_num: u8) -> Option<&str> {
        self.command_labels.get(&cmd_num).map(String::as_str)
    }

    /// Return two-stroke prefix keys declared on command `00` in `* C` (e.g. `["^Q", "^K", "[ESC]"]`).
    pub fn two_stroke_prefixes(&self) -> Vec<&str> {
        self.command_keys
            .iter()
            .filter(|c| c.cmd_num == 0)
            .flat_map(|c| c.keys.iter().map(String::as_str))
            .collect()
    }

    /// Look up a `* C` command number (`1..=98`) bound to `key_spec` (case-insensitive, last definition wins).
    pub fn find_command_for_key(&self, key_spec: &str) -> Option<u8> {
        self.command_keys.iter().rev().find_map(|c| {
            if c.cmd_num > 0 && c.keys.iter().any(|k| k.eq_ignore_ascii_case(key_spec)) {
                Some(c.cmd_num)
            } else {
                None
            }
        })
    }

    pub fn function_key_labels(&self) -> Option<&FunctionKeyLabels> {
        self.function_keys.as_ref()
    }

    pub fn loaded_options(&self) -> &[DefOption] {
        &self.loaded_options
    }

    /// Return the section scope ID of the active popup or currently executing macro frame.
    pub fn active_scope_id(&self) -> Option<u32> {
        if let VmState::WaitingPopup { scope_id, .. } = self.state {
            return Some(scope_id);
        }
        self.call_stack
            .last()
            .and_then(|f| self.macros.get(f.macro_idx))
            .map(|m| m.scope_id)
    }

    /// Return the title of the currently executing global macro (used as fallback popup title).
    pub fn active_macro_title(&self) -> Option<&str> {
        for frame in self.call_stack.iter().rev() {
            if let Some(m) = self.macros.get(frame.macro_idx) {
                if let MacroKind::Global { title, .. } = &m.kind {
                    if !title.is_empty() {
                        return Some(title.as_str());
                    }
                }
            }
        }
        None
    }

    /// Find a pop-up menu with `id`, prioritizing `scope_id` before falling back to other scopes.
    pub fn find_menu_in_scope(&self, id: u8, scope_id: u32) -> Option<&PopupMenu> {
        self.menus
            .iter()
            .rev()
            .find(|m| m.id == id && m.scope_id == scope_id)
            .or_else(|| self.menus.iter().rev().find(|m| m.id == id))
    }

    /// Find the pop-up menu with `id`, prioritizing the currently executing macro's section scope.
    pub fn find_menu(&self, id: u8) -> Option<&PopupMenu> {
        if let Some(scope_id) = self.active_scope_id() {
            self.find_menu_in_scope(id, scope_id)
        } else {
            self.menus.iter().rev().find(|m| m.id == id)
        }
    }

    /// Build the dynamic `!99` macro menu listing all loaded titled global macros.
    pub fn build_dynamic_macro_menu(&self) -> PopupMenu {
        let mut items = Vec::new();
        for m in &self.raw_macros {
            if let MacroKind::Global { keys, title } = &m.kind {
                if !title.is_empty() {
                    let display = if let Some(first_key) = keys.first() {
                        format!("{:<26} {}", title, first_key)
                    } else {
                        title.clone()
                    };
                    items.push(PopupMenuItem {
                        label: Some(display),
                        action: PopupItemAction::Macro(m.id),
                    });
                }
            }
        }
        let count = items.len() as u16;
        PopupMenu {
            id: 99,
            title: "【マクロメニュー】".to_string(),
            width: 42,
            item_count: count,
            value_width: None,
            display_only: false,
            items,
            scope_id: 0,
        }
    }

    /// Resolve a pop-up menu for display (`!99` builds the dynamic macro list; others use scope lookup).
    pub fn resolve_popup_menu(&self, menu_id: u8, scope_id: u32) -> Option<PopupMenu> {
        if menu_id == 99 {
            Some(self.build_dynamic_macro_menu())
        } else {
            self.find_menu_in_scope(menu_id, scope_id).cloned()
        }
    }

    /// Format a pop-up menu item's display label, filling in omitted `#nn` / `&nn` / `!nn` labels
    /// and expanding `$var` placeholders.
    pub fn format_popup_item_label(
        &self,
        item: &PopupMenuItem,
        scope_id: u32,
        bridge: &dyn EditorBridge,
    ) -> String {
        let raw = if let Some(ref lbl) = item.label {
            lbl.clone()
        } else {
            match &item.action {
                PopupItemAction::Command(cmd) => {
                    let num = command_code_to_num(*cmd);
                    self.command_labels
                        .get(&num)
                        .cloned()
                        .or_else(|| vz_command_label(*cmd).map(str::to_string))
                        .unwrap_or_else(|| format!("#{:02}", num))
                }
                PopupItemAction::Macro(id) => self
                    .raw_macros
                    .iter()
                    .rev()
                    .find(|m| m.id == *id && matches!(m.kind, MacroKind::Global { .. }))
                    .and_then(|m| match &m.kind {
                        MacroKind::Global { title, .. } if !title.is_empty() => {
                            Some(title.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| format!("&{:02}", id)),
                PopupItemAction::SubMenu(id) => self
                    .find_menu_in_scope(*id, scope_id)
                    .filter(|m| !m.title.is_empty())
                    .map(|m| m.title.clone())
                    .unwrap_or_else(|| format!("!{:02}", id)),
                PopupItemAction::Option(opt) => opt.clone(),
                PopupItemAction::None => String::new(),
            }
        };
        self.expand_label_vars(&raw, bridge)
    }

    /// Returns `true` if `opt_name` is a numeric VZ option (prompt for number instead of bool toggle).
    pub fn is_numeric_option(opt_name: &str) -> bool {
        matches!(
            opt_name.to_ascii_lowercase().as_str(),
            "we" | "wd"
                | "pg"
                | "tc"
                | "ht"
                | "ta"
                | "tb"
                | "rs"
                | "wl"
                | "lc"
                | "ci"
                | "co"
                | "fw"
                | "fv"
                | "fs"
                | "fo"
                | "bt"
                | "bq"
                | "bf"
                | "bo"
                | "bm"
                | "ba"
                | "hs"
                | "hf"
                | "hx"
                | "ha"
                | "bl"
                | "bc"
                | "bu"
                | "gv"
                | "em"
                | "sw"
                | "ft"
        )
    }

    /// Returns `true` if any loaded global macro has a trigger key starting with `prefix` (e.g. `"[ESC]"`).
    pub fn has_macro_with_key_prefix(&self, prefix: &str) -> bool {
        let prefix_upper = prefix.to_ascii_uppercase();
        self.macros.iter().any(|m| {
            matches!(
                &m.kind,
                MacroKind::Global { keys, .. }
                    if keys.iter().any(|k| k.to_ascii_uppercase().starts_with(&prefix_upper))
            )
        })
    }

    /// Load all `* C` command keys/labels, `* F` function key labels, `* M` macros,
    /// `* P` pop-up menus, and `* O` initial options from a parsed [`DefFile`] into this VM.
    pub fn load_def_file(&mut self, def: &DefFile) {
        for ck in &def.command_keys {
            if let Some(ref lbl) = ck.label {
                self.command_labels.insert(ck.cmd_num, lbl.clone());
            }
            self.command_keys.push(ck.clone());
        }
        if let Some(ref fkeys) = def.function_keys {
            self.function_keys = Some(fkeys.clone());
        }
        for opt in &def.options {
            let key = opt.name.to_ascii_lowercase();
            let val = match opt.value {
                DefOptionValue::Flag(b) => i16::from(b),
                DefOptionValue::Number(n) => n,
            };
            self.vars.insert(key.clone(), val);
            if key == "ta" {
                self.vars.insert("ht".to_string(), val.clamp(1, 32));
            } else if key == "wd" {
                self.vars.insert("we".to_string(), val.clamp(2, 250));
            }
            self.loaded_options.push(opt.clone());
        }

        let scope_base = self.next_scope_base;
        let mut max_local_scope = 0u32;
        let mut current_owner = self.macros.len();
        for m in &def.macros {
            max_local_scope = max_local_scope.max(m.scope_id);
            let mut remapped = m.clone();
            remapped.scope_id = scope_base + m.scope_id;
            let next_idx = self.macros.len();
            if !matches!(remapped.kind, MacroKind::Local) {
                current_owner = next_idx;
            }
            let compiled = CompiledMacro::compile(&remapped, current_owner);
            self.macros.push(compiled);
            self.raw_macros.push(remapped);
        }
        for menu in &def.menus {
            max_local_scope = max_local_scope.max(menu.scope_id);
            let mut remapped = menu.clone();
            remapped.scope_id = scope_base + menu.scope_id;
            self.menus.push(remapped);
        }
        self.next_scope_base = scope_base + max_local_scope + 1;
    }

    /// Apply `* O` options from `def` onto `bridge` (synchronizing `Ta` -> `ht`, `Dl`, `Dc`,
    /// `Dt`, `De`, `Ei`, `RO` -> `ro`, etc. into the host editor).
    pub fn apply_def_options_to_bridge(&mut self, def: &DefFile, bridge: &mut dyn EditorBridge) {
        for opt in &def.options {
            let key = opt.name.to_ascii_lowercase();
            let val = match opt.value {
                DefOptionValue::Flag(b) => i16::from(b),
                DefOptionValue::Number(n) => n,
            };
            match key.as_str() {
                "ta" => self.set_var("ht", val, bridge),
                "dl" => self.set_var("dl", val, bridge),
                "dc" => self.set_var("dc", val, bridge),
                "dt" => self.set_var("dt", val, bridge),
                "de" => self.set_var("de", val, bridge),
                "ei" => self.set_var("ei", val, bridge),
                "ro" => self.set_var("ro", val, bridge),
                "wd" | "we" => self.set_var("we", val, bridge),
                _ => {
                    self.vars.insert(key, val);
                }
            }
        }
    }

    /// Load a [`DefFile`] and immediately apply its `* O` options to `bridge`.
    pub fn load_def_file_with_bridge(&mut self, def: &DefFile, bridge: &mut dyn EditorBridge) {
        self.load_def_file(def);
        self.apply_def_options_to_bridge(def, bridge);
    }

    /// Load a standalone slice of statements as a temporary macro `#90` and prepare it for execution.
    pub fn launch_inline_stmts(&mut self, stmts: Vec<Stmt>, system_mode: i16) {
        let def = MacroDef {
            id: 90,
            kind: MacroKind::Global {
                keys: Vec::new(),
                title: "inline".to_string(),
            },
            body: stmts,
            scope_id: 0,
        };
        let idx = self.macros.len();
        self.macros.push(CompiledMacro::compile(&def, idx));
        self.raw_macros.push(def);
        self.start_at_index(idx, system_mode);
    }

    /// Launch a macro by numeric ID (preferring the most recently loaded Global macro with `id`).
    pub fn launch_macro_by_id(&mut self, id: u8, system_mode: i16) -> bool {
        let idx = self
            .macros
            .iter()
            .enumerate()
            .rev()
            .find(|(_, m)| m.id == id && matches!(m.kind, MacroKind::Global { .. }))
            .or_else(|| self.macros.iter().enumerate().rev().find(|(_, m)| m.id == id))
            .map(|(i, _)| i);

        if let Some(i) = idx {
            self.start_at_index(i, system_mode);
            true
        } else {
            false
        }
    }

    /// Launch a macro by CLI `+Name` or `+Number` selector (case-insensitive title or numeric ID).
    pub fn launch_macro_by_selector(&mut self, selector: &str, system_mode: i16) -> bool {
        let trimmed = selector.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Ok(id) = trimmed.parse::<u8>() {
            if self.launch_macro_by_id(id, system_mode) {
                return true;
            }
        }

        // 1. Exact case-insensitive title match on Global macros
        if let Some((idx, _)) = self.macros.iter().enumerate().rev().find(|(_, m)| {
            matches!(&m.kind, MacroKind::Global { title, .. } if title.eq_ignore_ascii_case(trimmed))
        }) {
            self.start_at_index(idx, system_mode);
            return true;
        }

        // 2. Substring match on Global macro titles
        let needle_lower = trimmed.to_lowercase();
        if let Some((idx, _)) = self.macros.iter().enumerate().rev().find(|(_, m)| {
            matches!(&m.kind, MacroKind::Global { title, .. } if title.to_lowercase().contains(&needle_lower))
        }) {
            self.start_at_index(idx, system_mode);
            return true;
        }

        false
    }

    /// Find and launch a global macro matching a normalized VZ key descriptor (e.g. `"^[HELP]"`, `"^KZ"`, `"[ESC]H"`).
    pub fn launch_macro_by_key(&mut self, key_spec: &str, system_mode: i16) -> bool {
        if let Some((idx, _)) = self.macros.iter().enumerate().rev().find(|(_, m)| {
            matches!(
                &m.kind,
                MacroKind::Global { keys, .. }
                    if keys.iter().any(|k| k.eq_ignore_ascii_case(key_spec))
            )
        }) {
            self.start_at_index(idx, system_mode);
            true
        } else {
            false
        }
    }

    fn start_at_index(&mut self, macro_idx: usize, system_mode: i16) {
        self.call_stack.clear();
        self.call_stack.push(CallFrame {
            macro_idx,
            pc: 0,
            loop_counters: Vec::new(),
        });
        self.internal_reg = system_mode;
        self.state = VmState::Running;
    }

    /// Abort any currently running or suspended macro immediately.
    pub fn abort(&mut self) {
        self.call_stack.clear();
        self.state = VmState::Idle;
    }

    /// Resume from [`VmState::WaitingPopup`] after the user selects an item (`0..N-1`) or cancels (`-1`).
    pub fn resume_popup(&mut self, selection: i16) {
        if matches!(self.state, VmState::WaitingPopup { .. }) {
            self.reg_r = selection;
            self.internal_reg = selection;
            self.state = VmState::Running;
        }
    }

    /// Dispatch the [`PopupItemAction`] bound to `menu.items[selected_idx]`.
    pub fn select_popup_item(
        &mut self,
        menu: &PopupMenu,
        selected_idx: usize,
        bridge: &mut dyn EditorBridge,
    ) -> PopupSelectOutcome {
        if !matches!(self.state, VmState::WaitingPopup { .. }) {
            return PopupSelectOutcome::Closed;
        }
        if menu.display_only {
            self.resume_popup(0);
            return PopupSelectOutcome::Closed;
        }
        let Some(item) = menu.items.get(selected_idx) else {
            self.resume_popup(-1);
            return PopupSelectOutcome::Closed;
        };

        match &item.action {
            PopupItemAction::None => {
                self.resume_popup(selected_idx as i16);
                PopupSelectOutcome::Closed
            }
            PopupItemAction::SubMenu(sub_id) => {
                let target_scope = if menu.scope_id != 0 {
                    menu.scope_id
                } else {
                    self.active_scope_id().unwrap_or(0)
                };
                self.state = VmState::WaitingPopup {
                    menu_id: *sub_id,
                    scope_id: target_scope,
                };
                PopupSelectOutcome::SubMenu { menu_id: *sub_id }
            }
            PopupItemAction::Command(cmd) => {
                self.last_cmd_num = command_code_to_num(*cmd) as i16;
                let res = bridge.execute_command(*cmd);
                self.resume_popup(res);
                PopupSelectOutcome::Closed
            }
            PopupItemAction::Macro(macro_id) => {
                self.reg_r = selected_idx as i16;
                self.internal_reg = bridge.get_system_mode();
                self.state = VmState::Running;
                let target_idx = self
                    .macros
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, m)| m.id == *macro_id && matches!(m.kind, MacroKind::Global { .. }))
                    .or_else(|| {
                        self.macros
                            .iter()
                            .enumerate()
                            .rev()
                            .find(|(_, m)| m.id == *macro_id)
                    })
                    .map(|(i, _)| i);
                if let Some(idx) = target_idx {
                    let _ = self.push_call_frame(idx);
                }
                PopupSelectOutcome::Closed
            }
            PopupItemAction::Option(opt_name) => {
                let cur = self.get_var(opt_name, bridge);
                if Self::is_numeric_option(opt_name) {
                    PopupSelectOutcome::RequestNumericInput {
                        name: opt_name.clone(),
                        current_value: cur,
                    }
                } else {
                    let next = if cur == 0 { 1 } else { 0 };
                    self.set_var(opt_name, next, bridge);
                    PopupSelectOutcome::ToggledOption {
                        name: opt_name.clone(),
                        new_value: next,
                    }
                }
            }
        }
    }

    /// Resume from [`VmState::WaitingKeyPause`] (`&p`) with a VZ 16-bit keycode
    /// (normalizing raw BIOS/control keycodes into VZ command keycodes like `0x0103` for ESC).
    pub fn resume_key_pause(&mut self, key_code: i16) {
        if self.state == VmState::WaitingKeyPause {
            let normalized = raw_vz_key_to_command_keycode(key_code);
            self.reg_r = normalized;
            self.internal_reg = normalized;
            self.state = VmState::Running;
        }
    }

    /// Resume from [`VmState::WaitingLineInput`] (`&g`) with submitted text (written to `pw`,
    /// setting `r` to character count >= 0) or `None` on ESC cancel (`r = -1`).
    pub fn resume_line_input(&mut self, text: Option<&str>) {
        if matches!(self.state, VmState::WaitingLineInput { .. }) {
            match text {
                Some(s) => {
                    self.write_cstring_sjis(PW_WORK_ADDR, s);
                    let len = s.chars().count().min(i16::MAX as usize) as i16;
                    self.reg_r = len;
                    self.internal_reg = len;
                }
                None => {
                    self.reg_r = -1;
                    self.internal_reg = -1;
                }
            }
            self.state = VmState::Running;
        }
    }

    /// Resume from [`VmState::WaitingConfirm`] (`&a`) with `confirmed` (`true` => `r = 1`, `false` => `r = 0`).
    pub fn resume_confirm(&mut self, confirmed: bool) {
        if matches!(self.state, VmState::WaitingConfirm { .. }) {
            let val = i16::from(confirmed);
            self.reg_r = val;
            self.internal_reg = val;
            self.state = VmState::Running;
        }
    }

    /// Immediately expire an active [`VmState::WaitingTimer`] (useful for fast deterministic tests).
    pub fn force_expire_timer(&mut self) {
        if matches!(self.state, VmState::WaitingTimer { .. }) {
            self.state = VmState::Running;
        }
    }

    /// Read a variable's current 16-bit value (for tests and `$var` display interpolation).
    pub fn get_var(&mut self, name: &str, bridge: &mut dyn EditorBridge) -> i16 {
        let key = name.to_ascii_lowercase();
        match key.as_str() {
            "r" => self.reg_r,
            "s" => bridge.get_system_mode(),
            "cd" => bridge.get_cursor_char_info().0,
            "ct" => bridge.get_cursor_char_info().1,
            "ck" => bridge.get_cursor_char_info().2,
            "ln" | "ld" => bridge.get_logical_pos().0 as i16,
            "cl" => bridge.get_logical_pos().1 as i16,
            "cp" => bridge.get_logical_pos().2 as i16,
            "lx" | "kx" => bridge.get_screen_pos().0 as i16,
            "ly" | "ky" => bridge.get_screen_pos().1 as i16,
            "wx" => bridge.get_window_size().0 as i16,
            "wy" => bridge.get_window_size().1 as i16,
            "we" | "wd" => self
                .vars
                .get("we")
                .copied()
                .unwrap_or(bridge.get_window_size().2 as i16),
            "wn" => bridge.get_buffer_info().0 as i16,
            "wc" => bridge.get_buffer_info().1 as i16,
            "wt" => bridge
                .get_split_mode()
                .unwrap_or_else(|| *self.vars.get("wt").unwrap_or(&0)),
            "tc" => 20,
            "mb" => bridge.get_block_mode(),
            "mi" => bridge.get_insert_mode(),
            "mr" => bridge.get_dirty_flag(),
            "ei" => i16::from(bridge.get_auto_indent()),
            "ek" => i16::from(bridge.get_paste_advance()),
            "dc" => bridge
                .get_show_newline()
                .map(i16::from)
                .unwrap_or_else(|| *self.vars.get("dc").unwrap_or(&0)),
            "dt" => bridge
                .get_show_whitespace()
                .map(i16::from)
                .unwrap_or_else(|| *self.vars.get("dt").unwrap_or(&0)),
            "dl" => bridge
                .get_show_line_numbers()
                .map(i16::from)
                .unwrap_or_else(|| *self.vars.get("dl").unwrap_or(&1)),
            "de" => bridge
                .get_show_eof()
                .map(i16::from)
                .unwrap_or_else(|| *self.vars.get("de").unwrap_or(&1)),
            "ro" => bridge
                .get_read_only()
                .map(i16::from)
                .unwrap_or_else(|| *self.vars.get("ro").unwrap_or(&0)),
            "ht" => bridge.get_tab_width(),
            "cm" => self.last_cmd_num,
            "rn" => self.rng_seed as i16,
            "sp" => self.user_stack.len() as i16,
            "pu" => PU_WORK_ADDR as i16,
            "pw" => PW_WORK_ADDR as i16,
            _ => *self.vars.get(&key).unwrap_or(&0),
        }
    }

    /// Set a variable's 16-bit value, synchronizing writable system/option variables with `bridge`.
    pub fn set_var(&mut self, name: &str, val: i16, bridge: &mut dyn EditorBridge) {
        let key = name.to_ascii_lowercase();
        match key.as_str() {
            "r" => self.reg_r = val,
            "lx" | "kx" => bridge.locate_x(val.max(0) as usize),
            "mb" => bridge.set_block_mode(val),
            "mi" => bridge.set_insert_mode(val),
            "mr" => bridge.set_dirty_flag(val),
            "ei" => bridge.set_auto_indent(val != 0),
            "ek" => bridge.set_paste_advance(val != 0),
            "dc" => {
                self.vars.insert(key, i16::from(val != 0));
                bridge.set_show_newline(val != 0);
            }
            "dt" => {
                self.vars.insert(key, i16::from(val != 0));
                bridge.set_show_whitespace(val != 0);
            }
            "dl" => {
                self.vars.insert(key, i16::from(val != 0));
                bridge.set_show_line_numbers(val != 0);
            }
            "de" => {
                self.vars.insert(key, i16::from(val != 0));
                bridge.set_show_eof(val != 0);
            }
            "ro" => {
                self.vars.insert(key, i16::from(val != 0));
                bridge.set_read_only(val != 0);
            }
            "we" | "wd" => {
                self.vars.insert("we".to_string(), val.clamp(2, 250));
            }
            "ht" => bridge.set_tab_width(val),
            "cm" => self.last_cmd_num = val,
            "rn" => {
                self.rng_seed = if val == 0 { 1 } else { val as u16 };
            }
            _ => {
                self.vars.insert(key, val);
            }
        }
    }

    /// Read a raw variable stored in VM memory without querying an [`EditorBridge`] (for menu `$var` expansion).
    pub fn peek_cached_var(&self, name: &str) -> Option<i16> {
        let key = name.to_ascii_lowercase();
        if key == "r" {
            Some(self.reg_r)
        } else if key == "rn" {
            Some(self.rng_seed as i16)
        } else {
            self.vars.get(&key).copied()
        }
    }

    /// Expand `$var` placeholders (such as `[$pp]` or `($ht)`) in a menu or dialog label string.
    pub fn expand_label_vars(&self, label: &str, bridge: &dyn EditorBridge) -> String {
        let mut out = String::with_capacity(label.len());
        let mut chars = label.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '$' {
                match chars.peek().copied() {
                    Some(d) if ('0'..='7').contains(&d) || d == '!' => {
                        // VZ display color attribute prefix `$0`..`$7`, `$!`: strip visual control code
                        chars.next();
                    }
                    Some(ch) if ch.is_ascii_alphabetic() => {
                        let mut name = String::new();
                        name.push(chars.next().unwrap());
                        if let Some(&ch2) = chars.peek() {
                            if ch2.is_ascii_alphabetic() && name.len() < 2 {
                                name.push(chars.next().unwrap());
                            }
                        }
                        let lower = name.to_ascii_lowercase();
                        match lower.as_str() {
                            "ht" => out.push_str(&bridge.get_tab_width().to_string()),
                            "we" | "wd" => out.push_str(&bridge.get_window_size().2.to_string()),
                            "ef" | "em" => out.push('0'),
                            "ab" | "bm" => {}
                            _ => {
                                if let Some(v) = self.peek_cached_var(&lower) {
                                    // If `v` looks like a string pointer into our string pool, decode string!
                                    let addr = v as u16;
                                    if addr >= PU_WORK_ADDR && (addr as usize) < self.memory.len() {
                                        let s = self.read_cstring_sjis(addr, None);
                                        if !s.is_empty() {
                                            out.push_str(&s);
                                            continue;
                                        }
                                    }
                                    out.push_str(&v.to_string());
                                }
                            }
                        }
                    }
                    _ => out.push('$'),
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Execute up to `max_steps` VM operations before yielding back to the host event loop.
    pub fn run_steps(
        &mut self,
        bridge: &mut dyn EditorBridge,
        max_steps: usize,
    ) -> Result<VmState, RuntimeError> {
        match self.state {
            VmState::Idle | VmState::Finished => return Ok(self.state.clone()),
            VmState::WaitingTimer { until } => {
                if Instant::now() >= until {
                    self.state = VmState::Running;
                } else {
                    return Ok(self.state.clone());
                }
            }
            VmState::WaitingPopup { .. }
            | VmState::WaitingLineInput { .. }
            | VmState::WaitingConfirm { .. } => return Ok(self.state.clone()),
            VmState::WaitingKeyPause => {
                let k = bridge.poll_key();
                if k != 0 {
                    self.resume_key_pause(k);
                } else {
                    return Ok(VmState::WaitingKeyPause);
                }
            }
            VmState::Running => {}
        }

        let budget = max_steps.max(1);
        for _ in 0..budget {
            if self.call_stack.is_empty() {
                self.state = VmState::Finished;
                bridge.set_silent(false);
                return Ok(VmState::Finished);
            }

            let (macro_idx, pc) = {
                let top = self.call_stack.last().unwrap();
                (top.macro_idx, top.pc)
            };

            if pc >= self.macros[macro_idx].ops.len() {
                self.call_stack.pop();
                if self.call_stack.is_empty() {
                    self.state = VmState::Finished;
                    bridge.set_silent(false);
                    return Ok(VmState::Finished);
                }
                continue;
            }

            // Advance PC prior to executing op so branches/yields leave PC at the exact next op
            self.call_stack.last_mut().unwrap().pc += 1;
            let op = self.macros[macro_idx].ops[pc].clone();

            match op {
                VmOp::Command(cmd) => {
                    self.last_cmd_num = command_code_to_num(cmd) as i16;
                    let r = bridge.execute_command(cmd);
                    self.reg_r = r;
                }
                VmOp::CommandCall { cmd, arg } => {
                    let val = self.eval_expr(&arg, bridge)?;
                    self.last_cmd_num = command_code_to_num(cmd) as i16;
                    let r = bridge.execute_command_with_arg(cmd, val);
                    self.reg_r = r;
                }
                VmOp::InsertString(s) => {
                    bridge.output_str(&s);
                }
                VmOp::InsertChar(ch) => {
                    bridge.output_char(ch);
                }
                VmOp::PopupMenu(menu_id) => {
                    bridge.set_silent(false);
                    let scope_id = self.macros[macro_idx].scope_id;
                    self.state = VmState::WaitingPopup { menu_id, scope_id };
                    return Ok(self.state.clone());
                }
                VmOp::Call(target_id) => {
                    let target_idx = self.resolve_macro_id(macro_idx, target_id).ok_or_else(|| {
                        RuntimeError::new(format!("undefined macro #{target_id} in '&{target_id:02}'"))
                    })?;
                    self.push_call_frame(target_idx)?;
                }
                VmOp::CallRelative(offset) => {
                    let target_idx =
                        self.resolve_relative_macro(macro_idx, offset).ok_or_else(|| {
                            RuntimeError::new(format!("invalid relative macro call '&{offset:+}'"))
                        })?;
                    self.push_call_frame(target_idx)?;
                }
                VmOp::CallNext => {
                    let target_idx = macro_idx + 1;
                    if target_idx >= self.macros.len() {
                        return Err(RuntimeError::new("call next '&>' past end of macro table"));
                    }
                    self.push_call_frame(target_idx)?;
                }
                VmOp::CallLast => {
                    let target_idx = self.resolve_last_global().ok_or_else(|| {
                        RuntimeError::new("no global macro loaded for '&*'")
                    })?;
                    self.push_call_frame(target_idx)?;
                }
                VmOp::JumpMacro(target_id) => {
                    let target_idx = self.resolve_macro_id(macro_idx, target_id).ok_or_else(|| {
                        RuntimeError::new(format!("undefined macro #{target_id} in '>{target_id:02}'"))
                    })?;
                    self.tail_jump_to_macro(target_idx);
                }
                VmOp::JumpRelative(offset) => {
                    let target_idx =
                        self.resolve_relative_macro(macro_idx, offset).ok_or_else(|| {
                            RuntimeError::new(format!("invalid relative macro jump '>{offset:+}'"))
                        })?;
                    self.tail_jump_to_macro(target_idx);
                }
                VmOp::JumpNext => {
                    let target_idx = macro_idx + 1;
                    if target_idx >= self.macros.len() {
                        self.call_stack.pop();
                    } else {
                        self.tail_jump_to_macro(target_idx);
                    }
                }
                VmOp::JumpTop => {
                    let frame = self.call_stack.last_mut().unwrap();
                    frame.pc = 0;
                    frame.loop_counters.clear();
                }
                VmOp::JumpLast => {
                    let target_idx = self.resolve_last_global().ok_or_else(|| {
                        RuntimeError::new("no global macro loaded for '>*'")
                    })?;
                    self.tail_jump_to_macro(target_idx);
                }
                VmOp::JumpLabel(ch) => {
                    let &(target_pc, target_depth) =
                        self.macros[macro_idx].labels.get(&ch).ok_or_else(|| {
                            RuntimeError::new(format!(
                                "undefined local label ':{ch}' in macro #{}",
                                self.macros[macro_idx].id
                            ))
                        })?;
                    let frame = self.call_stack.last_mut().unwrap();
                    frame.loop_counters.truncate(target_depth);
                    frame.pc = target_pc;
                }
                VmOp::Return => {
                    self.call_stack.pop();
                }
                VmOp::Exit => {
                    self.call_stack.clear();
                    self.state = VmState::Finished;
                    bridge.set_silent(false);
                    return Ok(VmState::Finished);
                }
                VmOp::CheckReturn => {
                    if self.internal_reg != 0 {
                        self.call_stack.pop();
                    }
                }
                VmOp::EvalExpr(expr) => {
                    let val = self.eval_expr(&expr, bridge)?;
                    self.internal_reg = val;
                }
                VmOp::SystemFuncCall { name, args } => {
                    if let Some(yield_state) = self.exec_system_func(&name, &args, bridge)? {
                        self.state = yield_state.clone();
                        return Ok(yield_state);
                    }
                }
                VmOp::EvalCondJumpIfZero { cond, target_pc } => {
                    let val = self.eval_expr(&cond, bridge)?;
                    self.internal_reg = val;
                    if val == 0 {
                        self.call_stack.last_mut().unwrap().pc = target_pc;
                    }
                }
                VmOp::JumpPc(target_pc) => {
                    self.call_stack.last_mut().unwrap().pc = target_pc;
                }
                VmOp::LoopInit { count } => {
                    let val = self.eval_expr(&count, bridge)?;
                    self.internal_reg = val;
                    let counter = if val == -1 {
                        LoopCounter::Infinite
                    } else if val <= 0 {
                        LoopCounter::Remaining(1)
                    } else {
                        LoopCounter::Remaining(val as u16)
                    };
                    self.call_stack
                        .last_mut()
                        .unwrap()
                        .loop_counters
                        .push(counter);
                }
                VmOp::LoopEnd { body_start_pc } => {
                    let frame = self.call_stack.last_mut().unwrap();
                    match frame.loop_counters.last_mut() {
                        Some(LoopCounter::Infinite) => {
                            frame.pc = body_start_pc;
                        }
                        Some(LoopCounter::Remaining(rem)) => {
                            *rem = rem.saturating_sub(1);
                            if *rem > 0 {
                                frame.pc = body_start_pc;
                            } else {
                                frame.loop_counters.pop();
                            }
                        }
                        None => {}
                    }
                }
                VmOp::BranchSwitch {
                    expr,
                    case_pcs,
                    end_pc,
                } => {
                    let val = self.eval_expr(&expr, bridge)?;
                    self.internal_reg = val;
                    let frame = self.call_stack.last_mut().unwrap();
                    if val >= 0 && (val as usize) < case_pcs.len() {
                        frame.pc = case_pcs[val as usize];
                    } else {
                        frame.pc = end_pc;
                    }
                }
                VmOp::MatchSwitch {
                    target,
                    arm_pcs,
                    default_pc,
                    end_pc,
                } => {
                    let val = self.eval_expr(&target, bridge)?;
                    self.internal_reg = val;
                    let frame = self.call_stack.last_mut().unwrap();
                    if let Some(&(_, arm_pc)) = arm_pcs.iter().find(|&&(k, _)| k == val) {
                        frame.pc = arm_pc;
                    } else if let Some(d_pc) = default_pc {
                        frame.pc = d_pc;
                    } else {
                        frame.pc = end_pc;
                    }
                }
            }
        }

        if self.call_stack.is_empty() {
            self.state = VmState::Finished;
            bridge.set_silent(false);
            Ok(VmState::Finished)
        } else {
            Ok(VmState::Running)
        }
    }

    fn push_call_frame(&mut self, target_idx: usize) -> Result<(), RuntimeError> {
        if self.call_stack.len() >= MAX_CALL_DEPTH {
            return Err(RuntimeError::new(format!(
                "macro call stack overflow (exceeded {MAX_CALL_DEPTH} levels)"
            )));
        }
        self.call_stack.push(CallFrame {
            macro_idx: target_idx,
            pc: 0,
            loop_counters: Vec::new(),
        });
        Ok(())
    }

    fn tail_jump_to_macro(&mut self, target_idx: usize) {
        if let Some(top) = self.call_stack.last_mut() {
            top.macro_idx = target_idx;
            top.pc = 0;
            top.loop_counters.clear();
        }
    }

    fn resolve_macro_id(&self, cur_idx: usize, target_id: u8) -> Option<usize> {
        let owner = self.macros[cur_idx].owner_global_idx;
        // 1. Local / sibling macros belonging to the same owning global macro block
        if let Some((i, _)) = self
            .macros
            .iter()
            .enumerate()
            .find(|(_, m)| m.owner_global_idx == owner && m.id == target_id)
        {
            return Some(i);
        }
        // 2. Most recently loaded Global macro with `target_id`
        if let Some((i, _)) = self
            .macros
            .iter()
            .enumerate()
            .rev()
            .find(|(_, m)| m.id == target_id && matches!(m.kind, MacroKind::Global { .. }))
        {
            return Some(i);
        }
        // 3. Any macro with `target_id`
        self.macros
            .iter()
            .enumerate()
            .rev()
            .find(|(_, m)| m.id == target_id)
            .map(|(i, _)| i)
    }

    fn resolve_relative_macro(&self, cur_idx: usize, offset: i8) -> Option<usize> {
        let cur = &self.macros[cur_idx];
        let target_id = (cur.id as i16) + (offset as i16);
        if (0..=255).contains(&target_id) {
            let tid = target_id as u8;
            if let Some((i, _)) = self
                .macros
                .iter()
                .enumerate()
                .find(|(_, m)| m.owner_global_idx == cur.owner_global_idx && m.id == tid)
            {
                return Some(i);
            }
        }
        let seq_idx = (cur_idx as isize) + (offset as isize);
        if seq_idx >= 0 && (seq_idx as usize) < self.macros.len() {
            Some(seq_idx as usize)
        } else {
            None
        }
    }

    fn resolve_last_global(&self) -> Option<usize> {
        self.macros
            .iter()
            .enumerate()
            .rev()
            .find(|(_, m)| matches!(m.kind, MacroKind::Global { .. }))
            .map(|(i, _)| i)
    }

    // =========================================================================
    // Virtual Memory & String Pool (Shift-JIS byte representation)
    // =========================================================================

    fn intern_string_sjis(&mut self, s: &str) -> u16 {
        let (cow, _, _) = encoding_rs::SHIFT_JIS.encode(s);
        let addr = if let Some(&existing) = self.string_pool.get(s) {
            existing
        } else {
            let needed = cow.len() + 1;
            if (self.next_str_offset as usize) + needed >= 0xF000 {
                self.next_str_offset = STRING_POOL_START;
            }
            let allocated = self.next_str_offset;
            self.next_str_offset = self.next_str_offset.wrapping_add(needed as u16);
            self.string_pool.insert(s.to_string(), allocated);
            allocated
        };

        // Always refresh the bytes at `addr` so in-place mutations (`pp.1 ^= 1`) reset cleanly on re-assign
        let start = addr as usize;
        if start + cow.len() < self.memory.len() {
            self.memory[start..start + cow.len()].copy_from_slice(&cow);
            self.memory[start + cow.len()] = 0;
        }
        addr
    }

    fn read_cstring_sjis(&self, ptr: u16, max_bytes: Option<usize>) -> String {
        let start = ptr as usize;
        if start >= self.memory.len() {
            return String::new();
        }
        let limit = match max_bytes {
            Some(m) => (start + m).min(self.memory.len()),
            None => self.memory.len(),
        };
        let slice = &self.memory[start..limit];
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        crate::macro_engine::parser::decode_def_bytes(&slice[..end])
    }

    fn write_cstring_sjis(&mut self, ptr: u16, s: &str) {
        let (cow, _, _) = encoding_rs::SHIFT_JIS.encode(s);
        let start = ptr as usize;
        let max_copy = cow.len().min(self.memory.len().saturating_sub(start + 1));
        if start < self.memory.len() {
            self.memory[start..start + max_copy].copy_from_slice(&cow[..max_copy]);
            if start + max_copy < self.memory.len() {
                self.memory[start + max_copy] = 0;
            }
        }
    }

    fn read_byte_at(&self, ptr: i16, index: i16) -> i16 {
        let addr = (ptr as u16).wrapping_add(index as u16) as usize;
        self.memory.get(addr).copied().unwrap_or(0) as i16
    }

    fn write_byte_at(&mut self, ptr: i16, index: i16, val: i16) {
        let addr = (ptr as u16).wrapping_add(index as u16) as usize;
        if let Some(slot) = self.memory.get_mut(addr) {
            *slot = (val as u16 & 0xFF) as u8;
        }
    }

    fn read_word_at(&self, ptr: i16, index: i16) -> i16 {
        let offset = (index as u16).wrapping_mul(2);
        let addr = (ptr as u16).wrapping_add(offset) as usize;
        let lo = self.memory.get(addr).copied().unwrap_or(0) as u16;
        let hi = self.memory.get(addr.wrapping_add(1)).copied().unwrap_or(0) as u16;
        ((hi << 8) | lo) as i16
    }

    fn write_word_at(&mut self, ptr: i16, index: i16, val: i16) {
        let offset = (index as u16).wrapping_mul(2);
        let addr = (ptr as u16).wrapping_add(offset) as usize;
        let u = val as u16;
        if addr + 1 < self.memory.len() {
            self.memory[addr] = (u & 0xFF) as u8;
            self.memory[addr + 1] = (u >> 8) as u8;
        }
    }

    // =========================================================================
    // 16-bit Signed Integer Expression Evaluator
    // =========================================================================

    pub fn eval_expr(
        &mut self,
        expr: &Expr,
        bridge: &mut dyn EditorBridge,
    ) -> Result<i16, RuntimeError> {
        match expr {
            Expr::Number(n) => Ok(*n),
            Expr::Char(c) => Ok(char_to_vz_code(*c)),
            Expr::StringLiteral(s) => Ok(self.intern_string_sjis(s) as i16),
            Expr::Command(cmd) => Ok(command_code_to_vz_keycode(*cmd)),
            Expr::Variable(name) => Ok(self.get_var(name, bridge)),
            Expr::StackPush(name) => {
                let val = self.get_var(name, bridge);
                self.user_stack.push(val);
                Ok(val)
            }
            Expr::StackPop(name) => {
                let val = self.user_stack.pop().unwrap_or(0);
                self.set_var(name, val, bridge);
                Ok(val)
            }
            Expr::ByteIndex { ptr, index } => {
                let p = self.eval_expr(ptr, bridge)?;
                let idx = self.eval_expr(index, bridge)?;
                Ok(self.read_byte_at(p, idx))
            }
            Expr::WordIndex { ptr, index } => {
                let p = self.eval_expr(ptr, bridge)?;
                let idx = self.eval_expr(index, bridge)?;
                Ok(self.read_word_at(p, idx))
            }
            Expr::Unary { op, expr: inner } => self.eval_unary(*op, inner, bridge),
            Expr::Binary { op, left, right } => self.eval_binary(*op, left, right, bridge),
            Expr::Assign { op, target, val } => self.eval_assign(*op, target, val, bridge),
        }
    }

    fn eval_unary(
        &mut self,
        op: UnaryOp,
        inner: &Expr,
        bridge: &mut dyn EditorBridge,
    ) -> Result<i16, RuntimeError> {
        match op {
            UnaryOp::Pos => self.eval_expr(inner, bridge),
            UnaryOp::Neg => {
                let v = self.eval_expr(inner, bridge)?;
                Ok(v.wrapping_neg())
            }
            UnaryOp::SetTrue => {
                if let Expr::Variable(name) = inner {
                    self.set_var(name, 1, bridge);
                }
                Ok(1)
            }
            UnaryOp::SetFalse => {
                if let Expr::Variable(name) = inner {
                    self.set_var(name, 0, bridge);
                }
                Ok(0)
            }
            // In VZ (`VZ.DOC` 8.3): `(a++) == a=a+1` and `(a--) == a=a-1` (returns updated value!)
            UnaryOp::PreInc | UnaryOp::PostInc => {
                let cur = self.eval_expr(inner, bridge)?;
                let next = cur.wrapping_add(1);
                if let Expr::Variable(name) = inner {
                    self.set_var(name, next, bridge);
                }
                Ok(next)
            }
            UnaryOp::PreDec | UnaryOp::PostDec => {
                let cur = self.eval_expr(inner, bridge)?;
                let next = cur.wrapping_sub(1);
                if let Expr::Variable(name) = inner {
                    self.set_var(name, next, bridge);
                }
                Ok(next)
            }
            UnaryOp::BitNot => {
                let v = self.eval_expr(inner, bridge)?;
                Ok(!v)
            }
            // In VZ (`VZ.DOC` 8.3): `(a!) == a=!a` when applied as postfix on a variable (e.g. `ro!`, `Ei!,`),
            // and pure logical NOT on general expressions.
            UnaryOp::LogicalNot => {
                let v = self.eval_expr(inner, bridge)?;
                let inv = if v == 0 { 1 } else { 0 };
                if let Expr::Variable(name) = inner {
                    self.set_var(name, inv, bridge);
                }
                Ok(inv)
            }
            UnaryOp::ByteSwap => {
                let v = self.eval_expr(inner, bridge)?;
                let swapped = (v as u16).swap_bytes() as i16;
                Ok(swapped)
            }
        }
    }

    fn eval_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        bridge: &mut dyn EditorBridge,
    ) -> Result<i16, RuntimeError> {
        // Short-circuit logical AND / OR
        match op {
            BinaryOp::LogicalAnd => {
                let l = self.eval_expr(left, bridge)?;
                if l == 0 {
                    return Ok(0);
                }
                let r = self.eval_expr(right, bridge)?;
                return Ok(i16::from(r != 0));
            }
            BinaryOp::LogicalOr => {
                let l = self.eval_expr(left, bridge)?;
                if l != 0 {
                    return Ok(1);
                }
                let r = self.eval_expr(right, bridge)?;
                return Ok(i16::from(r != 0));
            }
            BinaryOp::LogicalXor => {
                let l = self.eval_expr(left, bridge)? != 0;
                let r = self.eval_expr(right, bridge)? != 0;
                return Ok(i16::from(l ^ r));
            }
            _ => {}
        }

        let l = self.eval_expr(left, bridge)?;
        let r = self.eval_expr(right, bridge)?;
        Ok(apply_binary_i16(op, l, r))
    }

    fn eval_assign(
        &mut self,
        op: AssignOp,
        target: &AssignTarget,
        val_expr: &Expr,
        bridge: &mut dyn EditorBridge,
    ) -> Result<i16, RuntimeError> {
        let rhs = self.eval_expr(val_expr, bridge)?;
        match target {
            AssignTarget::Variable(name) => {
                let new_val = if op == AssignOp::Assign {
                    rhs
                } else {
                    let cur = self.get_var(name, bridge);
                    apply_compound_assign_i16(op, cur, rhs)
                };
                self.set_var(name, new_val, bridge);
                Ok(new_val)
            }
            AssignTarget::ByteIndex { ptr, index } => {
                let p = self.eval_expr(ptr, bridge)?;
                let idx = self.eval_expr(index, bridge)?;
                let new_val = if op == AssignOp::Assign {
                    rhs
                } else {
                    let cur = self.read_byte_at(p, idx);
                    apply_compound_assign_i16(op, cur, rhs)
                };
                self.write_byte_at(p, idx, new_val);
                Ok(new_val & 0xFF)
            }
            AssignTarget::WordIndex { ptr, index } => {
                let p = self.eval_expr(ptr, bridge)?;
                let idx = self.eval_expr(index, bridge)?;
                let new_val = if op == AssignOp::Assign {
                    rhs
                } else {
                    let cur = self.read_word_at(p, idx);
                    apply_compound_assign_i16(op, cur, rhs)
                };
                self.write_word_at(p, idx, new_val);
                Ok(new_val)
            }
        }
    }

    // =========================================================================
    // Built-in System Functions (`&a`..`&z`, `&?`, `&Sc`, `&Sf`, etc.)
    // =========================================================================

    fn exec_system_func(
        &mut self,
        name: &str,
        args: &[Expr],
        bridge: &mut dyn EditorBridge,
    ) -> Result<Option<VmState>, RuntimeError> {
        match name {
            // `&s`: Silent mode ON (suppress intermediate redraws)
            "s" => {
                bridge.set_silent(true);
                Ok(None)
            }
            // `&d`: Redraw display & disable silent mode
            "d" => {
                bridge.request_redraw();
                Ok(None)
            }
            // `&x(col)`: Move cursor to visual column `col`
            "x" => {
                let col = self.eval_arg_or(args, 0, 0, bridge)?;
                bridge.locate_x(col.max(0) as usize);
                Ok(None)
            }
            // `&y(row)`: Move cursor to screen row `row`
            "y" => {
                let row = self.eval_arg_or(args, 0, 0, bridge)?;
                bridge.locate_y(row.max(0) as usize);
                Ok(None)
            }
            // `&o(code)`: Output character or execute VZ internal command keycode
            "o" => {
                let code = self.eval_arg_or(args, 0, 0, bridge)?;
                let u = code as u16;
                if (0x0101..=0x0163).contains(&u) {
                    let cmd_num = (u - 0x0100) as u8;
                    self.last_cmd_num = cmd_num as i16;
                    self.reg_r = bridge.execute_command(CommandCode::Num(cmd_num));
                } else if let Some(ch) = vz_code_to_char(code) {
                    bridge.output_char(ch);
                }
                Ok(None)
            }
            // `&k`: Non-blocking key check (`r = key_code` or `0` if none)
            "k" => {
                let k = bridge.poll_key();
                self.reg_r = k;
                Ok(None)
            }
            // `&p`: Blocking key wait (returns VZ command keycode e.g. 0x0103=ESC, 0x0105..0x0108=arrows, or char code)
            "p" => {
                let k = bridge.poll_key();
                if k != 0 {
                    let normalized = raw_vz_key_to_command_keycode(k);
                    self.reg_r = normalized;
                    self.internal_reg = normalized;
                    Ok(None)
                } else {
                    bridge.set_silent(false);
                    Ok(Some(VmState::WaitingKeyPause))
                }
            }
            // `&w(ticks)`: Timer wait
            "w" => {
                let ticks = self.eval_arg_or(args, 0, 1, bridge)?.max(0) as u64;
                if ticks == 0 {
                    Ok(None)
                } else {
                    let until = Instant::now() + Duration::from_millis(ticks * WAIT_TICK_MS);
                    Ok(Some(VmState::WaitingTimer { until }))
                }
            }
            // `&r`: 16-bit pseudo-random number (`0..=32767`)
            "r" => {
                // Classic 16-bit Xorshift / LCG hybrid seeded by `rn`
                let mut x = if self.rng_seed == 0 {
                    0xACE1
                } else {
                    self.rng_seed
                };
                x ^= x << 7;
                x ^= x >> 9;
                x ^= x << 8;
                self.rng_seed = x;
                self.reg_r = (x & 0x7FFF) as i16;
                Ok(None)
            }
            // `&b(ticks)`: Beep / visual bell
            "b" => {
                let ticks = self.eval_arg_or(args, 0, 1, bridge)?;
                bridge.beep(ticks);
                Ok(None)
            }
            // `&q`: Quit current subroutine AND skip 1 caller nesting level
            "q" => {
                self.call_stack.pop();
                self.call_stack.pop();
                Ok(None)
            }
            // `&u(c)`: toupper(c)
            "u" => {
                let c = self.eval_arg_or(args, 0, 0, bridge)?;
                let up = if (b'a' as i16..=b'z' as i16).contains(&c) {
                    c - 32
                } else {
                    c
                };
                self.reg_r = up;
                Ok(None)
            }
            // `&f(c, str)`: Search character `c` in `str`, setting `r` to 0-based char index or `-1`
            "f" => {
                let target_code = self.eval_arg_or(args, 0, 0, bridge)?;
                let haystack = self.eval_string_arg(args, 1, bridge)?;
                let mut found = -1i16;
                for (char_idx, ch) in haystack.chars().enumerate() {
                    if char_to_vz_code(ch) == target_code {
                        found = char_idx as i16;
                        break;
                    }
                }
                self.reg_r = found;
                Ok(None)
            }
            // `&m(fmt, args...)`: Formatted message on status bar
            "m" => {
                let msg = self.eval_printf_args(args, bridge)?;
                bridge.set_status_message(&msg);
                Ok(None)
            }
            // `&?(fmt, args...)`: Formatted text output directly into buffer at cursor
            "?" => {
                let text = self.eval_printf_args(args, bridge)?;
                bridge.output_str(&text);
                Ok(None)
            }
            // `&i(int_no_or_code)`: DOS interrupt & inline machine-code compatibility shim
            "i" => {
                if let Some(Expr::StringLiteral(code_str)) = args.first() {
                    self.exec_inline_machine_shim(code_str, bridge);
                } else if let Some(first) = args.first() {
                    let arg0 = self.eval_expr(first, bridge)?;
                    self.exec_dos_int_shim(arg0, bridge);
                }
                Ok(None)
            }
            // `&n`: Parse decimal integer at cursor (`r = value` or `-1`)
            "n" => {
                let rest = bridge.cursor_rest_of_line();
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                self.reg_r = digits
                    .parse::<u16>()
                    .map(|v| v as i16)
                    .unwrap_or(-1);
                Ok(None)
            }
            // `&h`: Parse hexadecimal integer at cursor (`r = value` or `-1`)
            "h" => {
                let rest = bridge.cursor_rest_of_line();
                let digits: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
                self.reg_r = u16::from_str_radix(&digits, 16)
                    .map(|v| v as i16)
                    .unwrap_or(-1);
                Ok(None)
            }
            // `&Sc(dst, src)`: String copy in virtual memory
            "Sc" | "Sm" => {
                let dst = self.eval_arg_or(args, 0, 0, bridge)? as u16;
                let src_str = self.eval_string_arg(args, 1, bridge)?;
                self.write_cstring_sjis(dst, &src_str);
                Ok(None)
            }
            // `&Sf(haystack, needle)` / `&So` (case-insensitive substring search)
            "Sf" | "So" => {
                let hay = self.eval_string_arg(args, 0, bridge)?;
                let needle = self.eval_string_arg(args, 1, bridge)?;
                let pos = if name == "So" {
                    hay.to_ascii_lowercase()
                        .find(&needle.to_ascii_lowercase())
                        .map(|i| i as i16)
                        .unwrap_or(-1)
                } else {
                    hay.find(&needle).map(|i| i as i16).unwrap_or(-1)
                };
                self.reg_r = pos;
                Ok(None)
            }
            // `&a(msg_or_id, args...)`: Interactive Y/N confirmation prompt (`r = 1` for Yes, `0` for No/ESC)
            "a" => {
                let message = self.eval_printf_args(args, bridge)?;
                bridge.set_silent(false);
                Ok(Some(VmState::WaitingConfirm { message }))
            }
            // `&g(prompt, ...)`: Interactive 1-line string input into `pw` (`r >= 0` on Enter, `-1` on ESC)
            "g" => {
                let prompt = self.eval_printf_args(args, bridge)?;
                bridge.set_silent(false);
                Ok(Some(VmState::WaitingLineInput { prompt }))
            }
            "e" => {
                let code = self.eval_string_arg(args, 0, bridge)?;
                if let Ok(stmts) = crate::macro_engine::parser::parse_macro_stmts(&code) {
                    let (owner, scope_id) = self
                        .call_stack
                        .last()
                        .map(|f| {
                            let m = &self.macros[f.macro_idx];
                            (m.owner_global_idx, m.scope_id)
                        })
                        .unwrap_or((self.macros.len(), 0));
                    let def = MacroDef {
                        id: 99,
                        kind: MacroKind::Local,
                        body: stmts,
                        scope_id,
                    };
                    let idx = self.macros.len();
                    self.macros.push(CompiledMacro::compile(&def, owner));
                    self.raw_macros.push(def);
                    self.push_call_frame(idx)?;
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn eval_arg_or(
        &mut self,
        args: &[Expr],
        idx: usize,
        default: i16,
        bridge: &mut dyn EditorBridge,
    ) -> Result<i16, RuntimeError> {
        if let Some(expr) = args.get(idx) {
            self.eval_expr(expr, bridge)
        } else {
            Ok(default)
        }
    }

    fn eval_string_arg(
        &mut self,
        args: &[Expr],
        idx: usize,
        bridge: &mut dyn EditorBridge,
    ) -> Result<String, RuntimeError> {
        let Some(expr) = args.get(idx) else {
            return Ok(String::new());
        };
        if let Expr::StringLiteral(s) = expr {
            return Ok(s.clone());
        }
        let ptr = self.eval_expr(expr, bridge)? as u16;
        Ok(self.read_cstring_sjis(ptr, None))
    }

    fn eval_printf_args(
        &mut self,
        args: &[Expr],
        bridge: &mut dyn EditorBridge,
    ) -> Result<String, RuntimeError> {
        let Some(first) = args.first() else {
            return Ok(String::new());
        };

        let fmt_str = if let Expr::StringLiteral(s) = first {
            s.clone()
        } else {
            let val = self.eval_expr(first, bridge)?;
            let u = val as u16;
            if u >= PU_WORK_ADDR {
                self.read_cstring_sjis(u, None)
            } else {
                // Built-in numeric VZ message ID (`&m(6)`, `&m(36)`, `&a(37)`)
                return Ok(vz_builtin_message(val));
            }
        };

        let mut evaled = Vec::with_capacity(args.len().saturating_sub(1));
        for a in &args[1..] {
            evaled.push(self.eval_expr(a, bridge)?);
        }
        Ok(self.format_vz_printf(&fmt_str, &evaled))
    }

    /// Format a VZ printf string (`%d`, `%u`, `%x`, `%X`, `%c`, `%s` with `-`, `0`, and width specifiers).
    pub fn format_vz_printf(&self, fmt_str: &str, args: &[i16]) -> String {
        let mut out = String::with_capacity(fmt_str.len() + 16);
        let mut chars = fmt_str.chars().peekable();
        let mut arg_idx = 0usize;

        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            if chars.peek() == Some(&'%') {
                chars.next();
                out.push('%');
                continue;
            }

            let mut left_align = false;
            let mut zero_pad = false;
            loop {
                match chars.peek() {
                    Some('-') => {
                        left_align = true;
                        chars.next();
                    }
                    Some('0') => {
                        zero_pad = true;
                        chars.next();
                    }
                    Some('+') => {
                        chars.next();
                    }
                    _ => break,
                }
            }

            let mut width: Option<usize> = None;
            let mut w_acc = 0usize;
            let mut has_w = false;
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() {
                    has_w = true;
                    w_acc = w_acc.saturating_mul(10).saturating_add((d as u8 - b'0') as usize);
                    chars.next();
                } else {
                    break;
                }
            }
            if has_w {
                width = Some(w_acc);
            }

            // Optional `.precision`
            let mut precision: Option<usize> = None;
            if chars.peek() == Some(&'.') {
                chars.next();
                let mut p_acc = 0usize;
                while let Some(&d) = chars.peek() {
                    if d.is_ascii_digit() {
                        p_acc = p_acc.saturating_mul(10).saturating_add((d as u8 - b'0') as usize);
                        chars.next();
                    } else {
                        break;
                    }
                }
                precision = Some(p_acc);
            }

            let Some(spec) = chars.next() else {
                out.push('%');
                break;
            };

            let val = args.get(arg_idx).copied().unwrap_or(0);
            arg_idx += 1;

            match spec {
                'd' | 'i' => {
                    let s = format_int_field(val.to_string(), width, left_align, zero_pad);
                    out.push_str(&s);
                }
                'u' => {
                    let u = val as u16;
                    let s = format_int_field(u.to_string(), width, left_align, zero_pad);
                    out.push_str(&s);
                }
                'x' => {
                    let u = val as u16;
                    let s = format_int_field(format!("{u:x}"), width, left_align, zero_pad);
                    out.push_str(&s);
                }
                'X' => {
                    let u = val as u16;
                    let s = format_int_field(format!("{u:X}"), width, left_align, zero_pad);
                    out.push_str(&s);
                }
                'c' => {
                    // VZ 1.56+ specification: `%c` with `0` outputs nothing!
                    if val != 0 {
                        if let Some(ch) = vz_code_to_char(val) {
                            out.push(ch);
                        }
                    }
                }
                's' => {
                    // In VZ (`&?("%4s", p)`), `%Ns` reads at most `N` Shift-JIS bytes from `p`!
                    let byte_cap = precision.or(width);
                    let raw_str = self.read_cstring_sjis(val as u16, byte_cap);
                    if let Some(w) = width {
                        let disp_w: usize =
                            raw_str.chars().map(crate::buffer::char_display_width).sum();
                        if disp_w < w {
                            let pad = " ".repeat(w - disp_w);
                            if left_align {
                                out.push_str(&raw_str);
                                out.push_str(&pad);
                            } else {
                                out.push_str(&pad);
                                out.push_str(&raw_str);
                            }
                        } else {
                            out.push_str(&raw_str);
                        }
                    } else {
                        out.push_str(&raw_str);
                    }
                }
                other => {
                    out.push('%');
                    out.push(other);
                }
            }
        }

        out
    }

    /// DOS `INT 21h` compatibility shim (`&i($21)`).
    fn exec_dos_int_shim(&mut self, int_no: i16, bridge: &mut dyn EditorBridge) {
        if (int_no & 0xFF) == 0x21 {
            let ax = self.get_var("ax", bridge) as u16;
            let ah = (ax >> 8) as u8;
            match ah {
                // AH = 2Ch: Get System Time -> CH=hour, CL=minute, DH=second, DL=centisecond
                0x2C => {
                    let now = Local::now();
                    let ch = now.hour() as u16;
                    let cl = now.minute() as u16;
                    let dh = now.second() as u16;
                    let dl = ((now.nanosecond() / 10_000_000) % 100) as u16;
                    let cx = ((ch << 8) | cl) as i16;
                    let dx = ((dh << 8) | dl) as i16;
                    self.set_var("cx", cx, bridge);
                    self.set_var("dx", dx, bridge);
                    self.set_var("ax", (ax & 0xFF00) as i16, bridge);
                }
                // AH = 2Ah: Get System Date -> CX=year, DH=month, DL=day, AL=weekday (0=Sun..6=Sat)
                0x2A => {
                    let now = Local::now();
                    let cx = now.year() as i16;
                    let dh = now.month() as u16;
                    let dl = now.day() as u16;
                    let dx = ((dh << 8) | dl) as i16;
                    let al = now.weekday().num_days_from_sunday() as u16;
                    self.set_var("cx", cx, bridge);
                    self.set_var("dx", dx, bridge);
                    self.set_var("ax", ((ax & 0xFF00) | al) as i16, bridge);
                }
                // AH = 30h: Get DOS Version -> AL=5, AH=0 (DOS 5.0)
                0x30 => {
                    self.set_var("ax", 0x0005, bridge);
                }
                _ => {}
            }
        }
    }

    /// Clean-room shim for well-known inline machine-code helper in `MACRO.DOC`
    /// (Shift-JIS `ax` -> JIS X 0208 conversion routine).
    fn exec_inline_machine_shim(&mut self, code_str: &str, bridge: &mut dyn EditorBridge) {
        if code_str.starts_with("$(3C,80,14,61") {
            let sjis = self.get_var("ax", bridge) as u16;
            let jis = sjis_to_jis(sjis);
            self.set_var("ax", jis as i16, bridge);
        }
    }
}

fn sjis_to_jis(sjis: u16) -> u16 {
    let mut h = (sjis >> 8) & 0xFF;
    let mut l = sjis & 0xFF;
    if h >= 0xE0 {
        h -= 0x40;
    }
    h = (h.saturating_sub(0x81)) * 2 + 0x21;
    if l >= 0x80 {
        l -= 1;
    }
    if l >= 0x9E {
        h += 1;
        l -= 0x7D;
    } else {
        l = l.saturating_sub(0x1F);
    }
    (h << 8) | l
}

fn format_int_field(raw: String, width: Option<usize>, left_align: bool, zero_pad: bool) -> String {
    let Some(w) = width else {
        return raw;
    };
    if raw.len() >= w {
        return raw;
    }
    let pad_len = w - raw.len();
    if left_align {
        format!("{raw}{}", " ".repeat(pad_len))
    } else if zero_pad {
        if let Some(stripped) = raw.strip_prefix('-') {
            format!("-{}{stripped}", "0".repeat(pad_len))
        } else {
            format!("{}{raw}", "0".repeat(pad_len))
        }
    } else {
        format!("{}{raw}", " ".repeat(pad_len))
    }
}

fn apply_binary_i16(op: BinaryOp, l: i16, r: i16) -> i16 {
    match op {
        BinaryOp::Shl => l.wrapping_shl((r as u16 & 15) as u32),
        BinaryOp::Shr => {
            // In 16-bit VZ (`ax >> 8`, `dx >> 8`), right-shift on 16-bit values is unsigned logical shift
            // (`(ax as u16) >> n`) when shifting byte fields like `ax >> 8` (`0x8140 >> 8 == 0x0081`),
            // Wait: verify `MACRO.DOC` line 123: `a = (ax>>8 - $20)*100 + ax&$FF - 32` where `ax` is JIS `0x3021..0x7426` (`>0`),
            // and `MACRO.DOC` line 212: `m = dx >> 8` where `DH` can be `>= 128`? No, month<=12, hour<=23, second<=59,
            // AND if `DH >= 0x80` (e.g. `0x8140 >> 8`), unsigned logical `>>` gives `0x0081` (`129`) instead of `-127`!
            ((l as u16).wrapping_shr((r as u16 & 15) as u32)) as i16
        }
        BinaryOp::BitAnd => l & r,
        BinaryOp::BitXor => l ^ r,
        BinaryOp::BitOr => l | r,
        BinaryOp::Mul => l.wrapping_mul(r),
        BinaryOp::Div => {
            if r == 0 {
                0
            } else {
                l.wrapping_div(r)
            }
        }
        BinaryOp::Rem => {
            if r == 0 {
                0
            } else {
                l.wrapping_rem(r)
            }
        }
        BinaryOp::Add => l.wrapping_add(r),
        BinaryOp::Sub => l.wrapping_sub(r),
        BinaryOp::Lt => i16::from(l < r),
        BinaryOp::Le => i16::from(l <= r),
        BinaryOp::Gt => i16::from(l > r),
        BinaryOp::Ge => i16::from(l >= r),
        BinaryOp::Eq => i16::from(l == r),
        BinaryOp::Ne => i16::from(l != r),
        BinaryOp::LogicalAnd => i16::from(l != 0 && r != 0),
        BinaryOp::LogicalXor => i16::from((l != 0) ^ (r != 0)),
        BinaryOp::LogicalOr => i16::from(l != 0 || r != 0),
    }
}

fn apply_compound_assign_i16(op: AssignOp, cur: i16, rhs: i16) -> i16 {
    match op {
        AssignOp::Assign => rhs,
        AssignOp::AddAssign => cur.wrapping_add(rhs),
        AssignOp::SubAssign => cur.wrapping_sub(rhs),
        AssignOp::MulAssign => cur.wrapping_mul(rhs),
        AssignOp::DivAssign => {
            if rhs == 0 {
                0
            } else {
                cur.wrapping_div(rhs)
            }
        }
        AssignOp::RemAssign => {
            if rhs == 0 {
                0
            } else {
                cur.wrapping_rem(rhs)
            }
        }
        AssignOp::BitAndAssign => cur & rhs,
        AssignOp::BitXorAssign => cur ^ rhs,
        AssignOp::BitOrAssign => cur | rhs,
    }
}

/// Normalize a raw BIOS/ASCII keycode into the VZ command keycode space used by `&p` / `&o`:
/// - Already-encoded VZ command keycodes (`0x0101..=0x0163`) pass through unchanged.
/// - Control / cursor keys map to their VZ `#nn` command keycodes (`0x0103` = `#[` Escape,
///   `0x0104` = `#m` Enter, `0x0105..=0x0108` = Up/Down/Left/Right, etc.).
/// - Printable character codes pass through unchanged.
pub fn raw_vz_key_to_command_keycode(raw: i16) -> i16 {
    let u = raw as u16;
    if (0x0101..=0x0163).contains(&u) {
        return raw;
    }
    match raw {
        0x1B => 0x0103, // Escape -> #[ (#03)
        0x0D => 0x0104, // Enter / ^M -> #m (#04)
        0x05 => 0x0105, // Up / ^E -> #e (#05)
        0x18 => 0x0106, // Down / ^X -> #x (#06)
        0x13 => 0x0107, // Left / ^S -> #s (#07)
        0x04 => 0x0108, // Right / ^D -> #d (#08)
        0x01 => 0x0109, // ^A Word Left -> #a (#09)
        0x06 => 0x010A, // ^F Word Right -> #f (#10)
        0x11 => 0x010B, // Home -> #< (#11)
        0x16 => 0x010D, // Insert / ^V -> #v (#13)
        0x08 => 0x010E, // Backspace / ^H -> #h (#14)
        0x07 => 0x010F, // Delete / ^G -> #g (#15)
        0x09 => 0x0115, // Tab -> #21
        0x12 => 0x0123, // PageUp / ^R -> #r (#35)
        0x03 => 0x0124, // PageDown / ^C -> #c (#36)
        other => other,
    }
}

/// Resolve common VZ built-in numeric message IDs (used by `&m(id)` and `&a(id)`).
fn vz_builtin_message(id: i16) -> String {
    match id {
        6 => "これ以上テキストを開けません".to_string(),
        36 => "読み込み専用ファイルです".to_string(),
        37 => "編集内容を破棄してやり直しますか？ (Y/N)".to_string(),
        _ => format!("Message #{id}"),
    }
}

