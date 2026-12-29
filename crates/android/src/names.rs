//! Names of files, as others gave them.

/// Android takes no longer names, and a file that is not whole yet has a longer one.
const LONGEST: usize = 200;
/// Signs that some memory cards do not take.
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
/// What is called this has no name.
const NAMELESS: &str = "file";

/// A name that a file can have in one folder, as close as possible to this one.
pub(crate) fn safe(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|sign| {
            if sign.is_control() || FORBIDDEN.contains(&sign) {
                '_'
            } else {
                sign
            }
        })
        .collect();
    // One that begins with a dot is hidden, or a way out of the folder.
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() {
        return NAMELESS.to_owned();
    }
    if name.len() <= LONGEST {
        return name.to_owned();
    }
    // What the file is stands at the end of its name.
    let (base, ending) = match name.rfind('.') {
        Some(dot) if name.len() - dot <= LONGEST / 4 => name.split_at(dot),
        _ => (name, ""),
    };
    let base = &base[..base.floor_char_boundary(LONGEST - ending.len())];
    format!("{base}{ending}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ordinary_name_stays() {
        assert_eq!(safe("Relatório final (2).pdf"), "Relatório final (2).pdf");
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        assert_eq!(safe("../../secret"), "_.._secret");
        assert_eq!(safe(".."), NAMELESS);
        assert_eq!(safe("a/b\\c\n.txt"), "a_b_c_.txt");
    }

    #[test]
    fn a_long_name_keeps_what_the_file_is() {
        let safe = safe(&format!("{}.png", "é".repeat(300)));

        assert!(safe.len() <= LONGEST);
        assert!(safe.starts_with('é') && safe.ends_with("é.png"));
    }
}
