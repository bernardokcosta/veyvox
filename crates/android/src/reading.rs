//! What is read of a message. `TalkBack` only reads the name of a message, and leaves out the
//! text in it. So on Android the text is part of the name.

use std::collections::HashMap;

use accesskit::{Node, NodeId, Role, TreeUpdate};

/// Gives every message its text as a part of its name.
pub(crate) fn name_messages(page: &mut TreeUpdate) {
    let nodes: HashMap<_, _> = page.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut names: HashMap<_, _> = page
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Article)
        .map(|(id, node)| (*id, whole(node, &nodes)))
        .collect();
    for (id, node) in &mut page.nodes {
        if let Some(name) = names.remove(id) {
            node.set_label(name);
        }
    }
}

fn whole(message: &Node, nodes: &HashMap<NodeId, &Node>) -> String {
    let mut name = message.label().unwrap_or_default().to_owned();
    let mut waiting: Vec<_> = message.children().iter().rev().collect();
    while let Some(id) = waiting.pop() {
        let Some(node) = nodes.get(id) else {
            continue;
        };
        waiting.extend(node.children().iter().rev());
        // Buttons are read on their own. The author and the time are in the name already.
        let text = node.label().or_else(|| node.value()).unwrap_or_default();
        let is_new = node.role() != Role::Button && !text.is_empty() && !name.contains(text);
        if is_new {
            if !name.is_empty() {
                name.push_str(", ");
            }
            name.push_str(text);
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use accesskit::{TreeId, TreeInfo};

    use super::*;

    fn part(role: Role, label: &str, children: &[u64]) -> Node {
        let mut node = Node::new(role);
        if role == Role::Label {
            node.set_value(label);
        } else {
            node.set_label(label);
        }
        node.set_children(children.iter().copied().map(NodeId).collect::<Vec<_>>());
        node
    }

    fn named(parts: Vec<Node>) -> Vec<String> {
        let nodes = (0..).map(NodeId).zip(parts).collect();
        let mut page = TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(NodeId(0))),
            tree_id: TreeId::ROOT,
            focus: NodeId(0),
        };
        name_messages(&mut page);
        let labels = page.nodes.iter().map(|(_, node)| node.label());
        labels
            .map(|label| label.unwrap_or_default().to_owned())
            .collect()
    }

    #[test]
    fn a_message_is_read_with_its_text_and_links() {
        let names = named(vec![
            part(Role::Article, "Alice, Today at 8:39 PM", &[1, 2, 3, 4]),
            part(Role::Button, "Alice", &[]),
            part(Role::Label, "Today at 8:39 PM", &[]),
            part(Role::Label, "Look at", &[]),
            part(Role::Link, "example.com", &[]),
        ]);

        assert_eq!(names[0], "Alice, Today at 8:39 PM, Look at, example.com");
    }

    #[test]
    fn what_stands_deeper_is_read_in_its_order() {
        let names = named(vec![
            part(Role::Article, "Alice", &[1, 3]),
            part(Role::Group, "", &[2]),
            part(Role::Label, "first", &[]),
            part(Role::Label, "second", &[]),
        ]);

        assert_eq!(names[0], "Alice, first, second");
    }

    #[test]
    fn buttons_in_a_message_are_left_to_themselves() {
        let names = named(vec![
            part(Role::Article, "Alice", &[1]),
            part(Role::Button, "Play", &[]),
        ]);

        assert_eq!(names, ["Alice", "Play"]);
    }

    #[test]
    fn everything_else_keeps_its_name() {
        let names = named(vec![
            part(Role::Group, "Members", &[1]),
            part(Role::Label, "Bob", &[]),
        ]);

        assert_eq!(names[0], "Members");
    }
}
