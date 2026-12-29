//! The tables of the languages, and what each of them has that no other has.

use super::{
    Ink, Kind, Reader,
    lexer::{Capitals, Quote, Rules, State, has, is_shouted, is_word, take_number, upcoming},
    markup, prose, sheets, yaml,
};

/// Which language somebody wrote behind the marks of a block.
#[derive(Debug, Clone, Copy)]
pub(super) enum Language {
    Words(&'static Rules),
    Markup,
    Sheet,
    Yaml,
    Prose,
}

impl Language {
    pub(super) fn of(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "rust" | "rs" => Self::Words(&RUST),
            "javascript" | "js" | "jsx" | "mjs" => Self::Words(&SCRIPT),
            "typescript" | "ts" | "flow" | "actionscript" => Self::Words(&TYPED),
            "tsx" => Self::Words(&TYPED_ELEMENTS),
            "coffeescript" | "coffee" => Self::Words(&COFFEE),
            "python" | "py" => Self::Words(&PYTHON),
            "json" | "webmanifest" => Self::Words(&JSON),
            "c" => Self::Words(&C),
            "cpp" => Self::Words(&CPP),
            "objectivec" | "objc" => Self::Words(&OBJECTIVE),
            "go" => Self::Words(&GO),
            "kotlin" | "kt" | "kts" => Self::Words(&KOTLIN),
            "swift" => Self::Words(&SWIFT),
            "sql" => Self::Words(&SQL),
            "graphql" => Self::Words(&GRAPH),
            "reason" => Self::Words(&REASON),
            "html" | "markup" | "xml" | "svg" | "mathml" | "ssml" | "atom" | "rss" => Self::Markup,
            "css" => Self::Sheet,
            "yaml" | "yml" => Self::Yaml,
            "markdown" | "md" => Self::Prose,
            _ => return None,
        })
    }

    pub(super) fn read(self, reader: &mut Reader<'_>, ink: &mut Ink) {
        match self {
            Self::Words(rules) => rules.read(reader, ink),
            Self::Markup => markup::read(reader, ink),
            Self::Sheet => sheets::read(reader, ink),
            Self::Yaml => yaml::read(reader, ink),
            Self::Prose => prose::read(reader, ink),
        }
    }
}

const DOUBLE: Quote = Quote::plain("\"");
const SINGLE: Quote = Quote::plain("'");

/// What most of them have.
const COMMON: Rules = Rules {
    line_comments: &["//"],
    block_comment: Some(("/*", "*/")),
    quotes: &[DOUBLE, SINGLE],
    keywords: "",
    soft_keywords: "",
    constants: "true false",
    builtins: "",
    word_signs: "",
    signs: "",
    marks: "( ) { } [ ] , ; .",
    types_after: "",
    functions_after: "",
    capitals: Capitals::Nothing,
    is_calling: true,
    ignores_case: false,
    own: |_, _, _| false,
    word: |_, _, _| None,
};

const RUST: Rules = Rules {
    quotes: &[Quote::long("\"")],
    keywords: "abstract as async await become box break const continue crate do dyn else enum \
               extern final fn for if impl in let loop macro match mod move mut override priv pub \
               ref return self Self static struct super trait try type typeof union unsafe \
               unsized use virtual where while yield bool char f32 f64 u8 u16 u32 u64 u128 usize \
               i8 i16 i32 i64 i128 isize str",
    marks: "-> :: ..= .. ( ) { } [ ] , ; . :",
    capitals: Capitals::Types,
    own: own_of_rust,
    ..COMMON
};

/// Attributes, macros, lifetimes, single signs, raw texts and the lines around what a closure takes.
fn own_of_rust(reader: &mut Reader<'_>, ink: &mut Ink, state: &State<'_>) -> bool {
    let rest = reader.rest();
    let mut it = reader.clone();
    if it.eat("#![") || it.eat("#[") {
        let Some(end) = it.closing('[', ']') else {
            return false;
        };
        reader.at = end + 1;
        ink.until(reader.at, Kind::Constant);
        return true;
    }
    let name = it.take(is_word);
    let is_macro = it.eat("!") && !it.rest().starts_with('=');
    if is_macro && !name.is_empty() && !has(RUST.keywords, name) {
        reader.at = it.at;
        ink.until(reader.at, Kind::Property);
        return true;
    }
    let mut it = reader.clone();
    if it.eat("'") {
        let is_escape = it.eat("\\");
        it.skip();
        if is_escape {
            it.take(|sign| sign != '\'' && sign != '\n');
        }
        if it.eat("'") {
            reader.at = it.at;
            ink.until(reader.at, Kind::Text);
        } else {
            reader.at += 1;
            reader.take(is_word);
            ink.until(reader.at, Kind::Property);
        }
        return true;
    }
    if it.eat("|") && !rest.starts_with("||") {
        let begins = has("( , = move", state.last);
        let is_end = !begins && ends_closure(reader);
        if begins || is_end {
            reader.at = it.at;
            ink.until(reader.at, Kind::Mark);
            return true;
        }
        return false;
    }
    let mut it = reader.clone();
    if ["b\"", "b'", "r\"", "r#", "br\"", "br#", "c\""]
        .iter()
        .any(|it| rest.starts_with(it))
    {
        let prefix = it.take(|sign| matches!(sign, 'b' | 'r' | 'c'));
        let hashes = it.take(|sign| sign == '#');
        let quote = if it.eat("\"") {
            '"'
        } else if it.eat("'") {
            '\''
        } else {
            return false;
        };
        if prefix.contains('r') {
            let Some(end) = it.after(&format!("\"{hashes}")) else {
                return false;
            };
            it.at = end;
        } else {
            while let Some(sign) = it.next() {
                it.skip();
                if sign == '\\' {
                    it.skip();
                } else if sign == quote {
                    break;
                }
            }
        }
        reader.at = it.at;
        ink.until(reader.at, Kind::Text);
        return true;
    }
    false
}

/// Whether a line here is the second one of a closure.
fn ends_closure(reader: &Reader<'_>) -> bool {
    let line = reader.text.get(..reader.at).unwrap_or_default();
    let line = line.rsplit('\n').next().unwrap_or_default();
    let Some((before, taken)) = line.rsplit_once('|') else {
        return false;
    };
    let is_opened = before.trim_end().ends_with(['(', ',', '=']) || before.ends_with("move ");
    is_opened && !taken.contains(['(', '{', ';'])
}

const SCRIPT: Rules = Rules {
    quotes: &[DOUBLE, SINGLE, Quote::long("`").with_hole("${", '{', '}')],
    keywords: "await break case catch class const continue debugger default delete do else enum \
               export extends finally for function if implements import in instanceof interface \
               let new null package private protected public return static super switch this \
               throw try typeof undefined var void while with yield",
    soft_keywords: "as assert async from get of set",
    constants: "true false NaN Infinity console",
    signs: "...",
    marks: "?. ( ) { } [ ] , ; .",
    types_after: "class extends implements instanceof interface new",
    capitals: Capitals::Constants,
    own: |reader, ink, state| {
        read_pattern(reader, ink, state)
            || markup::read_element(&SCRIPT, reader, ink, state)
            || read_key(reader, ink, state)
    },
    word: |word, reader, state| {
        if begins_key(state) && reader.rest().trim_start().starts_with(':') {
            return Some(if is_function(reader) {
                Kind::Function
            } else {
                Kind::Property
            });
        }
        word_of_script(word, reader, state)
    },
    ..COMMON
};

const TYPED: Rules = Rules {
    keywords: "abstract await break case catch class const continue debugger declare default \
               delete do else enum export extends finally for function if implements import in \
               instanceof interface is keyof let new null package private protected public \
               readonly return require static super switch this throw try typeof undefined var \
               void while with yield",
    soft_keywords: "as assert asserts async from get infer module namespace of set type",
    builtins: "any array Array bigint boolean never number object Promise string symbol \
               unknown",
    types_after: "class extends implements instanceof interface new type",
    own: |reader, ink, state| {
        read_pattern(reader, ink, state)
            || markup::read_element(&TYPED_ELEMENTS, reader, ink, state)
            || read_decorator(reader, ink, Kind::Function)
    },
    word: |word, reader, state| {
        if reader.rest().starts_with('<') && calls_with_types(reader) && !is_known(word) {
            return Some(Kind::Function);
        }
        word_of_script(word, reader, state)
    },
    ..SCRIPT
};

const TYPED_ELEMENTS: Rules = Rules {
    capitals: Capitals::Types,
    ..TYPED
};

const COFFEE: Rules = Rules {
    line_comments: &["#"],
    block_comment: Some(("###", "###")),
    quotes: &[
        Quote::long("\"\"\"").with_hole("#{", '{', '}'),
        Quote::long("'''"),
        DOUBLE.with_hole("#{", '{', '}'),
        SINGLE,
    ],
    word: |_, _, _| None,
    own: read_pattern,
    ..SCRIPT
};

fn is_known(word: &str) -> bool {
    has(TYPED.keywords, word)
}

/// Behind a point is only a name. And `run = () => …` is a function too.
fn word_of_script(word: &str, reader: &Reader<'_>, state: &State<'_>) -> Option<Kind> {
    if state.last == "." || state.last == "?." {
        let is_call = upcoming(reader) == Some('(');
        return Some(if is_call { Kind::Function } else { Kind::Plain });
    }
    (!is_known(word) && is_function(reader)).then_some(Kind::Function)
}

/// Whether a name gets a function: `= (a) =>`, `= async a =>`, `: function`.
fn is_function(reader: &Reader<'_>) -> bool {
    let rest = reader.rest().trim_start();
    let Some(rest) = rest.strip_prefix(['=', ':']) else {
        return false;
    };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix("async").map_or(rest, str::trim_start);
    if rest.starts_with("function") {
        return true;
    }
    let taken = if rest.starts_with('(') {
        let inside = Reader { text: rest, at: 1 };
        inside.closing('(', ')').and_then(|end| rest.get(end + 1..))
    } else {
        let name = rest.find(|it| !is_word(it)).filter(|it| *it > 0);
        name.and_then(|end| rest.get(end..))
    };
    taken.is_some_and(|it| it.trim_start().starts_with("=>"))
}

/// Whether `<…>` in front of what a function gets is here.
fn calls_with_types(reader: &Reader<'_>) -> bool {
    let mut inside = reader.clone();
    inside.skip();
    let Some(end) = inside.closing('<', '>') else {
        return false;
    };
    let types = reader.text.get(inside.at..end).unwrap_or_default();
    let is_type = |it: char| is_word(it) || " ,.<>[]|&'\"".contains(it);
    types.chars().all(is_type)
        && reader
            .text
            .get(end + 1..)
            .is_some_and(|it| it.starts_with('('))
}

fn begins_key(state: &State<'_>) -> bool {
    has("{ ,", state.last)
}

/// A name in quotes for a value of an object.
fn read_key(reader: &mut Reader<'_>, ink: &mut Ink, state: &State<'_>) -> bool {
    let mut it = reader.clone();
    let quote = if it.eat("\"") {
        "\""
    } else if it.eat("'") {
        "'"
    } else {
        return false;
    };
    let line = it.within(it.end_of_line());
    let Some(end) = line.after(quote) else {
        return false;
    };
    let is_followed = reader
        .text
        .get(end..)
        .is_some_and(|it| it.trim_start().starts_with(':'));
    let is_key = begins_key(state) && is_followed;
    if is_key {
        reader.at = end;
        ink.until(end, Kind::Property);
    }
    is_key
}

/// `/a pattern/g`, where no division can be.
fn read_pattern(reader: &mut Reader<'_>, ink: &mut Ink, state: &State<'_>) -> bool {
    let can_be = state.last.is_empty()
        || has("return typeof case in of", state.last)
        || state.last.ends_with([
            '(', ',', '=', ':', '[', '!', '&', '|', '?', '{', '}', ';', '>',
        ]);
    let mut it = reader.clone();
    if !can_be || !it.eat("/") {
        return false;
    }
    let mut is_in_class = false;
    while let Some(sign) = it.next() {
        it.skip();
        match sign {
            '\n' => return false,
            '\\' => it.skip(),
            '[' => is_in_class = true,
            ']' => is_in_class = false,
            '/' if !is_in_class => {
                it.take(|sign| sign.is_ascii_lowercase());
                reader.at = it.at;
                ink.until(it.at, Kind::Text);
                return true;
            }
            _ => {}
        }
    }
    false
}

fn read_decorator(reader: &mut Reader<'_>, ink: &mut Ink, kind: Kind) -> bool {
    let mut it = reader.clone();
    let is_one = it.eat("@") && !it.take(is_word).is_empty();
    if is_one {
        reader.at = it.at;
        ink.until(it.at, kind);
    }
    is_one
}

const PYTHON: Rules = Rules {
    line_comments: &["#"],
    block_comment: None,
    quotes: &[Quote::long("\"\"\""), Quote::long("'''"), DOUBLE, SINGLE],
    keywords: "and as assert async await break case class continue def del elif else except exec \
               finally for from global if import in is lambda match nonlocal not or pass print \
               raise return try while with yield",
    constants: "True False None",
    builtins: "__import__ abs all any apply ascii bin bool bytearray bytes callable chr \
               classmethod compile complex delattr dict dir divmod enumerate eval filter float \
               format frozenset getattr globals hasattr hash help hex id input int isinstance \
               issubclass iter len list locals map max memoryview min next object oct open ord \
               pow property range repr reversed round set setattr slice sorted staticmethod str \
               sum super tuple type vars zip",
    marks: "( ) { } [ ] , ; . :",
    signs: "->",
    types_after: "class",
    functions_after: "def",
    is_calling: false,
    own: own_of_python,
    ..COMMON
};

/// Decorators, and texts with letters in front.
fn own_of_python(reader: &mut Reader<'_>, ink: &mut Ink, _: &State<'_>) -> bool {
    if reader.rest().starts_with('@') && reader.begins_line() {
        reader.skip();
        reader.take(|it| is_word(it) || it == '.');
        ink.until(reader.at, Kind::Mark);
        return true;
    }
    let mut it = reader.clone();
    let prefix = it.take(|sign| "fFrRbBuU".contains(sign));
    if prefix.is_empty() || prefix.len() > 2 || !it.rest().starts_with(['"', '\'']) {
        return false;
    }
    let has_holes = prefix.contains(['f', 'F']);
    let is_raw = prefix.contains(['r', 'R']);
    PYTHON.quotes.iter().any(|quote| {
        let quote = Quote {
            has_escapes: !is_raw,
            hole: has_holes.then_some(("{", '{', '}')),
            ..*quote
        };
        quote.read(&PYTHON, &mut it, ink) && {
            reader.at = it.at;
            true
        }
    })
}

const JSON: Rules = Rules {
    quotes: &[DOUBLE],
    keywords: "null",
    marks: "{ } [ ] ,",
    is_calling: false,
    own: |reader, ink, _| {
        let mut it = reader.clone();
        if it.eat("-") && it.next().is_some_and(|sign| sign.is_ascii_digit()) {
            take_number(&mut it);
            reader.at = it.at;
            ink.until(it.at, Kind::Constant);
            return true;
        }
        let mut it = reader.clone();
        let is_name = DOUBLE.read(&JSON, &mut it, &mut Ink::default())
            && it.rest().trim_start().starts_with(':');
        if is_name {
            reader.at = it.at;
            ink.until(it.at, Kind::Property);
        }
        is_name
    },
    ..COMMON
};

const C: Rules = Rules {
    keywords: "_Alignas _Alignof _Atomic _Bool _Complex _Generic _Imaginary _Noreturn \
               _Static_assert _Thread_local __attribute__ asm auto break case char const continue \
               default do double else enum extern float for goto if inline int long register \
               return short signed sizeof static struct switch typedef typeof union unsigned void \
               volatile while",
    constants: "true false NULL EOF stdin stdout stderr __FILE__ __LINE__ __func__",
    signs: "->",
    types_after: "enum struct union",
    own: |reader, ink, _| read_directive(&C, reader, ink),
    ..COMMON
};

const CPP: Rules = Rules {
    keywords: "alignas alignof asm auto bool break case catch char char8_t char16_t char32_t \
               class co_await co_return co_yield concept const const_cast consteval constexpr \
               constinit continue decltype default delete do double dynamic_cast else enum \
               explicit export extern final float for friend goto if import inline int int8_t \
               int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t long module mutable \
               namespace new noexcept nullptr operator override private protected public register \
               reinterpret_cast requires return short signed sizeof static static_assert \
               static_cast struct switch template this thread_local throw try typedef typeid \
               typename union unsigned using virtual void volatile wchar_t while",
    constants: "true false NULL EOF stdin stdout stderr",
    signs: "->",
    marks: ":: ( ) { } [ ] , ; .",
    types_after: "class concept enum struct typename public private protected",
    own: |reader, ink, _| {
        let mut it = reader.clone();
        if it.eat("~") && !it.take(is_word).is_empty() && it.rest().starts_with('(') {
            reader.at = it.at;
            ink.until(it.at, Kind::Function);
            return true;
        }
        read_directive(&CPP, reader, ink)
    },
    ..COMMON
};

const OBJECTIVE: Rules = Rules {
    keywords: "asm auto break case char const continue default do double else enum extern float \
               for goto if in inline int long register return self short signed sizeof static \
               struct super switch typedef typeof union unsigned void volatile while",
    constants: "true false NULL EOF",
    marks: "( ) { } [ ] , ; . :",
    types_after: "",
    own: |reader, ink, _| {
        let mut it = reader.clone();
        if it.eat("@") && DOUBLE.read(&OBJECTIVE, &mut it, ink) {
            reader.at = it.at;
            return true;
        }
        read_decorator(reader, ink, Kind::Keyword) || read_directive(&OBJECTIVE, reader, ink)
    },
    ..C
};

/// A line for what runs before the compiler, such as `#include <stdio.h>`.
fn read_directive(rules: &Rules, reader: &mut Reader<'_>, ink: &mut Ink) -> bool {
    if !reader.rest().starts_with('#') || !reader.begins_line() {
        return false;
    }
    let end = reader.end_of_line();
    reader.skip();
    reader.take(|it| it == ' ');
    ink.until(reader.at, Kind::Property);
    let name = reader.take(is_word);
    ink.until(reader.at, Kind::Keyword);
    ink.on(Kind::Property, |ink| {
        if has("include import", name) {
            reader.take(|it| it == ' ');
            ink.until(reader.at, Kind::Plain);
            if reader.rest().starts_with('<')
                && let Some(close) = reader.within(end).after(">")
            {
                ink.until(close, Kind::Text);
                reader.at = close;
            }
        }
        rules.read(&mut reader.within(end), ink);
    });
    reader.at = end;
    true
}

const GO: Rules = Rules {
    quotes: &[DOUBLE, SINGLE, Quote::raw("`")],
    keywords: "break case chan const continue default defer else fallthrough for func go goto if \
               import interface map package range return select struct switch type var",
    constants: "_ iota nil true false",
    builtins: "append bool byte cap close complex complex64 complex128 copy delete error float32 \
               float64 int int8 int16 int32 int64 imag len make new panic print println real \
               recover rune string uint uint8 uint16 uint32 uint64 uintptr",
    signs: "... :=",
    marks: "( ) { } [ ] , ; . :",
    ..COMMON
};

const KOTLIN: Rules = Rules {
    quotes: &[
        Quote::raw("\"\"\"").with_hole("${", '{', '}'),
        DOUBLE.with_hole("${", '{', '}'),
        SINGLE,
    ],
    keywords: "abstract actual annotation as break by catch class companion const constructor \
               continue crossinline data do dynamic else enum expect external final finally for \
               fun get if import in infix init inline inner interface internal is lateinit \
               noinline null object open operator out override package private protected public \
               reified return sealed set super suspend tailrec this throw to try typealias val \
               var vararg when where while",
    signs: "..",
    own: |reader, ink, _| read_decorator(reader, ink, Kind::Text),
    word: |word, reader, state| {
        let is_plain = state.last == ".";
        let is_known = has(KOTLIN.keywords, word) && !is_plain;
        let takes_block = reader.rest().trim_start_matches(' ').starts_with('{');
        if !is_known && takes_block {
            return Some(Kind::Function);
        }
        (is_plain && upcoming(reader) != Some('(')).then_some(Kind::Plain)
    },
    ..COMMON
};

const SWIFT: Rules = Rules {
    quotes: &[
        Quote::long("\"\"\"").with_hole("\\(", '(', ')'),
        DOUBLE.with_hole("\\(", '(', ')'),
    ],
    keywords: "_ Any Protocol Self Type actor as assignment associatedtype associativity async \
               await break case catch class continue convenience default defer deinit didSet do \
               dynamic else enum extension fallthrough fileprivate final for func get guard \
               higherThan if import in indirect infix init inout internal is isolated lazy left \
               let lowerThan mutating none nonisolated nonmutating open operator optional \
               override postfix precedencegroup prefix private protocol public repeat required \
               rethrows return right safe self set some static struct subscript super switch \
               throw throws try typealias unowned unsafe var weak where while willSet",
    constants: "true false nil",
    signs: "...",
    marks: "( ) { } [ ] , ; . :",
    capitals: Capitals::Types,
    own: |reader, ink, _| read_decorator(reader, ink, Kind::Constant),
    ..COMMON
};

const SQL: Rules = Rules {
    line_comments: &["--", "//", "#"],
    quotes: &[Quote::long("\""), Quote::long("'")],
    keywords: "action add after all alter analyze any as asc authorization auto_increment \
               backup begin bigint binary bit blob bool boolean break btree bulk by call cascade \
               case chain char character check close cluster collate column columns \
               comment commit committed constraint contains continue convert create cross cube \
               current cursor cycle data database databases date datetime day deallocate dec \
               decimal declare default delete deny desc describe distinct do double drop dump \
               duplicate each else elseif enable end engine enum errors escape except exec \
               execute exists exit explain extended fetch fields file first fixed float following \
               for force foreign freeze from full function geometry goto grant group handler hash \
               having hour identity if ignore import index inner inout insert int integer \
               intersect interval into invoker isolation iterate join key keys kill language last \
               leave left level limit lines linestring load local lock logs longblob longtext \
               loop match matched medium mediumint merge minute mode modify month multi national \
               natural next no noncheck none now null numeric of off offset on online only open \
               option optionally order out outer outfile over partial partition percent pivot \
               plan point polygon preceding precision prepare prev primary print privileges proc \
               procedure public purge quick raiserror read real recursive references release \
               rename repeat replace replication require restore restrict return returning returns \
               revoke right rollback routine row rowcount rows rule save savepoint schema second \
               select serial serializable session set share show simple smallint snapshot some \
               soname sql start starting statistics status striped system table tables tablespace \
               temp temporary terminated text textsize then time timestamp tinyblob tinyint \
               tinytext to top tran transaction trigger truncate type unbounded uncommitted \
               undefined union unique unlock unpivot unsigned update usage use user using value \
               values varbinary varchar varcharacter varying view waitfor warnings when where \
               while with within work write year",
    word_signs: "and between div ilike in is like not or regexp rlike sounds xor",
    marks: "( ) ; [ ] , . `",
    ignores_case: true,
    ..COMMON
};

const GRAPH: Rules = Rules {
    line_comments: &["#"],
    block_comment: None,
    quotes: &[Quote::long("\"\"\""), DOUBLE],
    keywords: "directive enum extend fragment implements input interface mutation on query \
               repeatable scalar schema subscription type union",
    marks: "( ) { } [ ] , :",
    types_after: "enum implements input interface scalar type union on",
    functions_after: "query mutation subscription fragment",
    is_calling: false,
    own: |reader, ink, _| {
        let mut it = reader.clone();
        let is_name = it.eat("...") || it.eat("$") || it.eat("@");
        if is_name {
            it.take(is_word);
            reader.at = it.at;
            ink.until(it.at, Kind::Function);
        }
        is_name
    },
    word: |word, reader, state| {
        if has("query mutation subscription", word) && upcoming(reader) == Some(':') {
            return Some(Kind::Constant);
        }
        if has(GRAPH.constants, word) || has(GRAPH.keywords, word) {
            return None;
        }
        if state.last == "[" || is_shouted(word) && state.last != ":" {
            return Some(Kind::Constant);
        }
        match upcoming(reader) {
            Some(':') => Some(Kind::Constant),
            Some('}' | '.') if state.last != ":" => Some(Kind::Property),
            _ => None,
        }
    },
    ..COMMON
};

const REASON: Rules = Rules {
    keywords: "and as assert begin class constraint do done downto else end exception external \
               for fun function functor if in include inherit initializer lazy let method module \
               mutable new nonrec object of open or private rec sig struct switch then to try \
               type val virtual when while with",
    ..COMMON
};
