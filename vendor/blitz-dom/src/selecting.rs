//! Veyvox: where a selection of text goes that is dragged over what is no text.

use blitz_traits::node_id::NodeId;
use markup5ever::local_name;
use style::{
    computed_values::{position::T as Position, visibility::T as Visibility},
    values::computed::{Overflow, UserSelect},
};

use crate::{BaseDocument, CopyStyleGetters, LocalName, Node};

/// The attribute of an element in which a selection can also begin beside the text, and which
/// one that began in it does not leave.
const SELECTS_AROUND: &str = "data-selects-around";

impl BaseDocument {
    /// Whether the text of this node can be selected. `user-select` is not inherited, but what
    /// says nothing does as what it is in.
    pub(crate) fn can_select_text(&self, node: NodeId) -> bool {
        for node in self.with_ancestors(node) {
            if node.data.is_element_with_tag_name(&local_name!("button")) {
                return false;
            }
            let says = node.primary_styles().map(|style| style.clone_user_select());
            match says {
                Some(UserSelect::None) => return false,
                Some(UserSelect::Auto) | None => {}
                Some(_) => return true,
            }
        }
        true
    }

    /// Where a selection begins that is pressed here. None where there is nothing to select.
    pub(crate) fn text_to_begin_at(&self, x: f32, y: f32) -> Option<(NodeId, usize)> {
        let hit = self.hit(x, y)?.node_id;
        if !self.can_select_text(hit) {
            return None;
        }
        self.find_text_position(x, y).or_else(|| {
            let around = self.element_that_selects_around(hit)?;
            self.nearest_text(around, x, y)
        })
    }

    /// Where a selection that began at `anchor` ends while the pointer is here, wherever that is.
    pub(crate) fn text_to_extend_to(
        &self,
        anchor: NodeId,
        x: f32,
        y: f32,
    ) -> Option<(NodeId, usize)> {
        let scope = self.selection_scope(anchor);
        let is_within = |node| self.with_ancestors(node).any(|node| node.id == scope);
        self.find_text_position(x, y)
            .filter(|(node, _)| is_within(*node) && self.can_select_text(*node))
            .or_else(|| self.nearest_text(scope, x, y))
    }

    /// Itself and what it is in, from the inside to the outside.
    fn with_ancestors(&self, node: NodeId) -> impl Iterator<Item = &Node> {
        let parent = |node: &&Node| self.get_node(node.layout_parent.get().or(node.parent)?);
        std::iter::successors(self.get_node(node), parent)
    }

    fn element_that_selects_around(&self, node: NodeId) -> Option<NodeId> {
        let name = LocalName::from(SELECTS_AROUND);
        let mut nodes = self.with_ancestors(node);
        nodes
            .find(|node| node.element_data().is_some_and(|it| it.has_attr(name.clone())))
            .map(|node| node.id)
    }

    /// What a selection does not leave: what asks for it, or else the nearest thing that scrolls
    /// or lies over the page.
    fn selection_scope(&self, node: NodeId) -> NodeId {
        if let Some(around) = self.element_that_selects_around(node) {
            return around;
        }
        let is_apart = |node: &&Node| {
            node.primary_styles().is_some_and(|style| {
                matches!(style.clone_overflow_y(), Overflow::Auto | Overflow::Scroll)
                    || style.get_box().position == Position::Fixed
            })
        };
        let scope = self.with_ancestors(node).find(is_apart);
        scope.map_or_else(|| self.root_node().id, |node| node.id)
    }

    /// The place in the text of `scope` that is the nearest: first by its height, as lines are
    /// read, then from side to side.
    fn nearest_text(&self, scope: NodeId, x: f32, y: f32) -> Option<(NodeId, usize)> {
        let mut nearest: Option<((f32, f32), (NodeId, usize))> = None;
        let mut left = vec![scope];
        while let Some(id) = left.pop() {
            let Some(node) = self.get_node(id) else {
                continue;
            };
            let is_hidden = node.primary_styles().is_some_and(|style| {
                style.clone_display().is_none() || style.clone_visibility() != Visibility::Visible
            });
            if is_hidden {
                continue;
            }
            if let Some(children) = node.layout_children.borrow().as_ref() {
                left.extend(children.iter().rev());
            }
            let Some((distance, offset)) = text_near(node, x, y) else {
                continue;
            };
            let is_nearer = nearest.is_none_or(|(best, _)| distance < best);
            if is_nearer && self.can_select_text(id) {
                nearest = Some((distance, (id, offset)));
            }
        }
        nearest.map(|(_, place)| place)
    }
}

/// How far the text of a node is from here, down or up and to the side, and the place in it that
/// is the nearest. None if it has no text of its own.
fn text_near(node: &Node, x: f32, y: f32) -> Option<((f32, f32), usize)> {
    if !node.flags.is_inline_root() {
        return None;
    }
    let inline = node.element_data()?.inline_layout_data.as_ref()?;
    if inline.text.is_empty() {
        return None;
    }
    let layout = node.final_layout();
    let origin = node.absolute_position(
        layout.content_box_x() - layout.location.x,
        layout.content_box_y() - layout.location.y,
    );
    let (width, height) = (layout.content_box_width(), layout.content_box_height());
    let (x, y) = (x - origin.x, y - origin.y);
    let beside = |at: f32, size: f32| (-at).max(at - size).max(0.0);
    let offset = node.text_offset_at_point(x, y)?;
    Some(((beside(y, height), beside(x, width)), offset))
}

#[cfg(test)]
mod tests {
    use blitz_traits::{
        events::{
            BlitzPointerEvent, BlitzPointerId, MouseEventButton, MouseEventButtons, PointerCoords,
        },
        shell::{ColorScheme, Viewport},
    };
    use keyboard_types::Modifiers;

    use super::*;
    use crate::{
        DocumentConfig, UserAgentStylesheet,
        events::pointer::{handle_pointerdown, handle_pointermove, record_pointerdown},
        qual_name,
    };

    const STYLE: &str = "
        html, body, div, p, input { display: block; margin: 0 }
        body { padding: 20px } p { height: 20px; margin-bottom: 20px }
        .apart { user-select: none } input { width: 200px; height: 20px }";

    /// Two lines of text with one between them that cannot be selected, 20 pixels from each
    /// other, and below them a field.
    fn page(selects_around: bool) -> BaseDocument {
        let mut doc = BaseDocument::new(DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            ..Default::default()
        });
        doc.add_user_agent_stylesheet(UserAgentStylesheet::parse(STYLE));
        let root = doc.root_node().id;
        let mut page = doc.mutate();
        let html = page.create_element(qual_name!("html"), vec![]);
        page.append_children(root, &[html]);
        let body = page.create_element(qual_name!("body"), vec![]);
        page.append_children(html, &[body]);
        let list = page.create_element(qual_name!("div"), vec![]);
        if selects_around {
            let name = markup5ever::QualName::new(None, markup5ever::ns!(), SELECTS_AROUND.into());
            page.set_attribute(list, name, "");
        }
        for (text, class) in [("first", ""), ("apart", "apart"), ("second", "")] {
            let line = page.create_element(qual_name!("p"), vec![]);
            page.set_attribute(line, qual_name!("class"), class);
            let inside = page.create_element(qual_name!("span"), vec![]);
            let text = page.create_text_node(text);
            page.append_children(inside, &[text]);
            page.append_children(line, &[inside]);
            page.append_children(list, &[line]);
        }
        let field = page.create_element(qual_name!("input"), vec![]);
        page.set_attribute(field, qual_name!("value"), "a field");
        page.append_children(body, &[list, field]);
        drop(page);
        doc.resolve(0.0);
        doc
    }

    fn press(doc: &mut BaseDocument, x: f32, y: f32) {
        let hit = doc.hit(x, y).map(|hit| hit.node_id);
        doc.set_mousedown_node_id(hit);
        let button = MouseEventButton::Main;
        record_pointerdown(doc, x, y, button);
        let root = doc.root_node().id;
        handle_pointerdown(doc, root, x, y, button, Modifiers::empty());
    }

    fn drag(doc: &mut BaseDocument, x: f32, y: f32) {
        let event = BlitzPointerEvent {
            id: BlitzPointerId::mouse(),
            is_primary: true,
            coords: PointerCoords {
                page_x: x,
                page_y: y,
                screen_x: x,
                screen_y: y,
                client_x: x,
                client_y: y,
            },
            button: MouseEventButton::Main,
            buttons: MouseEventButtons::Primary,
            mods: Modifiers::empty(),
            details: Default::default(),
            element: Default::default(),
            active_pointers: Default::default(),
        };
        let target = doc.root_node().id;
        handle_pointermove(doc, target, &event);
    }

    #[test]
    fn a_selection_follows_the_pointer_beside_and_between_the_lines() {
        let mut doc = page(false);

        press(&mut doc, 21.0, 30.0);
        drag(&mut doc, 390.0, 30.0);
        assert_eq!(doc.get_selected_text().as_deref(), Some("first"));
        drag(&mut doc, 390.0, 45.0);
        assert_eq!(doc.get_selected_text().as_deref(), Some("first"));
        drag(&mut doc, 390.0, 125.0);
        assert_eq!(doc.get_selected_text().as_deref(), Some("first\nsecond"));
        drag(&mut doc, 5.0, 30.0);
        assert_eq!(doc.get_selected_text(), None);
    }

    #[test]
    fn it_goes_on_outside_of_the_window() {
        let mut doc = page(false);

        press(&mut doc, 21.0, 30.0);
        drag(&mut doc, 900.0, 110.0);

        assert_eq!(doc.get_selected_text().as_deref(), Some("first\nsecond"));
    }

    #[test]
    fn it_begins_beside_the_text_only_where_that_was_asked_for() {
        for (selects_around, selected) in [(true, Some("first")), (false, None)] {
            let mut doc = page(selects_around);

            press(&mut doc, 300.0, 47.0);
            drag(&mut doc, 5.0, 30.0);

            assert_eq!(doc.get_selected_text().as_deref(), selected);
        }
    }

    #[test]
    fn what_cannot_be_selected_begins_nothing() {
        let mut doc = page(true);

        press(&mut doc, 21.0, 70.0);
        drag(&mut doc, 390.0, 110.0);

        assert_eq!(doc.get_selected_text(), None);
    }

    #[test]
    fn a_field_goes_on_selecting_outside_of_it() {
        let mut doc = page(true);

        press(&mut doc, 21.0, 150.0);
        drag(&mut doc, 390.0, 30.0);

        assert_eq!(doc.get_selected_text(), None);
        let field = doc.mousedown_node_id.unwrap();
        let input = doc.text_input_mut(field).unwrap();
        assert_eq!(input.editor.selected_text(), Some("a field"));
    }
}
