//! What the text of a message says, as a tree of what to draw.

use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::LazyLock};

use comrak::{
    Arena, Options,
    nodes::{ListType, Node, NodeValue, TableAlignment},
    parse_document,
};
use veyvox_domain::{
    ids::UserId,
    mentions::{Part, RoleMention, parts},
};

use super::emoji::replace;

/// Links that this writes itself before the text is read, for what Markdown would
/// otherwise take apart.
const PERSON: &str = "mention://";
const GROUP: &str = "mass-mention://";
/// What a link may lead to. Everything else is only text.
const SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];
/// How many texts are kept that were read already.
const KEPT: usize = 500;

/// Something with lines of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    Paragraph(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    Quote(Vec<Block>),
    Code {
        /// What it is written in, if somebody said it.
        language: Option<String>,
        text: String,
    },
    List {
        /// The first number, for a list with numbers.
        start: Option<usize>,
        items: Vec<Item>,
    },
    Table(Vec<Row>),
    Rule,
}

/// A point of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    /// Whether it is done, for something to do.
    pub(crate) is_done: Option<bool>,
    /// Without space between its paragraphs.
    pub(crate) is_tight: bool,
    pub(crate) blocks: Vec<Block>,
}

/// A row of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) is_head: bool,
    pub(crate) cells: Vec<Cell>,
}

/// A cell of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cell {
    /// The value of `text-align`, if somebody said it.
    pub(crate) align: Option<&'static str>,
    pub(crate) content: Vec<Inline>,
}

/// Something in a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Inline {
    /// Line breaks in it are shown.
    Text(String),
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
    Struck(Vec<Inline>),
    Code(String),
    Link {
        /// `None` for an address that is not to be opened.
        address: Option<String>,
        content: Vec<Inline>,
    },
    Picture {
        address: String,
        description: String,
    },
    Person(UserId),
    Role(RoleMention),
    Everyone(String),
}

/// Reads a text, or finds what it said when it was read before.
pub(crate) fn read(source: &str) -> Rc<[Block]> {
    thread_local! {
        static READ: RefCell<VecDeque<(String, Rc<[Block]>)>> = RefCell::default();
    }
    READ.with_borrow_mut(|read| {
        if let Some((_, blocks)) = read.iter().rev().find(|(text, _)| text == source) {
            return Rc::clone(blocks);
        }
        let blocks: Rc<[Block]> = parse(source).into();
        if read.len() == KEPT {
            read.pop_front();
        }
        read.push_back((source.to_owned(), Rc::clone(&blocks)));
        blocks
    })
}

fn parse(source: &str) -> Vec<Block> {
    static OPTIONS: LazyLock<Options> = LazyLock::new(|| {
        let mut options = Options::default();
        options.extension.autolink = true;
        options.extension.strikethrough = true;
        options.extension.table = true;
        options.extension.tasklist = true;
        options.parse.escaped_char_spans = true;
        options
    });
    let arena = Arena::new();
    blocks(parse_document(&arena, &with_mentions(source), &OPTIONS))
}

/// Writes mentions as links, because Markdown reads `<@1>` as an address.
fn with_mentions(source: &str) -> String {
    parts(source)
        .map(|part| match part {
            Part::Text(text) => text.to_owned(),
            Part::User(id, _) => format!("[@{id}]({PERSON}{id})"),
            Part::Role(role, _) => format!("[@&{role}]({GROUP}&{role})"),
            Part::Everyone(word) => format!("[{word}]({GROUP}{})", word.trim_start_matches('@')),
        })
        .collect()
}

fn blocks(parent: Node<'_>) -> Vec<Block> {
    parent.children().filter_map(block).collect()
}

fn block(node: Node<'_>) -> Option<Block> {
    let data = node.data();
    Some(match &data.value {
        NodeValue::Paragraph => Block::Paragraph(inlines(node)),
        NodeValue::Heading(heading) => Block::Heading(heading.level, inlines(node)),
        NodeValue::BlockQuote => Block::Quote(blocks(node)),
        NodeValue::ThematicBreak(_) => Block::Rule,
        NodeValue::CodeBlock(code) => {
            let language = code.info.split_whitespace().next().map(str::to_owned);
            let text = code.literal.strip_suffix('\n').unwrap_or(&code.literal);
            Block::Code {
                language,
                text: text.to_owned(),
            }
        }
        NodeValue::List(list) => Block::List {
            start: (list.list_type == ListType::Ordered).then_some(list.start),
            items: node.children().map(|it| item(it, list.tight)).collect(),
        },
        NodeValue::Table(table) => {
            let rows = node.children();
            Block::Table(rows.map(|it| row(it, &table.alignments)).collect())
        }
        // It is written, not meant.
        NodeValue::HtmlBlock(html) => {
            Block::Paragraph(vec![Inline::Text(html.literal.trim_end().to_owned())])
        }
        _ => return None,
    })
}

fn item(node: Node<'_>, is_tight: bool) -> Item {
    let is_done = match &node.data().value {
        NodeValue::TaskItem(task) => Some(task.symbol.is_some()),
        _ => None,
    };
    Item {
        is_done,
        is_tight,
        blocks: blocks(node),
    }
}

fn row(node: Node<'_>, alignments: &[TableAlignment]) -> Row {
    let cells = node.children().enumerate().map(|(index, cell)| Cell {
        align: match alignments.get(index) {
            Some(TableAlignment::Left) => Some("left"),
            Some(TableAlignment::Center) => Some("center"),
            Some(TableAlignment::Right) => Some("right"),
            Some(TableAlignment::None) | None => None,
        },
        content: inlines(cell),
    });
    Row {
        is_head: matches!(&node.data().value, NodeValue::TableRow(row) if row.header),
        cells: cells.collect(),
    }
}

fn inlines(parent: Node<'_>) -> Vec<Inline> {
    let mut line = Line::default();
    for node in parent.children() {
        line.add(node);
    }
    line.end_text();
    line.done
}

/// Puts together what is one text for the reader, but several for Markdown.
#[derive(Default)]
struct Line {
    done: Vec<Inline>,
    text: String,
    /// Where colons in `text` were escaped.
    escaped: Vec<usize>,
}

impl Line {
    fn add(&mut self, node: Node<'_>) {
        let inline = match &node.data().value {
            NodeValue::Text(text) => return self.text.push_str(text),
            NodeValue::HtmlInline(html) => return self.text.push_str(html),
            NodeValue::SoftBreak | NodeValue::LineBreak => return self.text.push('\n'),
            NodeValue::Escaped => {
                for child in node.children() {
                    if let NodeValue::Text(text) = &child.data().value {
                        self.escaped.push(self.text.len());
                        self.text.push_str(text);
                    }
                }
                return;
            }
            NodeValue::Strong(_) => Inline::Bold(inlines(node)),
            NodeValue::Emph(_) => Inline::Italic(inlines(node)),
            NodeValue::Strikethrough(_) => Inline::Struck(inlines(node)),
            NodeValue::Code(code) => Inline::Code(code.literal.clone()),
            NodeValue::Link(link) => self::link(node, &link.url),
            NodeValue::Image(link) => Inline::Picture {
                address: link.url.clone(),
                description: plain(node),
            },
            _ => return,
        };
        self.end_text();
        self.done.push(inline);
    }

    fn end_text(&mut self) {
        if !self.text.is_empty() {
            let text = replace(&self.text, &self.escaped).into_owned();
            self.done.push(Inline::Text(text));
        }
        self.text.clear();
        self.escaped.clear();
    }
}

fn link(node: Node<'_>, address: &str) -> Inline {
    if let Some(id) = address.strip_prefix(PERSON).and_then(|id| id.parse().ok()) {
        return Inline::Person(id);
    }
    if let Some(group) = address.strip_prefix(GROUP) {
        let role = group.strip_prefix('&').and_then(|role| role.parse().ok());
        return role.map_or_else(|| Inline::Everyone(group.to_owned()), Inline::Role);
    }

    let text = plain(node);
    let is_its_address = [&text, &format!("mailto:{text}"), &format!("http://{text}")]
        .iter()
        .any(|it| it.as_str() == address);
    let lower = address.to_ascii_lowercase();
    Inline::Link {
        address: SCHEMES
            .iter()
            .any(|scheme| lower.starts_with(scheme))
            .then(|| address.to_owned()),
        // An address reads as it is, whatever is between its colons.
        content: if is_its_address {
            vec![Inline::Text(text)]
        } else {
            inlines(node)
        },
    }
}

/// The letters in it and nothing else.
fn plain(node: Node<'_>) -> String {
    let mut text = String::new();
    for node in node.descendants() {
        match &node.data().value {
            NodeValue::Text(part) => text.push_str(part),
            NodeValue::Code(code) => text.push_str(&code.literal),
            _ => {}
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn text(text: &str) -> Inline {
        Inline::Text(text.into())
    }

    fn line(source: &str) -> Vec<Inline> {
        match parse(source).as_slice() {
            [Block::Paragraph(line)] => line.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[rstest]
    #[case("**a**", Inline::Bold(vec![text("a")]))]
    #[case("*a*", Inline::Italic(vec![text("a")]))]
    #[case("~~a~~", Inline::Struck(vec![text("a")]))]
    #[case("`:wave:`", Inline::Code(":wave:".into()))]
    #[case("<@5>", Inline::Person(UserId::new(5)))]
    #[case("<@&owner>", Inline::Role(RoleMention::Owner))]
    #[case("@here", Inline::Everyone("here".into()))]
    #[case("a\nb", text("a\nb"))]
    #[case("a <b>c</b>", text("a <b>c</b>"))]
    #[case(r"\:wave: :wave:", text(":wave: 👋"))]
    fn what_a_line_says(#[case] source: &str, #[case] says: Inline) {
        assert_eq!(line(source), [says]);
    }

    #[rstest]
    #[case(
        "https://example.com/:wave:/",
        "https://example.com/:wave:/",
        "https://example.com/:wave:/"
    )]
    #[case("www.example.com", "http://www.example.com", "www.example.com")]
    #[case("alice@example.com", "mailto:alice@example.com", "alice@example.com")]
    #[case("[:wave:](https://example.com)", "https://example.com", "👋")]
    fn a_link_leads_somewhere(#[case] source: &str, #[case] to: &str, #[case] shows: &str) {
        let link = Inline::Link {
            address: Some(to.into()),
            content: vec![text(shows)],
        };
        assert_eq!(line(source), [link]);
    }

    #[test]
    fn a_link_to_something_that_runs_leads_nowhere() {
        let link = Inline::Link {
            address: None,
            content: vec![text("a")],
        };
        assert_eq!(line("[a](javascript:alert(1))"), [link]);
    }

    #[test]
    fn a_mention_in_code_is_text() {
        assert_eq!(line("`<@5>`"), [Inline::Code("<@5>".into())]);
    }

    #[test]
    fn blocks_keep_what_is_in_them() {
        let source = "# T\n> q\n\n```rust\nfn a() {}\n\n```\n3. a\n4. b\n\n---\n";
        let item = |it: &str| Item {
            is_done: None,
            is_tight: true,
            blocks: vec![Block::Paragraph(vec![text(it)])],
        };
        assert_eq!(
            parse(source),
            [
                Block::Heading(1, vec![text("T")]),
                Block::Quote(vec![Block::Paragraph(vec![text("q")])]),
                Block::Code {
                    language: Some("rust".into()),
                    text: "fn a() {}\n".into()
                },
                Block::List {
                    start: Some(3),
                    items: vec![item("a"), item("b")]
                },
                Block::Rule,
            ]
        );
    }

    #[test]
    fn a_thing_to_do_is_done_or_not() {
        let blocks = parse("- [x] a\n- [ ] b\n- c");
        let [Block::List { start: None, items }] = blocks.as_slice() else {
            panic!("{blocks:?}");
        };
        let done: Vec<_> = items.iter().map(|item| item.is_done).collect();
        assert_eq!(done, [Some(true), Some(false), None]);
    }

    #[test]
    fn a_table_has_a_head_and_sides() {
        let blocks = parse("|a|b|\n|-|-:|\n|1|2|");
        let [Block::Table(rows)] = blocks.as_slice() else {
            panic!("{blocks:?}");
        };
        assert!(rows[0].is_head);
        assert!(!rows[1].is_head);
        assert_eq!(rows[1].cells[1].align, Some("right"));
        assert_eq!(rows[1].cells[0].content, [text("1")]);
    }

    #[test]
    fn a_text_is_read_once() {
        assert!(Rc::ptr_eq(&read("**once**"), &read("**once**")));
    }
}
