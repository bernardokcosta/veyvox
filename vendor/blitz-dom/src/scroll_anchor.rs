//! Lists that hold still while their content changes, such as the messages of a chat.
//!
//! Not in Blitz: added for Veyvox. A browser has `overflow-anchor` for a part of this and
//! leaves the rest to scripts, which can only correct a frame that was drawn already. Here
//! the offset is corrected between layout and paint, so nothing ever jumps.
//!
//! - `data-scroll-anchor="end"` on a scroll container keeps it at its end while it is there,
//!   and otherwise holds the first row that is seen. With any other value it always holds a row.
//! - `data-scroll-row` on its descendants says what a row is.
//! - `data-scroll-here="<token> <offset>"` on a row scrolls to it, once for every new
//!   token. The offset is what is left free above the row, or `center`.
//!
//! The container gets a `scroll` event whenever its offset or the height of its content
//! changes, so that whoever fills it knows what is seen.
//!
//! `data-scroll-anchor` has to be set through [`DocumentMutator::set_attribute`]
//! (`crate::DocumentMutator`), not in a template that is cloned.

use blitz_traits::{
    events::{BlitzScrollEvent, DomEventData},
    node_id::NodeId,
};
use markup5ever::{LocalName, local_name};

use crate::{
    BaseDocument, Node,
    scrolling::{ScrollAnimationState, ScrollTarget},
    util::Point,
};

pub(crate) const ANCHOR: &str = "data-scroll-anchor";
const ROW: &str = "data-scroll-row";
const HERE: &str = "data-scroll-here";
/// Whoever is this close to the end, in CSS pixels, follows it.
const AT_END: f64 = 150.0;
const DIVISION: LocalName = local_name!("div");

/// The name of an attribute, compared without making an atom of it.
struct Name(&'static str);

impl PartialEq<LocalName> for Name {
    fn eq(&self, other: &LocalName) -> bool {
        &**other == self.0
    }
}

fn attribute<'a>(node: &'a Node, name: &'static str) -> Option<&'a str> {
    node.element_data()?.attr(Name(name))
}

/// What is remembered of a container from one layout to the next.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ScrollAnchor {
    rows: Vec<Row>,
    /// How far it could be scrolled.
    end: f64,
    height: f64,
    client_height: f64,
    /// The last request to scroll to a row that was followed.
    token: Option<String>,
    was_laid_out: bool,
}

/// Where a row is in the content of its container.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Row {
    id: NodeId,
    top: f64,
    height: f64,
}

/// A request to scroll to a row.
#[derive(Debug, Clone, PartialEq)]
struct Here {
    token: String,
    row: NodeId,
    /// What is left free above it, `None` to put it in the middle.
    offset: Option<f64>,
}

impl Here {
    fn read(row: NodeId, value: &str) -> Option<Self> {
        let (token, offset) = value.split_once(' ')?;
        Some(Self {
            token: token.to_owned(),
            row,
            offset: if offset == "center" {
                None
            } else {
                Some(offset.parse().ok()?)
            },
        })
    }
}

impl ScrollAnchor {
    /// The offset that shows after a layout what `offset` showed before it. `self` is what
    /// was there before, `now` what is there now.
    fn hold(&self, now: &Self, offset: f64, follows_end: bool) -> f64 {
        if !self.was_laid_out {
            return now.end;
        }
        let is_same = self.end == now.end && self.client_height == now.client_height;
        if follows_end && !is_same && self.end - offset <= AT_END {
            return now.end;
        }
        let seen = self
            .rows
            .iter()
            .filter(|row| row.top + row.height > offset);
        let moved = seen
            .filter_map(|before| {
                let row = now.rows.iter().find(|row| row.id == before.id)?;
                Some(row.top - before.top)
            })
            .next();
        offset + moved.unwrap_or(0.0)
    }

    fn offset_of(&self, here: &Here) -> Option<f64> {
        let row = self.rows.iter().find(|row| row.id == here.row)?;
        let free = here
            .offset
            .unwrap_or((self.client_height - row.height) / 2.0);
        Some(row.top - free)
    }
}

impl BaseDocument {
    /// Where the anchored containers are, before a layout may cut their offset short.
    pub(crate) fn anchored_offsets(&mut self) -> Vec<(NodeId, f64)> {
        let nodes = &self.nodes;
        self.scroll_anchors.retain(|id, _| nodes.contains_key(*id));
        self.scroll_anchors
            .keys()
            .filter(|id| nodes[**id].flags.is_in_document())
            .map(|id| (*id, nodes[*id].scroll_offset().y))
            .collect()
    }

    /// Scrolls the anchored containers to where they show what they showed before.
    pub(crate) fn hold_scroll_anchors(&mut self, before: Vec<(NodeId, f64)>) {
        for (id, offset) in before {
            let Some(old) = self.scroll_anchors.remove(&id) else {
                continue;
            };
            let (mut now, here) = self.measure_anchor(id);
            let follows_end = attribute(&self.nodes[id], ANCHOR) == Some("end");

            let here = here.filter(|here| Some(&here.token) != old.token.as_ref());
            let wanted = here.as_ref().and_then(|here| now.offset_of(here));
            let held = old.hold(&now, offset, follows_end);
            let y = wanted.unwrap_or(held).clamp(0.0, now.end);
            if wanted.is_some() {
                self.stop_scroll_animation(id);
            } else {
                self.shift_scroll_animation(id, held - offset);
            }

            now.token = here
                .filter(|_| wanted.is_some())
                .map(|here| here.token)
                .or(old.token);
            let is_news = !old.was_laid_out
                || old.height != now.height
                || old.client_height != now.client_height;
            self.scroll_anchors.insert(id, now);

            let x = self.nodes[id].scroll_offset().x;
            let has_moved = self.write_scroll_offset(ScrollTarget::Node(id), Point { x, y });
            if is_news && !has_moved {
                self.tell_scroll_offset(id);
            }
        }
    }

    fn measure_anchor(&self, id: NodeId) -> (ScrollAnchor, Option<Here>) {
        let node = &self.nodes[id];
        let mut now = ScrollAnchor {
            end: node.scroll_range().1.y,
            height: node.scroll_height() as f64,
            client_height: node.final_layout().size.height as f64,
            was_laid_out: true,
            ..ScrollAnchor::default()
        };
        let mut here = None;
        self.collect_rows(node, 0.0, &mut now.rows, &mut here);
        (now, here)
    }

    /// The rows below `parent`, whose content begins at `top`. A row has no rows in it.
    fn collect_rows(&self, parent: &Node, top: f64, rows: &mut Vec<Row>, here: &mut Option<Here>) {
        let children = parent.layout_children.borrow();
        for id in children.iter().flatten() {
            let Some(child) = self.nodes.get(*id) else {
                continue;
            };
            let layout = child.final_layout();
            let top = top + layout.location.y as f64;
            if attribute(child, ROW).is_some() {
                rows.push(Row {
                    id: *id,
                    top,
                    height: layout.size.height as f64,
                });
                let wanted = attribute(child, HERE);
                *here = wanted.and_then(|it| Here::read(*id, it)).or(here.take());
            } else if !child.is_element() || child.data.is_element_with_tag_name(&DIVISION) {
                self.collect_rows(child, top, rows, here);
            }
        }
    }

    fn stop_scroll_animation(&mut self, id: NodeId) {
        let target = match &self.scroll_animation {
            ScrollAnimationState::None => return,
            ScrollAnimationState::Fling(fling) => ScrollTarget::Node(fling.target),
            ScrollAnimationState::ScrollTo(scroll) => scroll.target,
        };
        if target == ScrollTarget::Node(id) {
            self.scroll_animation = ScrollAnimationState::None;
        }
    }

    /// A scroll that is under way goes on to the same content.
    fn shift_scroll_animation(&mut self, id: NodeId, by: f64) {
        if let ScrollAnimationState::ScrollTo(scroll) = &mut self.scroll_animation
            && scroll.target == ScrollTarget::Node(id)
        {
            scroll.start.y += by;
            scroll.end.y += by;
        }
    }

    fn tell_scroll_offset(&mut self, id: NodeId) {
        let node = &self.nodes[id];
        let layout = node.final_layout();
        let offset = *node.scroll_offset();
        let event = BlitzScrollEvent {
            scroll_top: offset.y,
            scroll_left: offset.x,
            scroll_width: node.scroll_width() as i32,
            scroll_height: node.scroll_height() as i32,
            client_width: layout.size.width as i32,
            client_height: layout.size.height as i32,
        };
        self.queue_ua_event(id, DomEventData::Scroll(event));
    }
}

#[cfg(test)]
mod tests {
    use blitz_traits::shell::{ColorScheme, Viewport};
    use markup5ever::{QualName, ns};

    use super::*;
    use crate::{DocumentConfig, ScrollBehavior, qual_name};

    const ROW_HEIGHT: usize = 100;
    const VIEW: usize = 300;

    fn data(name: &str) -> QualName {
        QualName::new(None, ns!(), LocalName::from(name))
    }

    struct List {
        document: BaseDocument,
        list: NodeId,
        rows: Vec<NodeId>,
    }

    impl List {
        fn new(mode: &str, rows: usize) -> Self {
            let mut document = BaseDocument::new(DocumentConfig {
                viewport: Some(Viewport::new(800, 600, 1.0, ColorScheme::Light)),
                ..Default::default()
            });
            let root = document.root_node().id;
            let mut mutator = document.mutate();
            let html = mutator.create_element(qual_name!("html"), vec![]);
            let list = mutator.create_element(qual_name!("div"), vec![]);
            mutator.set_attribute(list, data(ANCHOR), mode);
            mutator.set_style_property(list, "display", "block");
            mutator.set_style_property(list, "overflow-y", "scroll");
            mutator.set_style_property(list, "height", &format!("{VIEW}px"));
            mutator.append_children(html, &[list]);
            mutator.append_children(root, &[html]);
            drop(mutator);

            let mut this = Self {
                document,
                list,
                rows: Vec::new(),
            };
            for _ in 0..rows {
                this.append();
            }
            this.document.resolve(0.0);
            this
        }

        fn row(&mut self) -> NodeId {
            let mut mutator = self.document.mutate();
            let row = mutator.create_element(qual_name!("div"), vec![]);
            mutator.set_attribute(row, data(ROW), "");
            mutator.set_style_property(row, "display", "block");
            mutator.set_style_property(row, "height", &format!("{ROW_HEIGHT}px"));
            row
        }

        fn append(&mut self) {
            let row = self.row();
            let list = self.list;
            self.document.mutate().append_children(list, &[row]);
            self.rows.push(row);
        }

        fn prepend(&mut self) {
            let row = self.row();
            let first = self.rows[0];
            self.document.mutate().insert_nodes_before(first, &[row]);
            self.rows.insert(0, row);
        }

        fn grow(&mut self, row: usize) {
            let row = self.rows[row];
            let mut mutator = self.document.mutate();
            mutator.set_style_property(row, "height", "250px");
        }

        fn scroll_to(&mut self, y: f64) {
            self.document
                .scroll_to(self.list, 0.0, y, ScrollBehavior::Instant);
        }

        fn resolved(&mut self) -> f64 {
            self.document.resolve(0.0);
            self.document.nodes[self.list].scroll_offset().y
        }
    }

    #[test]
    fn a_list_begins_at_its_end_and_follows_it() {
        let mut list = List::new("end", 10);
        assert_eq!(list.resolved(), 700.0);
        list.append();
        assert_eq!(list.resolved(), 800.0);
        list.scroll_to(660.0);
        list.append();
        assert_eq!(list.resolved(), 900.0);
    }

    #[test]
    fn a_small_step_up_stays_while_nothing_changes() {
        let mut list = List::new("end", 10);
        list.scroll_to(660.0);
        let row = list.rows[8];
        let mut mutator = list.document.mutate();
        mutator.set_style_property(row, "padding-top", "5px");
        mutator.set_style_property(row, "box-sizing", "border-box");
        drop(mutator);
        assert_eq!(list.resolved(), 660.0);
    }

    #[test]
    fn who_reads_further_up_keeps_what_they_see() {
        let mut list = List::new("end", 10);
        list.scroll_to(250.0);
        list.append();
        assert_eq!(list.resolved(), 250.0);
        list.prepend();
        assert_eq!(list.resolved(), 350.0);
        list.grow(1);
        assert_eq!(list.resolved(), 500.0);
        list.grow(9);
        assert_eq!(list.resolved(), 500.0);
    }

    #[test]
    fn the_next_row_holds_when_the_first_one_seen_is_gone() {
        let mut list = List::new("end", 10);
        list.scroll_to(250.0);
        let seen = list.rows.remove(2);
        list.document.mutate().remove_and_drop_node(seen);
        assert_eq!(list.resolved(), 150.0);
    }

    #[test]
    fn a_list_that_does_not_follow_its_end_holds_a_row_there() {
        let mut list = List::new("row", 10);
        assert_eq!(list.resolved(), 700.0);
        list.append();
        assert_eq!(list.resolved(), 700.0);
    }

    #[test]
    fn a_row_is_scrolled_to_once_for_every_request() {
        let mut list = List::new("end", 10);
        let here = |list: &mut List, value: &str| {
            let row = list.rows[4];
            let mut mutator = list.document.mutate();
            mutator.set_attribute(row, data(HERE), value);
            drop(mutator);
            list.resolved()
        };
        assert_eq!(here(&mut list, "a 64"), 336.0);
        list.scroll_to(0.0);
        assert_eq!(list.resolved(), 0.0);
        assert_eq!(here(&mut list, "b center"), 300.0);
    }

    #[test]
    fn whoever_fills_the_list_hears_of_every_change() {
        let mut list = List::new("end", 10);
        let heard = |list: &mut List| {
            std::iter::from_fn(|| list.document.pop_pending_event())
                .filter(|event| matches!(event.data, DomEventData::Scroll(_)))
                .count()
        };
        assert_eq!(heard(&mut list), 1);
        list.scroll_to(250.0);
        assert_eq!(heard(&mut list), 1);
        list.append();
        list.resolved();
        assert_eq!(heard(&mut list), 1);
        list.resolved();
        assert_eq!(heard(&mut list), 0);
    }
}
