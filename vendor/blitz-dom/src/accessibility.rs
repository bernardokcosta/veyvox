use crate::BoundingRect;
use crate::{
    BaseDocument, ElementData, Node as BlitzDomNode, NodeData, NodeId as BlitzDomNodeId, local_name,
};
use accesskit::{
    Action, Affine, Live, Node as AccessKitNode, NodeId, Rect, Role, Toggled, TreeId, TreeInfo,
    TreeUpdate,
};
use std::collections::{HashMap, HashSet};
use style::{properties::longhands::visibility, values::specified::box_::DisplayOutside};
use stylo_taffy::CopyStyleGetters;

/// The window itself. No element has this number.
const WINDOW: NodeId = NodeId(u64::MAX);

/// Veyvox: what is said about the page is what somebody can hear and use of it. The boxes
/// that only arrange others are left out, and the text of a line is said at once.
impl BaseDocument {
    pub fn build_accessibility_tree(&self) -> TreeUpdate {
        let mut teller = Teller::new(self);
        let children = teller.document();
        let focus = self.focus_node_id.filter(|id| teller.told.contains(id));

        let mut window = AccessKitNode::new(Role::Window);
        window.set_children(children);
        let (width, height) = self.viewport().window_size;
        let scale = self.viewport().scale_f64();
        window.set_transform(Affine::scale(scale));
        window.set_bounds(Rect {
            x0: 0.0,
            y0: 0.0,
            x1: f64::from(width) / scale,
            y1: f64::from(height) / scale,
        });
        let mut nodes = teller.nodes;
        nodes.push((WINDOW, window));

        TreeUpdate {
            tree_id: TreeId::ROOT,
            nodes,
            tree: Some(TreeInfo::new(WINDOW)),
            focus: focus.map_or(WINDOW, |id| NodeId(id.as_u64())),
        }
    }

    /// The element with this number in the tree, if it is still there.
    pub fn accessible_node(&self, id: NodeId) -> Option<BlitzDomNodeId> {
        let id = BlitzDomNodeId::from_u64(id.0);
        (id.as_u64() != WINDOW.0 && self.get_node(id).is_some()).then_some(id)
    }

    /// Scrolls whatever hides an element, until it is seen.
    pub fn reveal(&mut self, node_id: BlitzDomNodeId) {
        let mut around = self.get_node(node_id).and_then(|node| node.parent);
        while let Some(id) = around {
            let Some(node) = self.get_node(id) else {
                return;
            };
            around = node.parent;
            if !node.is_scroll_container() {
                continue;
            }
            let (Some(target), Some(view)) = (
                self.get_client_bounding_rect(node_id),
                self.get_client_bounding_rect(id),
            ) else {
                return;
            };
            let x = hidden_part(target.x, target.width, view.x, view.width);
            let y = hidden_part(target.y, target.height, view.y, view.height);
            if x != 0.0 || y != 0.0 {
                self.scroll_node_by(id, -x, -y);
            }
        }
    }

    /// The part of an element that no list around it hides. `None` if nothing of it is seen.
    pub fn seen_part(&self, node_id: BlitzDomNodeId) -> Option<BoundingRect> {
        let mut seen = self.get_client_bounding_rect(node_id)?;
        let mut around = self.get_node(node_id)?.parent;
        while let Some(node) = around.and_then(|id| self.get_node(id)) {
            around = node.parent;
            if node.is_scroll_container() {
                let view = self.get_client_bounding_rect(node.id)?;
                let (left, top) = (seen.x.max(view.x), seen.y.max(view.y));
                let right = (seen.x + seen.width).min(view.x + view.width);
                let bottom = (seen.y + seen.height).min(view.y + view.height);
                seen = BoundingRect {
                    x: left,
                    y: top,
                    width: right - left,
                    height: bottom - top,
                };
            }
        }
        (seen.width > 0.0 && seen.height > 0.0).then_some(seen)
    }

    fn referenced_dom_ids_to_node_ids<'a>(
        &'a self,
        nodes_reference: &'a str,
    ) -> impl Iterator<Item = BlitzDomNodeId> + 'a {
        nodes_reference
            .split_ascii_whitespace()
            .filter_map(|dom_id| self.nodes_to_id.get(dom_id)?.first().copied())
    }
}

/// How far a view has to go on until something in it is seen, or its beginning if it is
/// larger than the view.
fn hidden_part(start: f64, length: f64, view: f64, view_length: f64) -> f64 {
    if start < view || length > view_length {
        start - view
    } else {
        (start + length - view - view_length).max(0.0)
    }
}

/// What an element is for whoever hears the page.
enum Kind {
    /// Nothing at all, with everything in it.
    Nothing,
    /// Only a place for others.
    Place,
    /// Something of its own, and whether what is in it is no more than its name.
    Thing(Role, bool),
}

/// Text that is said at once.
struct Line {
    id: NodeId,
    text: FlatText,
    bounds: Rect,
}

/// The things below one thing.
#[derive(Default)]
struct Below {
    children: Vec<NodeId>,
    line: Option<Line>,
}

struct Teller<'a> {
    doc: &'a BaseDocument,
    nodes: Vec<(NodeId, AccessKitNode)>,
    /// The things that are told, to find where the focus is.
    told: HashSet<BlitzDomNodeId>,
    /// The way down to what is over everything else. What is beside it and before it cannot be
    /// used, and is not told.
    modal: Vec<BlitzDomNodeId>,
    /// The names of fields that have a `<label for>`.
    labels: HashMap<String, BlitzDomNodeId>,
}

impl<'a> Teller<'a> {
    fn new(doc: &'a BaseDocument) -> Self {
        let mut last = None;
        let mut labels = HashMap::new();
        let mut hidden = HashSet::new();
        doc.visit(|id, node| {
            if node.is_hidden_from_accessibility_tree()
                || node.parent.is_some_and(|parent| hidden.contains(&parent))
            {
                hidden.insert(id);
            } else if node.attr(local_name!("aria-modal")) == Some("true") {
                last = Some(id);
            }
            if let Some(field) = node.attr(local_name!("for")) {
                labels.insert(field.to_owned(), id);
            }
        });
        let way = std::iter::successors(last, |id| doc.nodes[*id].parent);
        Self {
            doc,
            nodes: Vec::new(),
            told: HashSet::new(),
            modal: way.collect(),
            labels,
        }
    }

    fn document(&mut self) -> Vec<NodeId> {
        let mut below = Below::default();
        self.children(self.doc.root_node(), &mut below);
        self.finish(below)
    }

    fn finish(&mut self, mut below: Below) -> Vec<NodeId> {
        self.end_line(&mut below);
        below.children
    }

    fn end_line(&mut self, below: &mut Below) {
        let Some(line) = below.line.take() else {
            return;
        };
        if line.text.text.is_empty() {
            return;
        }
        let mut label = AccessKitNode::new(Role::Label);
        label.set_value(line.text.text);
        label.set_bounds(line.bounds);
        self.nodes.push((line.id, label));
        below.children.push(line.id);
    }

    fn children(&mut self, node: &'a BlitzDomNode, below: &mut Below) {
        let over = node.children.iter().position(|id| self.modal.contains(id));
        for id in &node.children[over.unwrap_or(0)..] {
            self.tell(&self.doc.nodes[*id], below);
        }
    }

    fn tell(&mut self, node: &'a BlitzDomNode, below: &mut Below) {
        if let NodeData::Text(text) = &node.data {
            if let Some(line) = &mut below.line {
                line.text.push(&text.content);
                if !text.content.trim_ascii().is_empty() {
                    line.bounds = line.bounds.union(self.bounds_of_text(node));
                }
            } else if !text.content.trim_ascii().is_empty() {
                let mut flat = FlatText::default();
                flat.push(&text.content);
                below.line = Some(Line {
                    id: NodeId(node.id.as_u64()),
                    text: flat,
                    bounds: self.bounds_of_text(node),
                });
            }
            return;
        }
        let Some(element) = node.element_data() else {
            return;
        };
        if node.is_hidden_from_accessibility_tree() {
            return;
        }
        if &*element.name.local == "br" {
            if let Some(line) = &mut below.line {
                line.text.break_word();
            }
            return;
        }

        let (role, is_leaf) = match self.kind(node, element) {
            Kind::Nothing => return,
            Kind::Place if !self.scrolls(node) => {
                let is_block = !node.is_inline_level();
                if is_block {
                    self.end_line(below);
                }
                self.children(node, below);
                if is_block {
                    self.end_line(below);
                }
                return;
            }
            Kind::Place => (Role::ScrollView, false),
            Kind::Thing(role, is_leaf) => (role, is_leaf),
        };

        self.end_line(below);
        let id = NodeId(node.id.as_u64());
        self.told.insert(node.id);
        let mut thing = self.thing(node, element, role, is_leaf);
        if !is_leaf {
            let mut inside = Below::default();
            self.children(node, &mut inside);
            thing.set_children(self.finish(inside));
        }
        let says_nothing = thing.label().is_none()
            && thing.value().is_none()
            && thing.children().is_empty()
            && !thing.supports_action(Action::Click)
            && !thing.supports_action(Action::Focus);
        if says_nothing {
            self.told.remove(&node.id);
            return;
        }
        self.nodes.push((id, thing));
        below.children.push(id);
    }

    fn kind(&self, node: &BlitzDomNode, element: &ElementData) -> Kind {
        if element.attr(local_name!("aria-hidden")) == Some("true") {
            return Kind::Nothing;
        }
        let is_named = has_text(element.attr(local_name!("aria-label")))
            || element.attr(local_name!("aria-labelledby")).is_some();
        let name = &*element.name.local;
        let role = element
            .attr(local_name!("role"))
            .and_then(role_from_name)
            .or_else(|| role_from_element_data(element));
        match (name, role) {
            ("head" | "style" | "script" | "title", _) => return Kind::Nothing,
            // A drawing without a name only decorates.
            ("svg", role) if role != Some(Role::Image) || !is_named => {
                return if is_named {
                    Kind::Thing(Role::Image, true)
                } else {
                    Kind::Nothing
                };
            }
            ("img", _) if !is_named && !has_text(element.attr(local_name!("alt"))) => {
                return Kind::Nothing;
            }
            _ => {}
        }

        // What only hears a click is a button for whoever cannot see it.
        let is_pressed = |node| is_pressable(self.doc, node) && !self.has_things(node) && has_words(node);
        match role {
            Some(role) if is_whole(role) => Kind::Thing(role, !self.has_things(node)),
            Some(Role::Alert | Role::Status) => {
                Kind::Thing(role.unwrap_or_default(), !self.has_things(node))
            }
            Some(role) if is_place(role) && !is_named && !is_live(element) => {
                if is_pressed(node) {
                    Kind::Thing(Role::Button, true)
                } else if is_reached(node, element) {
                    Kind::Thing(Role::Group, false)
                } else {
                    Kind::Place
                }
            }
            Some(Role::GenericContainer) => Kind::Thing(Role::Group, false),
            Some(role) => Kind::Thing(role, is_field(role)),
            None if is_pressed(node) => Kind::Thing(Role::Button, true),
            None if is_named || is_live(element) || is_reached(node, element) => Kind::Thing(Role::Group, false),
            None => Kind::Place,
        }
    }

    /// Whether something is in it that somebody uses by itself.
    fn has_things(&self, node: &BlitzDomNode) -> bool {
        node.children.iter().any(|id| {
            let child = &self.doc.nodes[*id];
            let Some(element) = child.element_data() else {
                return false;
            };
            if element.attr(local_name!("aria-hidden")) == Some("true") {
                return false;
            }
            let role = element
                .attr(local_name!("role"))
                .and_then(role_from_name)
                .or_else(|| role_from_element_data(element));
            role.is_some_and(|role| is_field(role) || (is_whole(role) && role != Role::Image))
                || child.is_focussable()
                || self.has_things(child)
        })
    }

    fn scrolls(&self, node: &BlitzDomNode) -> bool {
        node.is_scroll_container()
            && (node.scroll_height() > node.client_height() + 1.0
                || node.scroll_width() > node.client_width() + 1.0)
    }

    fn thing(
        &self,
        node: &BlitzDomNode,
        element: &ElementData,
        role: Role,
        is_leaf: bool,
    ) -> AccessKitNode {
        let mut thing = AccessKitNode::new(role);
        thing.set_html_tag(element.name.local.to_string());
        thing.set_bounds(self.bounds(node));
        self.name(&mut thing, node, element, role, is_leaf);
        states(&mut thing, element, role);
        self.actions(&mut thing, node, element, role);

        if self.scrolls(node) {
            let (x, y) = (node.scroll_offset().x, node.scroll_offset().y);
            let most = |all: f32, seen: f32| f64::from((all - seen).max(0.0));
            let most_x = most(node.scroll_width(), node.client_width());
            let most_y = most(node.scroll_height(), node.client_height());
            thing.set_clips_children();
            thing.set_scroll_x(x);
            thing.set_scroll_x_min(0.0);
            thing.set_scroll_x_max(most_x);
            thing.set_scroll_y(y);
            thing.set_scroll_y_min(0.0);
            thing.set_scroll_y_max(most_y);
            for (is_possible, action) in [
                (x > 0.5, Action::ScrollLeft),
                (x < most_x - 0.5, Action::ScrollRight),
                (y > 0.5, Action::ScrollUp),
                (y < most_y - 0.5, Action::ScrollDown),
            ] {
                if is_possible {
                    thing.add_action(action);
                }
            }
        }
        thing
    }

    /// What it is called, and what more there is to say.
    fn name(
        &self,
        thing: &mut AccessKitNode,
        node: &BlitzDomNode,
        element: &ElementData,
        role: Role,
        is_leaf: bool,
    ) {
        let text_of = |id: BlitzDomNodeId| {
            let mut text = FlatText::default();
            self.doc.nodes[id].write_text_alternative(&mut text);
            text.text
        };
        let labelled_by = element.attr(local_name!("aria-labelledby")).map(|ids| {
            let mut text = FlatText::default();
            for id in self.doc.referenced_dom_ids_to_node_ids(ids) {
                self.doc.nodes[id].write_text_alternative(&mut text);
                text.break_word();
            }
            text.text
        });
        let own = labelled_by
            .or_else(|| element.attr(local_name!("aria-label")).map(str::to_owned))
            .or_else(|| element.attr(local_name!("alt")).map(str::to_owned));
        let placeholder = element.attr(local_name!("placeholder"));
        let title = element.attr(local_name!("title"));
        let label = own.filter(|it| has_text(Some(it))).or_else(|| {
            if is_field(role) {
                let id = element.attr(local_name!("id"));
                let outside = std::iter::successors(node.parent, |id| self.doc.nodes[*id].parent)
                    .find(|id| self.doc.nodes[*id].data.is_element_with_tag_name(&local_name!("label")));
                let label = id.and_then(|id| self.labels.get(id).copied()).or(outside);
                label
                    .map(text_of)
                    .filter(|text| !text.is_empty())
                    .or_else(|| placeholder.map(str::to_owned))
            } else if is_leaf || is_whole(role) {
                Some(text_of(node.id)).filter(|text| !text.is_empty())
            } else {
                None
            }
        });

        let description = element.attr(local_name!("aria-describedby")).map(|ids| {
            let mut text = FlatText::default();
            for id in self.doc.referenced_dom_ids_to_node_ids(ids) {
                self.doc.nodes[id].write_text_alternative(&mut text);
                text.break_word();
            }
            text.text
        });
        let description = description
            .or_else(|| element.attr(local_name!("aria-description")).map(str::to_owned));
        let (label, more) = match label {
            Some(label) => {
                let more = title.filter(|title| *title != label);
                (Some(label), more)
            }
            None => (title.map(str::to_owned), None),
        };
        if let Some(label) = label {
            thing.set_label(label);
        }
        if let Some(text) = description.or_else(|| more.map(str::to_owned)) {
            thing.set_description(text);
        }

        if is_field(role) {
            if let Some(input) = element.text_input_data() {
                // Of a password only how long it is.
                thing.set_value(input.editor.raw_text());
            }
            if let Some(placeholder) = placeholder {
                thing.set_placeholder(placeholder);
            }
        }
    }

    fn actions(
        &self,
        thing: &mut AccessKitNode,
        node: &BlitzDomNode,
        element: &ElementData,
        role: Role,
    ) {
        if element.attr(local_name!("disabled")).is_some()
            || element.attr(local_name!("aria-disabled")) == Some("true")
        {
            thing.set_disabled();
            return;
        }
        if is_control(role) || is_field(role) || is_pressable(self.doc, node) {
            thing.add_action(Action::Click);
        }
        if node.is_focussable() {
            thing.add_action(Action::Focus);
            if matches!(role, Role::Slider | Role::SpinButton) {
                thing.add_action(Action::Increment);
                thing.add_action(Action::Decrement);
            }
        }
        if has_menu(element) && role != Role::Menu {
            thing.add_action(Action::ShowContextMenu);
        }
        thing.add_action(Action::ScrollIntoView);
    }

    fn bounds(&self, node: &BlitzDomNode) -> Rect {
        self.doc
            .get_client_bounding_rect(node.id)
            .map(|rect| Rect {
                x0: rect.x,
                y0: rect.y,
                x1: rect.x + rect.width,
                y1: rect.y + rect.height,
            })
            .unwrap_or_default()
    }

    /// Text has no box of its own. That of the element it is in is close enough.
    fn bounds_of_text(&self, node: &BlitzDomNode) -> Rect {
        node.parent
            .map(|parent| self.bounds(&self.doc.nodes[parent]))
            .unwrap_or_default()
    }
}

fn states(thing: &mut AccessKitNode, element: &ElementData, role: Role) {
    let truth = |name| match element.attr(name)? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };
    if let Some(is_expanded) = truth(local_name!("aria-expanded")) {
        thing.set_expanded(is_expanded);
    }
    let is_current = element
        .attr(local_name!("aria-current"))
        .map(|current| current != "false");
    if let Some(is_selected) = truth(local_name!("aria-selected")).or(is_current) {
        thing.set_selected(is_selected);
    }
    let toggled = element
        .attr(local_name!("aria-checked"))
        .or_else(|| element.attr(local_name!("aria-pressed")))
        .and_then(|state| match state {
            "true" => Some(Toggled::True),
            "false" => Some(Toggled::False),
            "mixed" => Some(Toggled::Mixed),
            _ => None,
        })
        .or_else(|| element.checkbox_input_checked().map(Toggled::from));
    if let Some(toggled) = toggled {
        thing.set_toggled(toggled);
    }
    if truth(local_name!("aria-modal")) == Some(true) {
        thing.set_modal();
    }
    if truth(local_name!("aria-busy")) == Some(true) {
        thing.set_busy();
    }
    if truth(local_name!("aria-readonly")) == Some(true)
        || element.attr(local_name!("readonly")).is_some()
    {
        thing.set_read_only();
    }
    match (element.attr(local_name!("aria-live")), role) {
        (Some("assertive"), _) | (None, Role::Alert) => thing.set_live(Live::Assertive),
        (Some("polite"), _) | (None, Role::Status) => thing.set_live(Live::Polite),
        _ => {}
    }

    let number = |name| element.attr(name)?.parse::<f64>().ok();
    if let Some(value) = number(local_name!("aria-valuenow")) {
        thing.set_numeric_value(value);
        thing.set_min_numeric_value(number(local_name!("aria-valuemin")).unwrap_or(0.0));
        thing.set_max_numeric_value(number(local_name!("aria-valuemax")).unwrap_or(100.0));
    }
    if let Some(text) = element.attr(local_name!("aria-valuetext")) {
        thing.set_value(text);
    }

    let level = element
        .attr(local_name!("aria-level"))
        .and_then(|level| level.parse::<usize>().ok())
        // AccessKit counts from 0, and ARIA from 1.
        .and_then(|level| level.checked_sub(1))
        .or_else(|| default_level_for_tag(&element.name.local))
        .or_else(|| default_level_for_role(role));
    if let Some(level) = level {
        thing.set_level(level);
    }
}

fn has_text(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.trim_ascii().is_empty())
}

/// Whether there is something to say of what is in it.
fn has_words(node: &BlitzDomNode) -> bool {
    let mut text = FlatText::default();
    node.write_text_alternative(&mut text);
    !text.text.is_empty()
}

/// Whether it has a menu of its own. Dioxus notes as an attribute who listens for what.
fn has_menu(element: &ElementData) -> bool {
    let mut attributes = element.attrs().iter();
    attributes.any(|attribute| &*attribute.name.local == "contextmenu")
}

/// Whether the keyboard goes there.
fn is_reached(node: &BlitzDomNode, element: &ElementData) -> bool {
    let place = element.attr(local_name!("tabindex"));
    node.is_focussable() && place.is_some_and(|place| !place.starts_with('-'))
}

fn is_live(element: &ElementData) -> bool {
    matches!(
        element.attr(local_name!("aria-live")),
        Some("polite" | "assertive")
    )
}

/// What somebody presses.
fn is_control(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::ComboBox
            | Role::DisclosureTriangle
            | Role::Link
            | Role::ListBoxOption
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::RadioButton
            | Role::Switch
            | Role::Tab
            | Role::TreeItem
    )
}

/// Its name is what is in it, and is said at once.
fn is_whole(role: Role) -> bool {
    is_control(role)
        || matches!(
            role,
            Role::Heading
                | Role::Image
                | Role::Meter
                | Role::ProgressIndicator
                | Role::ScrollBar
                | Role::Slider
                | Role::SpinButton
                | Role::Splitter
                | Role::Tooltip
        )
}

/// What somebody writes in.
fn is_field(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::MultilineTextInput
            | Role::EmailInput
            | Role::NumberInput
            | Role::PasswordInput
            | Role::PhoneNumberInput
            | Role::SearchInput
            | Role::UrlInput
    )
}

/// It says nothing that what is in it does not say.
fn is_place(role: Role) -> bool {
    matches!(
        role,
        Role::Blockquote
            | Role::Caption
            | Role::Code
            | Role::Emphasis
            | Role::Figure
            | Role::Footer
            | Role::Form
            | Role::GenericContainer
            | Role::Group
            | Role::Header
            | Role::Label
            | Role::Mark
            | Role::Paragraph
            | Role::Search
            | Role::Section
            | Role::Strong
            | Role::Time
    )
}

/// Whether the pointer says that something happens, here and not only around it. Nothing else
/// tells which boxes hear a click.
fn is_pressable(doc: &BaseDocument, node: &BlitzDomNode) -> bool {
    let points = |node: &BlitzDomNode| {
        node.primary_styles().is_some_and(|style| {
            style.get_inherited_ui().cursor.keyword == style::values::computed::ui::CursorKind::Pointer
        })
    };
    points(node) && !node.parent.is_some_and(|parent| points(&doc.nodes[parent]))
}

impl BlitzDomNode {
    // https://www.w3.org/TR/wai-aria-1.2/#tree_exclusion
    fn is_hidden_from_accessibility_tree(&self) -> bool {
        self.try_stylo_element_data()
            .as_ref()
            .and_then(|s| s.get())
            .and_then(|s| {
                let style = s.styles.get_primary()?;
                Some(
                    style.get_box().get_display().is_none()
                        || style.clone_visibility() != visibility::computed_value::T::Visible,
                )
            })
            .unwrap_or(false)
    }

    /// Whether it stands in a line of text.
    fn is_inline_level(&self) -> bool {
        self.display_style()
            .is_some_and(|display| display.outside() == DisplayOutside::Inline)
    }

    fn write_text_alternative(&self, out: &mut FlatText) {
        if self.attr(local_name!("aria-hidden")) == Some("true")
            || self.is_hidden_from_accessibility_tree()
        {
            return;
        }
        let name = [local_name!("aria-label"), local_name!("alt")]
            .into_iter()
            .filter_map(|name| self.attr(name))
            .find(|name| has_text(Some(name)));
        match name {
            Some(name) => out.push(name),
            None => self.write_flat_text_content(out),
        }
    }

    fn write_flat_text_content(&self, out: &mut FlatText) {
        match &self.data {
            NodeData::Text(data) => out.push(&data.content),
            NodeData::Element(..) | NodeData::AnonymousBlock(..) => {
                let is_apart = !self.is_inline_level();
                if is_apart {
                    out.break_word();
                }
                for &child_id in &self.children {
                    self.with(child_id).write_text_alternative(out);
                }
                if is_apart {
                    out.break_word();
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct FlatText {
    text: String,
    pending_space: bool,
}

impl FlatText {
    fn push(&mut self, text: &str) {
        for (i, word) in text.split(|c: char| c.is_ascii_whitespace()).enumerate() {
            self.pending_space |= i > 0;
            if word.is_empty() {
                continue;
            }
            if self.pending_space && !self.text.is_empty() {
                self.text.push(' ');
            }
            self.pending_space = false;
            self.text.push_str(word);
        }
    }

    fn break_word(&mut self) {
        self.pending_space = true;
    }
}

fn role_from_name(name: &str) -> Option<Role> {
    match name {
        "alert" => Some(Role::Alert),
        "alertdialog" => Some(Role::AlertDialog),
        "button" => Some(Role::Button),
        "checkbox" => Some(Role::CheckBox),
        "dialog" => Some(Role::Dialog),
        "gridcell" => Some(Role::GridCell),
        "link" => Some(Role::Link),
        "log" => Some(Role::Log),
        "marquee" => Some(Role::Marquee),
        "menuitem" => Some(Role::MenuItem),
        "menuitemcheckbox" => Some(Role::MenuItemCheckBox),
        "menuitemradio" => Some(Role::MenuItemRadio),
        "option" => Some(Role::ListBoxOption),
        "progressbar" => Some(Role::ProgressIndicator),
        "radio" => Some(Role::RadioButton),
        "scrollbar" => Some(Role::ScrollBar),
        "separator" => Some(Role::Splitter),
        "slider" => Some(Role::Slider),
        "spinbutton" => Some(Role::SpinButton),
        "status" => Some(Role::Status),
        "switch" => Some(Role::Switch),
        "tab" => Some(Role::Tab),
        "tabpanel" => Some(Role::TabPanel),
        "textbox" => Some(Role::TextInput),
        "timer" => Some(Role::Timer),
        "tooltip" => Some(Role::Tooltip),
        "treeitem" => Some(Role::TreeItem),
        "combobox" => Some(Role::ComboBox),
        "grid" => Some(Role::Grid),
        "listbox" => Some(Role::ListBox),
        "menu" => Some(Role::Menu),
        "menubar" => Some(Role::MenuBar),
        "radiogroup" => Some(Role::RadioGroup),
        "tablist" => Some(Role::TabList),
        "tree" => Some(Role::Tree),
        "treegrid" => Some(Role::TreeGrid),
        "article" => Some(Role::Article),
        "columnheader" => Some(Role::ColumnHeader),
        "definition" => Some(Role::Definition),
        "document" => Some(Role::Document),
        "group" => Some(Role::Group),
        "heading" => Some(Role::Heading),
        "img" => Some(Role::Image),
        "list" => Some(Role::List),
        "listitem" => Some(Role::ListItem),
        "math" => Some(Role::Math),
        "note" => Some(Role::Note),
        "region" => Some(Role::Region),
        "row" => Some(Role::Row),
        "rowgroup" => Some(Role::RowGroup),
        "rowheader" => Some(Role::RowHeader),
        "toolbar" => Some(Role::Toolbar),
        "application" => Some(Role::Application),
        "banner" => Some(Role::Banner),
        "complementary" => Some(Role::Complementary),
        "contentinfo" => Some(Role::ContentInfo),
        "form" => Some(Role::Form),
        "main" => Some(Role::Main),
        "navigation" => Some(Role::Navigation),
        "search" => Some(Role::Search),
        _ => None,
    }
}

fn default_level_for_tag(name: &str) -> Option<usize> {
    // Accesskit levels are 0-based, while ARIA levels are 1-based
    // See https://docs.rs/accesskit/latest/accesskit/struct.Node.html#method.level
    match name {
        "h1" => Some(0),
        "h2" => Some(1),
        "h3" => Some(2),
        "h4" => Some(3),
        "h5" => Some(4),
        "h6" => Some(5),
        _ => None,
    }
}

fn default_level_for_role(role: Role) -> Option<usize> {
    match role {
        // ARIA specifies an implicit level of 2 for the heading role. Accesskit levels are 0-based,
        // so this turns into level 1
        Role::Heading => Some(1),
        _ => None,
    }
}

fn role_from_element_data(element_data: &ElementData) -> Option<Role> {
    // <https://www.w3.org/TR/html-aam-1.0/>
    match &*element_data.name.local {
        // Document structure
        "article" => Some(Role::Article),
        "aside" => Some(Role::Complementary),
        "footer" => Some(Role::Footer),
        "header" => Some(Role::Header),
        "main" => Some(Role::Main),
        "nav" => Some(Role::Navigation),
        "search" => Some(Role::Search),
        "section" => Some(Role::Section),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(Role::Heading),
        "p" => Some(Role::Paragraph),
        "blockquote" => Some(Role::Blockquote),
        "figure" => Some(Role::Figure),
        "figcaption" | "caption" => Some(Role::Caption),
        "hr" => Some(Role::Splitter),

        // Grouping
        "ul" | "ol" | "menu" => Some(Role::List),
        "li" => Some(Role::ListItem),
        "dl" => Some(Role::DescriptionList),
        "dt" => Some(Role::Term),
        "dd" => Some(Role::Definition),
        "dialog" => Some(Role::Dialog),
        "fieldset" => Some(Role::Group),
        "form" => Some(Role::Form),
        "div" => Some(Role::GenericContainer),

        // Tables
        "table" => Some(Role::Table),
        "thead" | "tbody" | "tfoot" => Some(Role::RowGroup),
        "tr" => Some(Role::Row),
        "td" => Some(Role::Cell),
        "th" => match element_data.attr(local_name!("scope")) {
            Some("row") | Some("rowgroup") => Some(Role::RowHeader),
            _ => Some(Role::ColumnHeader),
        },

        // Interactive
        // An <a> is only a link when it has an href.
        "a" => match element_data.attr(local_name!("href")) {
            Some(_) => Some(Role::Link),
            None => Some(Role::GenericContainer),
        },
        "button" => Some(Role::Button),
        "label" => Some(Role::Label),
        "legend" => Some(Role::Label),
        "select" => match element_data.attr(local_name!("multiple")) {
            Some(_) => Some(Role::ListBox),
            None => Some(Role::ComboBox),
        },
        "option" => Some(Role::ListBoxOption),
        "textarea" => Some(Role::MultilineTextInput),
        "progress" => Some(Role::ProgressIndicator),
        "meter" => Some(Role::Meter),
        "output" => Some(Role::Status),
        "summary" => Some(Role::DisclosureTriangle),

        // Inline semantics
        "code" => Some(Role::Code),
        "em" => Some(Role::Emphasis),
        "strong" => Some(Role::Strong),
        "mark" => Some(Role::Mark),
        "time" => Some(Role::Time),
        // An empty `alt` marks an image as decorative: it's presentational,
        // as `role="none"` is (https://www.w3.org/TR/html-aam-1.0/#el-img-empty-alt).
        "img" => match element_data.attr(local_name!("alt")) {
            Some("") => Some(Role::GenericContainer),
            _ => Some(Role::Image),
        },
        "iframe" => Some(Role::Iframe),

        "input" => {
            let ty = element_data.attr(local_name!("type")).unwrap_or("text");
            match ty {
                "button" | "submit" | "reset" => Some(Role::Button),
                "checkbox" => Some(Role::CheckBox),
                "color" => Some(Role::ColorWell),
                "date" => Some(Role::DateInput),
                "datetime-local" => Some(Role::DateTimeInput),
                "email" => Some(Role::EmailInput),
                "number" => Some(Role::NumberInput),
                "password" => Some(Role::PasswordInput),
                "radio" => Some(Role::RadioButton),
                "range" => Some(Role::Slider),
                "search" => Some(Role::SearchInput),
                "tel" => Some(Role::PhoneNumberInput),
                "time" => Some(Role::TimeInput),
                _ => Some(Role::TextInput),
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use blitz_traits::shell::{ColorScheme, Viewport};
    use markup5ever::{LocalName, QualName, ns};

    use super::*;
    use crate::{DocumentConfig, node::Attribute, qual_name};

    /// An element, or a text.
    enum Part {
        Text(&'static str),
        Element(&'static str, &'static [(&'static str, &'static str)], Vec<Part>),
    }
    use Part::{Element, Text};

    struct Page {
        document: BaseDocument,
        tree: Vec<(NodeId, AccessKitNode)>,
        focus: NodeId,
    }

    impl Page {
        fn new(parts: Vec<Part>) -> Self {
            let mut document = BaseDocument::new(DocumentConfig {
                viewport: Some(Viewport::new(1600, 1200, 2.0, ColorScheme::Light)),
                ..Default::default()
            });
            let root = document.root_node().id;
            let mut mutator = document.mutate();
            let html = mutator.create_element(qual_name!("html"), vec![]);
            mutator.set_style_property(html, "display", "block");
            mutator.append_children(root, &[html]);
            for part in parts {
                add(&mut mutator, html, part);
            }
            drop(mutator);
            document.resolve(0.0);
            let mut this = Self {
                document,
                tree: Vec::new(),
                focus: WINDOW,
            };
            this.look();
            this
        }

        fn look(&mut self) {
            let TreeUpdate { nodes, focus, .. } = self.document.build_accessibility_tree();
            (self.tree, self.focus) = (nodes, focus);
        }

        fn node(&self, id: NodeId) -> &AccessKitNode {
            &self.tree.iter().find(|(it, _)| *it == id).unwrap().1
        }

        fn first(&self, role: Role) -> (NodeId, &AccessKitNode) {
            let (id, node) = self.tree.iter().find(|(_, it)| it.role() == role).unwrap();
            (*id, node)
        }

        /// What is heard, one after the other: the role and the name or the text.
        fn said(&self) -> Vec<(Role, String)> {
            let mut said = Vec::new();
            self.say(WINDOW, &mut said);
            said
        }

        fn say(&self, id: NodeId, said: &mut Vec<(Role, String)>) {
            for child in self.node(id).children() {
                let node = self.node(*child);
                let text = node.label().or(node.value()).unwrap_or_default();
                said.push((node.role(), text.to_owned()));
                self.say(*child, said);
            }
        }
    }

    fn add(mutator: &mut crate::DocumentMutator<'_>, parent: BlitzDomNodeId, part: Part) {
        let id = match part {
            Text(text) => mutator.create_text_node(text),
            Element(name, attributes, children) => {
                let attributes = attributes.iter().map(|(name, value)| Attribute {
                    name: QualName::new(None, ns!(), LocalName::from(*name)),
                    value: (*value).into(),
                });
                let name = QualName::new(None, ns!(html), LocalName::from(name));
                let id = mutator.create_element(name, attributes.collect());
                for child in children {
                    add(mutator, id, child);
                }
                id
            }
        };
        mutator.append_children(parent, &[id]);
    }

    fn page(parts: Vec<Part>) -> Vec<(Role, String)> {
        Page::new(parts).said()
    }

    fn heard(expected: &[(Role, &str)]) -> Vec<(Role, String)> {
        let expected = expected.iter();
        expected.map(|(role, text)| (*role, (*text).to_owned())).collect()
    }

    #[test]
    fn the_text_of_a_line_is_said_at_once() {
        let words = vec![
            Text("hello "),
            Element("strong", &[], vec![Text("bold")]),
            Text(" world"),
        ];
        let line = Element("div", &[], words);
        let next = Element("p", &[], vec![Text("next")]);

        assert_eq!(
            page(vec![line, next]),
            heard(&[(Role::Label, "hello bold world"), (Role::Label, "next")])
        );
    }

    #[test]
    fn a_link_stands_between_the_words_around_it() {
        let link = Element("a", &[("href", "https://example.com")], vec![Text("here")]);
        let line = Element("p", &[], vec![Text("look "), link, Text(" please")]);

        assert_eq!(
            page(vec![line]),
            heard(&[(Role::Label, "look"), (Role::Link, "here"), (Role::Label, "please")])
        );
    }

    #[test]
    fn a_button_has_the_name_of_what_is_in_it() {
        let drawing = Element("svg", &[], vec![Element("path", &[], vec![])]);
        let named = Element("button", &[("aria-label", "Close")], vec![drawing]);
        let written = Element("button", &[], vec![Element("span", &[], vec![Text("Send")])]);
        let hinted = Element("button", &[("title", "Pins")], vec![]);

        assert_eq!(
            page(vec![named, written, hinted]),
            heard(&[(Role::Button, "Close"), (Role::Button, "Send"), (Role::Button, "Pins")])
        );
    }

    #[test]
    fn what_only_decorates_is_not_said() {
        let hidden = Element("div", &[("aria-hidden", "true")], vec![Text("no")]);
        let drawing = Element("svg", &[], vec![Text("no")]);
        let picture = Element("img", &[("alt", "")], vec![]);

        assert_eq!(page(vec![hidden, drawing, picture]), []);
    }

    #[test]
    fn nothing_under_a_question_is_said() {
        let below = Element("button", &[], vec![Text("below")]);
        let question = Element(
            "div",
            &[("role", "dialog"), ("aria-modal", "true"), ("aria-label", "Sure?")],
            vec![Element("button", &[], vec![Text("Yes")])],
        );
        let above = Element("div", &[("role", "status")], vec![Text("Saved")]);

        assert_eq!(
            page(vec![below, Element("div", &[], vec![question]), above]),
            heard(&[
                (Role::Dialog, "Sure?"),
                (Role::Button, "Yes"),
                (Role::Status, "Saved"),
            ])
        );
    }

    #[test]
    fn a_switch_says_whether_it_is_on() {
        let switch = Element("button", &[("role", "switch"), ("aria-checked", "true")], vec![]);
        let page = Page::new(vec![switch]);
        let (_, switch) = page.first(Role::Switch);

        assert_eq!(switch.toggled(), Some(Toggled::True));
        assert!(switch.supports_action(Action::Click));
    }

    #[test]
    fn a_slider_says_its_number_and_can_be_moved() {
        let slider = Element(
            "div",
            &[
                ("role", "slider"),
                ("tabindex", "0"),
                ("aria-valuenow", "30"),
                ("aria-valuemax", "200"),
            ],
            vec![],
        );
        let page = Page::new(vec![slider]);
        let (_, slider) = page.first(Role::Slider);

        assert_eq!(slider.numeric_value(), Some(30.0));
        assert_eq!(slider.max_numeric_value(), Some(200.0));
        assert!(slider.supports_action(Action::Increment));
    }

    #[test]
    fn whoever_is_disabled_cannot_be_pressed() {
        let button = Element("button", &[("disabled", "")], vec![Text("Save")]);
        let page = Page::new(vec![button]);
        let (_, button) = page.first(Role::Button);

        assert!(button.is_disabled());
        assert!(!button.supports_action(Action::Click));
    }

    #[test]
    fn a_field_has_its_name_from_a_label_and_its_text_as_value() {
        let label = Element("label", &[("for", "name")], vec![Text("Name")]);
        let field = Element("input", &[("id", "name"), ("value", "alice")], vec![]);
        let page = Page::new(vec![label, field]);
        let (_, field) = page.first(Role::TextInput);

        assert_eq!((field.label(), field.value()), (Some("Name"), Some("alice")));
    }

    #[test]
    fn a_password_is_not_said() {
        let field = Element("input", &[("type", "password"), ("value", "secret")], vec![]);
        let page = Page::new(vec![field]);
        let (_, field) = page.first(Role::PasswordInput);

        assert!(!field.value().unwrap_or_default().contains("secret"));
    }

    #[test]
    fn a_list_stays_where_it_is_when_it_scrolls() {
        let long = Element("div", &[("style", "height:900px")], vec![Text("x")]);
        const LIST: &[(&str, &str)] =
            &[("id", "list"), ("style", "height:100px;overflow-y:scroll")];
        let list = Element("div", LIST, vec![long]);
        let mut page = Page::new(vec![list]);
        let id = page.document.nodes_to_id["list"][0];
        let inside = page.document.nodes[id].children[0];
        let before = page.document.get_client_bounding_rect(id).unwrap();

        page.document.clear_changes();
        page.document.scroll_node_by(id, 0.0, -40.0);
        assert!(page.document.has_changes(), "a reader hears of it");

        let after = page.document.get_client_bounding_rect(id).unwrap();
        let moved = page.document.get_client_bounding_rect(inside).unwrap();
        assert_eq!((before.y, after.y, moved.y), (0.0, 0.0, -40.0));
        let seen = page.document.seen_part(inside).unwrap();
        assert_eq!((seen.y, seen.height), (0.0, 100.0));
    }

    #[test]
    fn what_the_keyboard_reaches_can_have_the_focus() {
        let reached = Element("div", &[("tabindex", "0")], vec![Text("x")]);
        let mut page = Page::new(vec![reached]);
        let group = page.first(Role::Group).0;
        let id = BlitzDomNodeId::from_u64(group.0);
        page.document.set_focus_to(id);
        page.look();

        assert_eq!(page.focus, group);
    }

    #[test]
    fn the_window_has_the_focus_if_it_is_on_what_is_only_a_place() {
        let place = Element("div", &[("tabindex", "-1"), ("id", "root")], vec![Text("x")]);
        let mut page = Page::new(vec![place]);
        let id = page.document.nodes_to_id["root"][0];
        page.document.set_focus_to(id);
        page.look();

        assert_eq!(page.focus, WINDOW);
    }

    #[test]
    fn what_has_a_menu_can_open_it() {
        let row = Element(
            "article",
            &[("contextmenu", "<rust func>"), ("aria-label", "Alice")],
            vec![Text("Hello")],
        );
        let page = Page::new(vec![row]);

        let (_, row) = page.first(Role::Article);
        assert!(row.supports_action(Action::ShowContextMenu));
    }

    #[test]
    fn something_empty_that_says_nothing_is_left_out() {
        let empty = Element("ul", &[], vec![Element("li", &[], vec![])]);
        let live = Element("div", &[("role", "status")], vec![]);

        assert_eq!(page(vec![empty, live]), []);
    }

    #[test]
    fn every_child_is_there_and_only_once() {
        let row = || {
            let inner = vec![Text("a "), Element("button", &[], vec![Text("b")]), Text("c")];
            Element("li", &[], inner)
        };
        let page = Page::new(vec![Element("ul", &[], vec![row(), row()])]);

        let mut children: Vec<_> = page
            .tree
            .iter()
            .flat_map(|(_, node)| node.children().iter().map(|id| id.0))
            .collect();
        let mut nodes: Vec<_> = page.tree.iter().map(|(id, _)| id.0).collect();
        nodes.retain(|id| *id != WINDOW.0);
        children.sort_unstable();
        nodes.sort_unstable();
        assert_eq!(children, nodes);
    }

    #[test]
    fn a_view_goes_on_only_as_far_as_needed() {
        assert_eq!(hidden_part(10.0, 20.0, 0.0, 100.0), 0.0);
        assert_eq!(hidden_part(90.0, 20.0, 0.0, 100.0), 10.0);
        assert_eq!(hidden_part(-30.0, 20.0, 0.0, 100.0), -30.0);
        assert_eq!(hidden_part(50.0, 300.0, 0.0, 100.0), 50.0);
    }
}
