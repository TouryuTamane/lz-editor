//! Abstract Syntax Tree (AST) definitions for the VZ-compatible macro engine.

/// Editor basic command code (`#nn` numeric command or `#c` character command).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandCode {
    /// Numeric basic command (`#00`..`#99`).
    Num(u8),
    /// Symbolic character command (`#C`, `#m`, `#<`, `#>`, `#?`, `#[`, `#]`, `#^`, `#_`, `#@`, etc.).
    Char(char),
}

/// Unary operators (covering both VZ postfix unary forms and C-like prefix forms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// Unary plus (`+a`).
    Pos,
    /// Arithmetic negation (`-a`).
    Neg,
    /// Bitwise NOT (`a~` or `~a`).
    BitNot,
    /// Logical NOT / boolean toggle (`a!` or `!a`).
    LogicalNot,
    /// Swap high and low bytes of a 16-bit integer (`a!!` or `!!a`).
    ByteSwap,
    /// Prefix increment (`++a`).
    PreInc,
    /// Prefix decrement (`--a`).
    PreDec,
    /// Postfix increment (`a++`).
    PostInc,
    /// Postfix decrement (`a--`).
    PostDec,
    /// VZ postfix flag set (`e+` => set variable/option to 1 / true).
    SetTrue,
    /// VZ postfix flag clear (`e-` => clear variable/option to 0 / false).
    SetFalse,
}

/// Binary operators ordered across VZ's 16-bit signed integer precedence hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// Bitwise shift left (`<<`).
    Shl,
    /// Bitwise shift right (`>>`).
    Shr,
    /// Bitwise AND (`&`).
    BitAnd,
    /// Bitwise XOR (`^`).
    BitXor,
    /// Bitwise OR (`|`).
    BitOr,
    /// Multiplication (`*`).
    Mul,
    /// Division (`/`).
    Div,
    /// Remainder (`%`).
    Rem,
    /// Addition (`+`).
    Add,
    /// Subtraction (`-`).
    Sub,
    /// Less than (`<`).
    Lt,
    /// Less than or equal (`<=`).
    Le,
    /// Greater than (`>`).
    Gt,
    /// Greater than or equal (`>=`).
    Ge,
    /// Equal (`==`).
    Eq,
    /// Not equal (`!=`).
    Ne,
    /// Logical AND (`&&`).
    LogicalAnd,
    /// Logical XOR (`^^`).
    LogicalXor,
    /// Logical OR (`||`).
    LogicalOr,
}

/// Assignment operators (`=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `^=`, `|=`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    RemAssign,
    BitAndAssign,
    BitXorAssign,
    BitOrAssign,
}

/// Valid left-hand side target of an assignment expression.
#[derive(Debug, Clone, PartialEq)]
pub enum AssignTarget {
    /// General, register, option, or writable system variable (`a`, `UU`, `mr`, etc.).
    Variable(String),
    /// Byte pointer dereference (`p.i`, `pp.1 ^= 1`).
    ByteIndex {
        ptr: Box<Expr>,
        index: Box<Expr>,
    },
    /// 16-bit word pointer dereference (`p..0 = $2202`, `q..i`).
    WordIndex {
        ptr: Box<Expr>,
        index: Box<Expr>,
    },
}

/// Expression node evaluated as a 16-bit signed integer (or string/pointer offset).
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// 16-bit integer literal (decimal `10` or hexadecimal `$1B`, `$2C00`, `$A000`).
    Number(i16),
    /// Character literal (`' '`, `'A'`, `'■'`, `'┏'`).
    Char(char),
    /// String literal (`"..."`, evaluating to a string table pointer/handle).
    StringLiteral(String),
    /// Editor command constant used inside an expression (e.g. `r != #[`, `c == #m`).
    Command(CommandCode),
    /// Variable reference (`a`..`y`, `aa`..`yy`, `ax`..`di`, `cd`, `ln`, `mr`, etc.).
    Variable(String),
    /// Prefix or postfix unary operation.
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    /// Binary operation.
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// Assignment operation (right-associative, e.g. `f = g = 0`).
    Assign {
        op: AssignOp,
        target: AssignTarget,
        val: Box<Expr>,
    },
    /// Push variable value onto the user/system stack (`mr[`, `a[`).
    StackPush(String),
    /// Pop top of user/system stack into variable (`du]`, `a]`).
    StackPop(String),
    /// Byte-level pointer/array access (`p.i`).
    ByteIndex {
        ptr: Box<Expr>,
        index: Box<Expr>,
    },
    /// 16-bit word-level pointer/array access (`q..i`).
    WordIndex {
        ptr: Box<Expr>,
        index: Box<Expr>,
    },
}

/// Statement node in a VZ macro body.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Execute a basic editor command (`#nn` or `#c`).
    Command(CommandCode),
    /// Execute a parameterized editor command function (`&#nn(arg)` or `&#c(arg)`).
    CommandCall {
        cmd: CommandCode,
        arg: Expr,
    },
    /// Insert a string literal at the current cursor position (`"string"`).
    InsertString(String),
    /// Insert a single character at the current cursor position (`'c'`).
    InsertChar(char),
    /// Local label definition (`:A`..`:Z`).
    Label(char),
    /// Open a pop-up menu by menu number (`!nn`).
    PopupMenu(u8),
    /// Subroutine call to macro number `nn` (`&nn`).
    Call(u8),
    /// Relative subroutine call (`&+n` or `&-n`, relative to current macro number).
    CallRelative(i8),
    /// Subroutine call to the next sequential macro definition (`&>`).
    CallNext,
    /// Subroutine call to the last loaded global macro (`&*`).
    CallLast,
    /// Unconditional jump to macro number `nn` (`>nn`).
    JumpMacro(u8),
    /// Relative macro jump (`>+n` or `>-n`, relative to current macro number).
    JumpRelative(i8),
    /// Unconditional jump to the next sequential macro definition (`>>`).
    JumpNext,
    /// Jump to a local label within the current macro (`>A`..`>Z`).
    JumpLabel(char),
    /// Jump to the top (beginning) of the currently executing macro (`>^`).
    JumpTop,
    /// Jump to the last loaded global macro (`>*`).
    JumpLast,
    /// Return from the current macro to its caller (`.`).
    Return,
    /// Terminate all macro execution across all nesting levels (`/`).
    Exit,
    /// Grouped block of statements (`{ ... }`).
    Block(Vec<Stmt>),
    /// Conditional branch:
    /// - `(cond)? then_branch`
    /// - `(cond)? then_branch ? else_branch`
    /// - `(cond)?? else_branch` (represented with `then_branch: Vec::new()`, `else_branch: Some(...)`)
    Condition {
        cond: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Option<Vec<Stmt>>,
    },
    /// Immediate conditional return (`?.`).
    CheckReturn,
    /// Counted / infinite repetition loop (`(count){ ... }`).
    Loop {
        count: Expr,
        body: Vec<Stmt>,
    },
    /// Zero-based indexed multi-way branch (`(expr)>?{ case0 case1 ... }`).
    BranchSwitch {
        expr: Expr,
        cases: Vec<Vec<Stmt>>,
    },
    /// Character matching multi-way branch (`(c)>!{ 'a' op1 'b' op2 | default }`, VZ 1.6).
    MatchSwitch {
        target: Expr,
        branches: Vec<(char, Vec<Stmt>)>,
        default: Option<Vec<Stmt>>,
    },
    /// Evaluate an expression statement (`expr,` or standalone `(expr)`).
    EvalExpr(Expr),
    /// Built-in system function call (`&m(...)`, `&?(...)`, `&i($21)`, `&s`, `&d`, etc.).
    SystemFuncCall {
        name: String,
        args: Vec<Expr>,
    },
}

/// Classification of a macro definition inside a `* M` (`* Macro`) section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroKind {
    /// Global user-invocable macro (`<id> [<key1>] [<key2>] "<title>" <stmts>`).
    Global {
        keys: Vec<String>,
        title: String,
    },
    /// Local internal subroutine macro (`<id>: <stmts>`).
    Local,
    /// Event-triggered macro (`<id> "!<event>" <stmts>`, e.g. `!Start`, `!Open`, `!Edit`).
    Event {
        /// Event name without the leading `!` (e.g. `"Open"`, `"Edit"`).
        event_name: String,
    },
}

/// A parsed macro definition entry in declaration order.
#[derive(Debug, Clone, PartialEq)]
pub struct MacroDef {
    pub id: u8,
    pub kind: MacroKind,
    pub body: Vec<Stmt>,
    /// Section block scope ID pairing a `* M` section with its following `* P` section(s).
    pub scope_id: u32,
}

/// Target action bound to an item in a `* P` (`* Pop up menu`) definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupItemAction {
    /// Pure label / selector item returning its 0-based menu index (or banner line).
    None,
    /// Editor command reference (`#nn` or `#c`).
    Command(CommandCode),
    /// Macro reference (`&nn`).
    Macro(u8),
    /// Nested pop-up submenu reference (`!nn`).
    SubMenu(u8),
    /// Editor option / flag toggle or numeric setting (`Dc`, `Eu`, `WE`, `PG`, etc.).
    Option(String),
}

/// Individual entry within a [`PopupMenu`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupMenuItem {
    /// Optional explicit display text (`"..."`); `None` for shorthand `#nn` / `&nn` items.
    pub label: Option<String>,
    pub action: PopupItemAction,
}

/// A parsed pop-up menu definition from a `* P` (`* Pop up menu`) section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupMenu {
    pub id: u8,
    pub title: String,
    pub width: u16,
    pub item_count: u16,
    pub value_width: Option<u16>,
    /// True when the header specifies trailing `-1` (non-interactive banner/help table).
    pub display_only: bool,
    pub items: Vec<PopupMenuItem>,
    /// Section block scope ID pairing this menu with its preceding `* M` section.
    pub scope_id: u32,
}

/// A parsed command key & display label entry from a `* C` (`* Command key`) section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandKeyDef {
    /// Command number (`0` = two-stroke prefix keys, `1..=98` = VZ commands).
    pub cmd_num: u8,
    /// Trigger key specifications (e.g. `["[ESC]O", "@O"]`, `["^E", "[UP]"]`).
    pub keys: Vec<String>,
    /// Optional display label after `:` (e.g. `"O ファイルのオープン"`).
    pub label: Option<String>,
}

/// Parsed function key guide bar labels from a `* F` (`* Function key`) section.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FunctionKeyLabels {
    /// Normal `F01..F10` labels (row 1, up to 10 items).
    pub normal: Vec<String>,
    /// `Shift+F01..F10` labels (row 2, up to 10 items).
    pub shifted: Vec<String>,
}

/// Value assigned to an option entry in a `* O` (`* Option`) section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefOptionValue {
    Flag(bool),
    Number(i16),
}

/// A parsed option entry from a `* O` (`* Option`) section (e.g. `Dl-`, `Dc+`, `Ta8`, `WD80`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefOption {
    pub name: String,
    pub value: DefOptionValue,
}

/// Parsed contents of a VZ `.DEF` customization file (`* C`, `* F`, `* M`, `* P`, `* O` sections).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DefFile {
    pub macros: Vec<MacroDef>,
    pub menus: Vec<PopupMenu>,
    pub command_keys: Vec<CommandKeyDef>,
    pub function_keys: Option<FunctionKeyLabels>,
    pub options: Vec<DefOption>,
}

impl DefFile {
    /// Look up the first global macro with the given ID.
    pub fn find_global_macro(&self, id: u8) -> Option<&MacroDef> {
        self.macros
            .iter()
            .find(|m| m.id == id && matches!(m.kind, MacroKind::Global { .. }))
    }

    /// Look up any macro (global, local, or event) by ID.
    pub fn find_macro(&self, id: u8) -> Option<&MacroDef> {
        self.macros.iter().find(|m| m.id == id)
    }

    /// Look up the first pop-up menu with the given ID.
    pub fn find_menu(&self, id: u8) -> Option<&PopupMenu> {
        self.menus.iter().find(|m| m.id == id)
    }

    /// Look up a pop-up menu with `id`, prioritizing `scope_id` before falling back to other scopes.
    pub fn find_menu_in_scope(&self, id: u8, scope_id: u32) -> Option<&PopupMenu> {
        self.menus
            .iter()
            .find(|m| m.id == id && m.scope_id == scope_id)
            .or_else(|| self.find_menu(id))
    }
}
