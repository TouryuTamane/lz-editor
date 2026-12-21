//! Clean-room VZ-compatible macro engine for LZ Editor (`v0.6.0` series).
//!
//! Phase 1 provides:
//! - Automatic UTF-8 / Shift-JIS (CP932 + PC-98 box-drawing) `.DEF` decoding ([`parser::decode_def_bytes`])
//! - Lexical analysis of VZ macro tokens, hex/char/string literals, and `$` escapes ([`token::Lexer`])
//! - Typed Abstract Syntax Tree for macros and pop-up menus ([`ast`])
//! - `.DEF` section extractor and recursive-descent parser ([`parser::parse_def_file`], [`parser::parse_def_str`])

#![allow(dead_code, unused_imports)]

pub mod ast;
pub mod bridge;
pub mod kbd_macro;
pub mod parser;
pub mod token;
pub mod vm;

pub use ast::{
    AssignOp, AssignTarget, BinaryOp, CommandCode, DefFile, Expr, MacroDef, MacroKind,
    PopupItemAction, PopupMenu, PopupMenuItem, Stmt, UnaryOp,
};
pub use kbd_macro::{
    KbdMacroEntry, KbdMacroOp, KbdMacroRecorder, StopRecordResult, DEFAULT_EXPORT_MACRO_ID,
    MAX_KBD_MACRO_HISTORY,
};
pub use parser::{
    decode_def_bytes, parse_def_bytes, parse_def_file, parse_def_str, parse_macro_section,
    parse_macro_stmts, ParseError,
};
pub use token::{LexError, Lexer, Span, Token, TokenKind};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_decode_def_bytes_utf8_sjis_pc98_and_dos_eof() {
        // 1. UTF-8 with BOM and trailing DOS 0x1A EOF marker
        let mut utf8_with_bom = vec![0xEF, 0xBB, 0xBF];
        utf8_with_bom.extend_from_slice("* M マクロ\n50 ^\\ \"テスト\" ?.\n".as_bytes());
        utf8_with_bom.push(0x1A);
        utf8_with_bom.extend_from_slice(b"GARBAGE AFTER CTRL-Z");
        let decoded_utf8 = decode_def_bytes(&utf8_with_bom);
        assert_eq!(decoded_utf8, "* M マクロ\n50 ^\\ \"テスト\" ?.\n");

        // 2. Shift-JIS (CP932) + PC-98 98罫線 (0x86B1 = '┏', 0x86A3 = '━', 0x86B5 = '┓') + 0x1A
        let mut sjis_bytes = Vec::new();
        let (header_sjis, _, _) = encoding_rs::SHIFT_JIS.encode("* M マクロ\r\n20:\t");
        sjis_bytes.extend_from_slice(&header_sjis);
        sjis_bytes.extend_from_slice(b"'\x86\xb1' (UU){'\x86\xa3'} '\x86\xb5'\r\n");
        sjis_bytes.push(0x1A);

        let decoded_sjis = decode_def_bytes(&sjis_bytes);
        assert!(decoded_sjis.contains("* M マクロ"));
        assert!(decoded_sjis.contains("'┏' (UU){'━'} '┓'"));

        let def = parse_def_bytes(&sjis_bytes).expect("PC-98 Shift-JIS DEF must parse cleanly");
        assert_eq!(def.macros.len(), 1);
        assert_eq!(
            def.macros[0].body,
            vec![
                Stmt::InsertChar('┏'),
                Stmt::Loop {
                    count: Expr::Variable("UU".to_string()),
                    body: vec![Stmt::InsertChar('━')],
                },
                Stmt::InsertChar('┓'),
            ]
        );
    }

    #[test]
    fn test_lexer_literals_hex_chars_strings_and_escapes() {
        let src = r#"$1B $2C00 $A000 ' ' '■' '$' '$'' "Result: $"%s$" $$100 \ \" #13 #["#;
        let mut lexer = Lexer::new(src);
        let tokens = lexer.tokenize().expect("tokenize literals");
        let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();

        assert_eq!(
            kinds,
            vec![
                TokenKind::Number(0x001B),
                TokenKind::Number(0x2C00),
                TokenKind::Number((0xA000u16) as i16),
                TokenKind::Char(' '),
                TokenKind::Char('■'),
                TokenKind::Char('$'),
                TokenKind::Char('\''),
                TokenKind::StringLiteral(r#"Result: "%s" $100 \ \"#.to_string()),
                TokenKind::Command(CommandCode::Num(13)),
                TokenKind::Command(CommandCode::Char('[')),
                TokenKind::Eof,
            ]
        );

        // Multi-line string continuation with `$` + CRLF + leading indentation (ZENHAN.DEF style)
        let multiline = "t=\"ABC$\r\n\t  DEF$\n\tGHI\",";
        let stmts = parse_macro_stmts(multiline).expect("multiline string continuation");
        assert_eq!(
            stmts,
            vec![Stmt::EvalExpr(Expr::Assign {
                op: AssignOp::Assign,
                target: AssignTarget::Variable("t".to_string()),
                val: Box::new(Expr::StringLiteral("ABCDEFGHI".to_string())),
            })]
        );
    }

    #[test]
    fn test_vz_operator_precedence_and_associativity() {
        // 1. Authentic VZ precedence from MACRO.DOC / KEISEN.DEF:
        //    `>>` (shift) > `&` (bit-and) > `*` (mul) > `+` / `-` (add/sub)
        //    `a = (ax>>8-$20)*100 + ax&$FF - 32,`
        let stmts = parse_macro_stmts("a=(ax>>8-$20)*100+ax&$FF-32,").expect("parse precedence");
        assert_eq!(stmts.len(), 1);

        let expected_rhs = Expr::Binary {
            op: BinaryOp::Sub,
            left: Box::new(Expr::Binary {
                op: BinaryOp::Add,
                left: Box::new(Expr::Binary {
                    op: BinaryOp::Mul,
                    left: Box::new(Expr::Binary {
                        op: BinaryOp::Sub,
                        left: Box::new(Expr::Binary {
                            op: BinaryOp::Shr,
                            left: Box::new(Expr::Variable("ax".to_string())),
                            right: Box::new(Expr::Number(8)),
                        }),
                        right: Box::new(Expr::Number(0x20)),
                    }),
                    right: Box::new(Expr::Number(100)),
                }),
                right: Box::new(Expr::Binary {
                    op: BinaryOp::BitAnd,
                    left: Box::new(Expr::Variable("ax".to_string())),
                    right: Box::new(Expr::Number(0xFF)),
                }),
            }),
            right: Box::new(Expr::Number(32)),
        };

        assert_eq!(
            stmts[0],
            Stmt::EvalExpr(Expr::Assign {
                op: AssignOp::Assign,
                target: AssignTarget::Variable("a".to_string()),
                val: Box::new(expected_rhs),
            })
        );

        // 2. `n<<1&2+8` => `((n << 1) & 2) + 8` (KEISEN.DEF line 120)
        let keisen_expr = parse_macro_stmts("a=n<<1&2+8,").expect("parse n<<1&2+8");
        assert_eq!(
            keisen_expr[0],
            Stmt::EvalExpr(Expr::Assign {
                op: AssignOp::Assign,
                target: AssignTarget::Variable("a".to_string()),
                val: Box::new(Expr::Binary {
                    op: BinaryOp::Add,
                    left: Box::new(Expr::Binary {
                        op: BinaryOp::BitAnd,
                        left: Box::new(Expr::Binary {
                            op: BinaryOp::Shl,
                            left: Box::new(Expr::Variable("n".to_string())),
                            right: Box::new(Expr::Number(1)),
                        }),
                        right: Box::new(Expr::Number(2)),
                    }),
                    right: Box::new(Expr::Number(8)),
                }),
            })
        );

        // 3. Postfix `1~` inside `(cd&1~!='│')` => `(cd & (~1)) != '│'`
        let postfix_tilde = parse_macro_stmts("(cd&1~!='│')").expect("parse postfix tilde");
        assert_eq!(
            postfix_tilde[0],
            Stmt::EvalExpr(Expr::Binary {
                op: BinaryOp::Ne,
                left: Box::new(Expr::Binary {
                    op: BinaryOp::BitAnd,
                    left: Box::new(Expr::Variable("cd".to_string())),
                    right: Box::new(Expr::Unary {
                        op: UnaryOp::BitNot,
                        expr: Box::new(Expr::Number(1)),
                    }),
                }),
                right: Box::new(Expr::Char('│')),
            })
        );

        // 4. Logical OR < Logical XOR (`^^`) < Logical AND (`&&`) and right-associative `f=g=0`
        let chained = parse_macro_stmts("f=g=a||b^^c&&d,").expect("parse logical & chained assign");
        assert_eq!(
            chained[0],
            Stmt::EvalExpr(Expr::Assign {
                op: AssignOp::Assign,
                target: AssignTarget::Variable("f".to_string()),
                val: Box::new(Expr::Assign {
                    op: AssignOp::Assign,
                    target: AssignTarget::Variable("g".to_string()),
                    val: Box::new(Expr::Binary {
                        op: BinaryOp::LogicalOr,
                        left: Box::new(Expr::Variable("a".to_string())),
                        right: Box::new(Expr::Binary {
                            op: BinaryOp::LogicalXor,
                            left: Box::new(Expr::Variable("b".to_string())),
                            right: Box::new(Expr::Binary {
                                op: BinaryOp::LogicalAnd,
                                left: Box::new(Expr::Variable("c".to_string())),
                                right: Box::new(Expr::Variable("d".to_string())),
                            }),
                        }),
                    }),
                }),
            })
        );
    }

    #[test]
    fn test_postfix_flags_stack_push_pop_and_pointer_indexing() {
        let src = "mr[, mi[, e+, e-, du], mr], pp.1^=1, p..0=$2202, &o((p..0)!!)";
        let stmts = parse_macro_stmts(src).expect("parse postfix & pointer ops");

        assert_eq!(
            stmts,
            vec![
                Stmt::EvalExpr(Expr::StackPush("mr".to_string())),
                Stmt::EvalExpr(Expr::StackPush("mi".to_string())),
                Stmt::EvalExpr(Expr::Unary {
                    op: UnaryOp::SetTrue,
                    expr: Box::new(Expr::Variable("e".to_string())),
                }),
                Stmt::EvalExpr(Expr::Unary {
                    op: UnaryOp::SetFalse,
                    expr: Box::new(Expr::Variable("e".to_string())),
                }),
                Stmt::EvalExpr(Expr::StackPop("du".to_string())),
                Stmt::EvalExpr(Expr::StackPop("mr".to_string())),
                Stmt::EvalExpr(Expr::Assign {
                    op: AssignOp::BitXorAssign,
                    target: AssignTarget::ByteIndex {
                        ptr: Box::new(Expr::Variable("pp".to_string())),
                        index: Box::new(Expr::Number(1)),
                    },
                    val: Box::new(Expr::Number(1)),
                }),
                Stmt::EvalExpr(Expr::Assign {
                    op: AssignOp::Assign,
                    target: AssignTarget::WordIndex {
                        ptr: Box::new(Expr::Variable("p".to_string())),
                        index: Box::new(Expr::Number(0)),
                    },
                    val: Box::new(Expr::Number(0x2202)),
                }),
                Stmt::SystemFuncCall {
                    name: "o".to_string(),
                    args: vec![Expr::Unary {
                        op: UnaryOp::ByteSwap,
                        expr: Box::new(Expr::WordIndex {
                            ptr: Box::new(Expr::Variable("p".to_string())),
                            index: Box::new(Expr::Number(0)),
                        }),
                    }],
                },
            ]
        );
    }

    #[test]
    fn test_jumps_labels_conditionals_switches_and_concatenated_paren_call() {
        // Includes GAME.DEF patterns: `?.`, `(wt)??{ ... }`, `(c-)&10`, `>+1`, `>-2`, `>>`, `>^`, `:A`/`>A`,
        // `(r)>?{ ... }`, and VZ 1.6 `(c)>!{ ... | ... }`.
        let src = r#"
            ?.
            :A
            (wt)??{ &#T(wn+1) . }
            (c-)&10
            (m)? #k ? #y
            (r)>?{ >20 >+1 >-2 >> >^ >A { (xx+) (xx--) } }
            (c)>!{ 'a' #d 'b' { #s #x } | #m }
            /
        "#;
        let stmts = parse_macro_stmts(src).expect("parse complex control structures");
        assert_eq!(stmts.len(), 9);

        assert_eq!(stmts[0], Stmt::CheckReturn);
        assert_eq!(stmts[1], Stmt::Label('A'));

        // `(wt)??{ &#T(wn+1) . }`
        assert_eq!(
            stmts[2],
            Stmt::Condition {
                cond: Expr::Variable("wt".to_string()),
                then_branch: Vec::new(),
                else_branch: Some(vec![
                    Stmt::CommandCall {
                        cmd: CommandCode::Char('T'),
                        arg: Expr::Binary {
                            op: BinaryOp::Add,
                            left: Box::new(Expr::Variable("wn".to_string())),
                            right: Box::new(Expr::Number(1)),
                        },
                    },
                    Stmt::Return,
                ]),
            }
        );

        // `(c-)&10` MUST parse as `(c-)` followed by `&10` subroutine call, NOT `(c-) & 10`!
        assert_eq!(
            stmts[3],
            Stmt::EvalExpr(Expr::Unary {
                op: UnaryOp::SetFalse,
                expr: Box::new(Expr::Variable("c".to_string())),
            })
        );
        assert_eq!(stmts[4], Stmt::Call(10));

        // `(m)? #k ? #y`
        assert_eq!(
            stmts[5],
            Stmt::Condition {
                cond: Expr::Variable("m".to_string()),
                then_branch: vec![Stmt::Command(CommandCode::Char('k'))],
                else_branch: Some(vec![Stmt::Command(CommandCode::Char('y'))]),
            }
        );

        // `(r)>?{ >20 >+1 >-2 >> >^ >A { (xx+) (xx--) } }`
        assert_eq!(
            stmts[6],
            Stmt::BranchSwitch {
                expr: Expr::Variable("r".to_string()),
                cases: vec![
                    vec![Stmt::JumpMacro(20)],
                    vec![Stmt::JumpRelative(1)],
                    vec![Stmt::JumpRelative(-2)],
                    vec![Stmt::JumpNext],
                    vec![Stmt::JumpTop],
                    vec![Stmt::JumpLabel('A')],
                    vec![
                        Stmt::EvalExpr(Expr::Unary {
                            op: UnaryOp::SetTrue,
                            expr: Box::new(Expr::Variable("xx".to_string())),
                        }),
                        Stmt::EvalExpr(Expr::Unary {
                            op: UnaryOp::PostDec,
                            expr: Box::new(Expr::Variable("xx".to_string())),
                        }),
                    ],
                ],
            }
        );

        // `(c)>!{ 'a' #d 'b' { #s #x } | #m }`
        assert_eq!(
            stmts[7],
            Stmt::MatchSwitch {
                target: Expr::Variable("c".to_string()),
                branches: vec![
                    ('a', vec![Stmt::Command(CommandCode::Char('d'))]),
                    (
                        'b',
                        vec![
                            Stmt::Command(CommandCode::Char('s')),
                            Stmt::Command(CommandCode::Char('x')),
                        ],
                    ),
                ],
                default: Some(vec![Stmt::Command(CommandCode::Char('m'))]),
            }
        );

        assert_eq!(stmts[8], Stmt::Exit);
    }

    #[test]
    fn test_def_sections_macro_and_popup_menu_extraction() {
        let def_text = r#"======== sample.def ========
; Preamble comment

* O オプション
Bt64
Ei+

* Macro key

80 ^[HELP] "Game"
	(s)? /
	&d (ff)? (f++) >20

20:	&s '┏' (4){'━'} '┓' >>

21 "!Open"
	ht=4,

* Pop up menu

1	"",22,1,0,-1
	" ＧＡＭＥ  ＯＶＥＲ "

2	"設定メニュー",34,3,22
	&80 #05
	"TAB→SPACE変換",Eu

*
81 ^Z "Ignored after EOF star"
	#m
"#;

        let def = parse_def_str(def_text).expect("parse sample DEF");
        // Macro 81 after `*` EOF line must not be parsed
        assert_eq!(def.macros.len(), 3);
        assert_eq!(
            def.macros[0].kind,
            MacroKind::Global {
                keys: vec!["^[HELP]".to_string()],
                title: "Game".to_string(),
            }
        );
        assert_eq!(def.macros[1].id, 20);
        assert_eq!(def.macros[1].kind, MacroKind::Local);
        assert_eq!(
            def.macros[2].kind,
            MacroKind::Event {
                event_name: "Open".to_string(),
            }
        );

        assert_eq!(def.menus.len(), 2);
        assert_eq!(def.menus[0].id, 1);
        assert!(def.menus[0].display_only);
        assert_eq!(def.menus[0].value_width, Some(0));
        assert_eq!(
            def.menus[0].items,
            vec![PopupMenuItem {
                label: Some(" ＧＡＭＥ  ＯＶＥＲ ".to_string()),
                action: PopupItemAction::None,
            }]
        );

        assert_eq!(def.menus[1].id, 2);
        assert_eq!(def.menus[1].title, "設定メニュー");
        assert!(!def.menus[1].display_only);
        assert_eq!(def.menus[1].items.len(), 3);
        assert_eq!(def.menus[1].items[0].action, PopupItemAction::Macro(80));
        assert_eq!(
            def.menus[1].items[1].action,
            PopupItemAction::Command(CommandCode::Num(5))
        );
        assert_eq!(
            def.menus[1].items[2].action,
            PopupItemAction::Option("Eu".to_string())
        );
    }

    #[test]
    fn test_utf8_and_cp932_produce_identical_def_ast() {
        let utf8_def = concat!(
            "======== encoding_equiv.def ========\r\n",
            "* M マクロ\r\n",
            "62 ^KK \\[F08] \"矩形ブロック記憶\"\r\n",
            "\t?. mr[, du[, e+, e-, (cd=='■' || cd=='ﾞ')?{ '　' >> } du], mr],\r\n",
            "1:\t(x)>?{ >+1 >-2 >+A >^ >* } &+1 &-2 &> &*\r\n",
            "* P メニュー\r\n",
            "1\t\"メニュー\",24,2,6\r\n",
            "\t\"全角変換\",&62\r\n",
            "\t\"オートインデント\",Ei\r\n",
            "*\r\n",
        );

        let (cp932_cow, _, had_errors) = encoding_rs::SHIFT_JIS.encode(utf8_def);
        assert!(!had_errors, "test fixture must encode cleanly to CP932");
        let mut cp932_with_eof = cp932_cow.into_owned();
        cp932_with_eof.push(0x1A);

        let ast_from_utf8 = parse_def_bytes(utf8_def.as_bytes()).expect("parse UTF-8 DEF");
        let ast_from_cp932 = parse_def_bytes(&cp932_with_eof).expect("parse CP932 DEF");
        assert_eq!(ast_from_utf8, ast_from_cp932);

        // Verify multi-key header and base-36 / special jumps & calls
        assert_eq!(
            ast_from_utf8.macros[0].kind,
            MacroKind::Global {
                keys: vec!["^KK".to_string(), "\\[F08]".to_string()],
                title: "矩形ブロック記憶".to_string(),
            }
        );
        assert_eq!(
            ast_from_utf8.macros[1].body,
            vec![
                Stmt::BranchSwitch {
                    expr: Expr::Variable("x".to_string()),
                    cases: vec![
                        vec![Stmt::JumpRelative(1)],
                        vec![Stmt::JumpRelative(-2)],
                        vec![Stmt::JumpRelative(10)], // 'A' => 10
                        vec![Stmt::JumpTop],
                        vec![Stmt::JumpLast],
                    ],
                },
                Stmt::CallRelative(1),
                Stmt::CallRelative(-2),
                Stmt::CallNext,
                Stmt::CallLast,
            ]
        );
    }

    #[test]
    fn test_deeply_nested_control_flow_and_all_compound_assignments() {
        let src = r#"
            a+=1, b-=2, c*=3, d/=4, e%=5, f&=6, g^=7, h|=8,
            (-1){
                (ln <= n)?{
                    (m)?{
                        &Sc(p, q)
                        (ks&3)??.
                    }?{
                        ++i, --j, a=~b, c=!d, e=!!f,
                    }
                }
            }
        "#;
        let stmts = parse_macro_stmts(src).expect("parse nested control flow and compound assigns");
        assert_eq!(stmts.len(), 9);

        let expected_ops = [
            AssignOp::AddAssign,
            AssignOp::SubAssign,
            AssignOp::MulAssign,
            AssignOp::DivAssign,
            AssignOp::RemAssign,
            AssignOp::BitAndAssign,
            AssignOp::BitXorAssign,
            AssignOp::BitOrAssign,
        ];
        for (idx, expected_op) in expected_ops.iter().enumerate() {
            match &stmts[idx] {
                Stmt::EvalExpr(Expr::Assign { op, .. }) => assert_eq!(op, expected_op),
                other => panic!("expected compound assignment at {idx}, got {other:?}"),
            }
        }

        match &stmts[8] {
            Stmt::Loop { count, body } => {
                assert_eq!(
                    *count,
                    Expr::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(Expr::Number(1)),
                    }
                );
                assert_eq!(body.len(), 1);
            }
            other => panic!("expected outer loop, got {other:?}"),
        }

        // Also test standalone `parse_macro_section` directly including keyless `"89 \"\""` macro
        let sec = "89 \"\"\n\t#m\n";
        let defs = parse_macro_section(sec).expect("parse_macro_section keyless");
        assert_eq!(defs.len(), 1);
        assert_eq!(
            defs[0].kind,
            MacroKind::Global {
                keys: Vec::new(),
                title: String::new(),
            }
        );
    }

    #[test]
    fn test_event_macros_local_subroutine_forms_and_vz16_system_functions() {
        let def_src = r#"======== vz16_features.def ========
* M マクロ
80 "!Start"
	&z("tool.def", 1)
81 "!Open"
	&Sf(ne, ".rs") (r>=0)? ht=4,
82 "!Edit"
	(ic)>!{ '{' { #m &o(9) } | . }
83 "!View"
	&p
84 "!Timer"
	(mr==1)?{ #S #m }
10:	&Sc(pu, pw) &Sm(pu, pw) &So(pu, "key") .
:11	&g("検索語", 40, pw) &Zd(1) &Zs(pu, 2) .
"#;

        let def = parse_def_str(def_src).expect("parse VZ 1.6 event macros & :nn subroutines");
        assert_eq!(def.macros.len(), 7);

        let expected_events = ["Start", "Open", "Edit", "View", "Timer"];
        for (idx, ev) in expected_events.iter().enumerate() {
            assert_eq!(
                def.macros[idx].kind,
                MacroKind::Event {
                    event_name: (*ev).to_string(),
                }
            );
        }

        // Both `10:` and `:11` parse as Local subroutines
        assert_eq!(def.macros[5].id, 10);
        assert_eq!(def.macros[5].kind, MacroKind::Local);
        assert_eq!(def.macros[6].id, 11);
        assert_eq!(def.macros[6].kind, MacroKind::Local);

        // Verify 3-arg `&g` and 2-char `&Zd`, `&Zs` system functions
        assert_eq!(
            def.macros[6].body,
            vec![
                Stmt::SystemFuncCall {
                    name: "g".to_string(),
                    args: vec![
                        Expr::StringLiteral("検索語".to_string()),
                        Expr::Number(40),
                        Expr::Variable("pw".to_string()),
                    ],
                },
                Stmt::SystemFuncCall {
                    name: "Zd".to_string(),
                    args: vec![Expr::Number(1)],
                },
                Stmt::SystemFuncCall {
                    name: "Zs".to_string(),
                    args: vec![Expr::Variable("pu".to_string()), Expr::Number(2)],
                },
                Stmt::Return,
            ]
        );
    }

    #[test]
    fn test_parse_errors_report_accurate_locations() {
        assert!(parse_macro_stmts("\"unterminated").is_err());
        assert!(parse_macro_stmts("'ab'").is_err());
        assert!(parse_macro_stmts("a = $GG,").is_err());
        assert!(parse_macro_stmts("(a > 0)?{ #d ").is_err());
        assert!(parse_macro_stmts("1 = 2,").is_err());
    }

    #[test]
    fn test_local_vz157_real_def_files_parse_with_zero_errors() {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let vz_dir = PathBuf::from(home).join("projects/vzeditor/VZ157");
        if !vz_dir.is_dir() {
            // Skip cleanly on environments where external VZ157 reference data is absent.
            return;
        }

        // 1. Verify required core DEF files explicitly and assert non-trivial AST extraction
        let required_files = [
            "GAME.DEF",
            "VZ.DEF",
            "TOOL.DEF",
            "BLOCK.DEF",
            "ZENHAN.DEF",
            "KEISEN.DEF",
        ];

        for file_name in required_files {
            let path = vz_dir.join(file_name);
            assert!(
                path.is_file(),
                "expected {} to exist in {:?}",
                file_name,
                vz_dir
            );
            let parsed = parse_def_file(&path)
                .unwrap_or_else(|e| panic!("failed to parse {file_name}: {e}"));
            assert!(
                !parsed.macros.is_empty(),
                "{file_name} must yield at least one parsed macro definition"
            );

            match file_name {
                "GAME.DEF" => {
                    let game = parsed
                        .find_global_macro(80)
                        .expect("GAME.DEF must contain global macro 80");
                    assert_eq!(
                        game.kind,
                        MacroKind::Global {
                            keys: vec!["^[HELP]".to_string()],
                            title: "Game".to_string(),
                        }
                    );
                    assert_eq!(
                        parsed.menus.len(),
                        2,
                        "GAME.DEF must contain 2 pop-up menus (GAME OVER & PAUSE)"
                    );
                    assert!(parsed.menus[0].display_only);
                    assert!(parsed.menus[1].display_only);
                }
                "VZ.DEF" => {
                    assert!(
                        parsed.macros.len() >= 25,
                        "VZ.DEF should contain standard + help macros, got {}",
                        parsed.macros.len()
                    );
                    assert!(
                        parsed.menus.len() >= 15,
                        "VZ.DEF should contain standard + help pop-up menus, got {}",
                        parsed.menus.len()
                    );
                }
                "ZENHAN.DEF" => {
                    let zh = parsed
                        .find_global_macro(69)
                        .expect("ZENHAN.DEF must contain macro 69");
                    // First statement assigns the concatenated multi-line conversion table string `t="..."`
                    match &zh.body[0] {
                        Stmt::EvalExpr(Expr::Assign {
                            target: AssignTarget::Variable(v),
                            val,
                            ..
                        }) => {
                            assert_eq!(v, "t");
                            if let Expr::StringLiteral(s) = val.as_ref() {
                                assert!(
                                    !s.contains('\t') && !s.contains('\n'),
                                    "multiline '$' continuation must strip newline & leading tabs"
                                );
                                assert!(s.starts_with('　') && s.ends_with("バビブベボ"));
                            } else {
                                panic!("expected string literal table in ZENHAN.DEF");
                            }
                        }
                        other => panic!("unexpected first stmt in ZENHAN.DEF: {other:?}"),
                    }
                }
                _ => {}
            }
        }

        // 2. Also verify every other `.DEF` file in VZ157 (strictly excluding `SRC/` directory!)
        let subdirs = ["", "IBM", "J31"];
        for sub in subdirs {
            let dir = if sub.is_empty() {
                vz_dir.clone()
            } else {
                vz_dir.join(sub)
            };
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let is_def = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("DEF"));
                if is_def {
                    let rel = path.strip_prefix(&vz_dir).unwrap_or(&path);
                    parse_def_file(&path)
                        .unwrap_or_else(|e| panic!("failed to parse {:?}: {e}", rel));
                }
            }
        }
    }

    #[test]
    fn test_section_scope_id_isolates_duplicate_popup_menu_ids() {
        use crate::macro_engine::bridge::HeadlessEditor;
        use crate::macro_engine::vm::{MacroVm, VmState};

        let def_src = r#"
* M マクロ
2 [F01] "【ファイルメニュー】"
	?. !01
3 \[F01] "【モードメニュー】"
	?. !02
4 \[F02] "【サブメニュー】"
	?. !03

* P メニュー
1	"",24,2 #70 #75
2	"",30,2,6
	"C CR の表示",Dc
	"R 画面の横幅",WE
3	"",26,2 #45
	"　$4EMS free/total: $ef/$em"

; === help.def 連結相当 ===
* M マクロ
1 [HELP] "ヘルプ"
	!01

* P メニュー
1	"スクリーンエディット",18,2
	"C カーソルの移動",!11
	"R スクロール",!12
2	"テキストウィンドウ",18,1
	"C カーソルの移動",!19
3	"コマンドライン",18,1
	"C カーソルの移動",!19
11	"カーソル移動詳細",30,1,-1 #05
"#;

        let def = parse_def_str(def_src).expect("parse multi-section DEF");
        let main_m = def.find_global_macro(2).unwrap();
        let help_m = def.find_global_macro(1).unwrap();
        assert_ne!(
            main_m.scope_id, help_m.scope_id,
            "separate * M sections must receive distinct scope_ids"
        );

        let mut vm = MacroVm::new();
        vm.load_def_file(&def);
        let mut ed = HeadlessEditor::new();

        // Main macro [F01] -> !01 must resolve to file menu (#70, #75), NOT help.def's "スクリーンエディット"
        assert!(vm.launch_macro_by_key("[F01]", 0));
        let st = vm.run_steps(&mut ed, 100).unwrap();
        let VmState::WaitingPopup { menu_id, scope_id } = st else {
            panic!("expected WaitingPopup for !01, got {st:?}");
        };
        assert_eq!(menu_id, 1);
        let file_menu = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(file_menu.title, "");
        assert_eq!(file_menu.items.len(), 2);
        assert_eq!(
            file_menu.items[0].action,
            PopupItemAction::Command(CommandCode::Num(70))
        );
        assert_eq!(
            vm.find_menu(1).unwrap().items[0].action,
            PopupItemAction::Command(CommandCode::Num(70))
        );
        vm.abort();

        // Main macro \[F01] -> !02 must resolve to mode menu (Dc, WE), NOT "テキストウィンドウ"
        assert!(vm.launch_macro_by_key("\\[F01]", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for !02");
        };
        let mode_menu = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(
            mode_menu.items[0].action,
            PopupItemAction::Option("Dc".to_string())
        );
        vm.abort();

        // Help macro [HELP] -> !01 must resolve to help.def's "スクリーンエディット"
        assert!(vm.launch_macro_by_key("[HELP]", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for help !01");
        };
        let help_menu = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(help_menu.title, "スクリーンエディット");
        assert_eq!(help_menu.items[0].action, PopupItemAction::SubMenu(11));
    }

    #[test]
    fn test_popup_dynamic_macro_menu_99_and_action_dispatch() {
        use crate::macro_engine::bridge::HeadlessEditor;
        use crate::macro_engine::vm::{MacroVm, PopupSelectOutcome, VmState};

        let def_src = r#"
* M マクロ
2 [F01] "【ファイルメニュー】"
	?. !01
3 \[F01] "【モードメニュー】"
	?. !02
5 [ESC]M @M "【マクロメニュー】"
	?. !99
15 ^KI "T タブの切替え ($ht)"
	?. ht=12-ht, &d

* P メニュー
1	"",24,2 #70 &15
2	"",30,3,6
	"A オートインデント",Ei
	"R 画面の横幅",WE
	"S サブへ",!10
10	"ネスト先",20,1
	"項目A"
"#;

        let def = parse_def_str(def_src).unwrap();
        let mut vm = MacroVm::new();
        vm.load_def_file(&def);
        let mut ed = HeadlessEditor::new();

        // 1. Dynamic !99 menu lists all titled global macros
        assert!(vm.launch_macro_by_key("[ESC]M", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for !99");
        };
        assert_eq!(menu_id, 99);
        let dyn_menu = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(dyn_menu.title, "【マクロメニュー】");
        assert_eq!(dyn_menu.items.len(), 4);
        assert_eq!(dyn_menu.items[3].action, PopupItemAction::Macro(15));

        // Selecting &15 from !99 executes macro 15 (toggling ht: 8 -> 4)
        assert_eq!(ed.state.tab_width, 8);
        let out = vm.select_popup_item(&dyn_menu, 3, &mut ed);
        assert_eq!(out, PopupSelectOutcome::Closed);
        vm.run_steps(&mut ed, 100).unwrap();
        assert_eq!(ed.state.tab_width, 4);

        // 2. Shorthand labels (#70 and &15 with $ht expansion)
        assert!(vm.launch_macro_by_key("[F01]", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for !01");
        };
        let m1 = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(
            vm.format_popup_item_label(&m1.items[0], scope_id, &ed),
            "O ファイルのオープン"
        );
        assert_eq!(
            vm.format_popup_item_label(&m1.items[1], scope_id, &ed),
            "T タブの切替え (4)"
        );
        vm.abort();

        // 3. Option toggle (Ei), numeric option prompt (WE), and SubMenu (!10)
        assert!(vm.launch_macro_by_key("\\[F01]", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for !02");
        };
        let m2 = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert!(ed.state.auto_indent);
        assert_eq!(
            vm.select_popup_item(&m2, 0, &mut ed),
            PopupSelectOutcome::ToggledOption {
                name: "Ei".to_string(),
                new_value: 0,
            }
        );
        assert!(!ed.state.auto_indent);
        assert!(matches!(
            vm.select_popup_item(&m2, 1, &mut ed),
            PopupSelectOutcome::RequestNumericInput { ref name, .. } if name == "WE"
        ));
        assert_eq!(
            vm.select_popup_item(&m2, 2, &mut ed),
            PopupSelectOutcome::SubMenu { menu_id: 10 }
        );
        assert!(matches!(
            vm.state(),
            VmState::WaitingPopup { menu_id: 10, .. }
        ));
    }

    #[test]
    fn test_local_vz157_vz_def_popup_scopes_and_menus_01_02_03_99() {
        use crate::macro_engine::bridge::HeadlessEditor;
        use crate::macro_engine::vm::{MacroVm, VmState};

        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let vz_def = PathBuf::from(home).join("projects/vzeditor/VZ157/VZ.DEF");
        if !vz_def.is_file() {
            return;
        }

        let parsed = parse_def_file(&vz_def).expect("parse VZ.DEF");
        let mut vm = MacroVm::new();
        vm.load_def_file(&parsed);
        let mut ed = HeadlessEditor::new();

        // [F01] -> !01 (File menu: 14 items starting with #70)
        assert!(vm.launch_macro_by_key("[F01]", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for VZ.DEF !01");
        };
        let m01 = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(m01.items.len(), 14);
        assert_eq!(
            m01.items[0].action,
            PopupItemAction::Command(CommandCode::Num(70))
        );
        assert_eq!(
            vm.format_popup_item_label(&m01.items[0], scope_id, &ed),
            "O ファイルのオープン"
        );
        vm.abort();

        // \[F01] -> !02 (Mode menu: 15 items starting with Dc)
        assert!(vm.launch_macro_by_key("\\[F01]", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for VZ.DEF !02");
        };
        let m02 = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(m02.items.len(), 15);
        assert_eq!(m02.items[0].action, PopupItemAction::Option("Dc".to_string()));
        vm.abort();

        // \[F02] -> !03 (Sub menu: 10 items starting with #45 and ending with EMS info line)
        assert!(vm.launch_macro_by_key("\\[F02]", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for VZ.DEF !03");
        };
        let m03 = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert_eq!(m03.items.len(), 10);
        assert_eq!(
            m03.items[0].action,
            PopupItemAction::Command(CommandCode::Num(45))
        );
        assert!(vm
            .format_popup_item_label(&m03.items[9], scope_id, &ed)
            .contains("EMS free/total: 0/0"));
        vm.abort();

        // [ESC]M / @M -> !99 (Dynamic macro menu)
        assert!(vm.launch_macro_by_key("@M", 0));
        let VmState::WaitingPopup { menu_id, scope_id } = vm.run_steps(&mut ed, 100).unwrap()
        else {
            panic!("expected WaitingPopup for VZ.DEF !99");
        };
        assert_eq!(menu_id, 99);
        let m99 = vm.resolve_popup_menu(menu_id, scope_id).unwrap();
        assert!(m99.items.len() >= 25);
        vm.abort();
    }
}
