/// Where a picture is. The server names those it keeps by their file.
pub(crate) fn picture_address(name: &str) -> String {
    let is_address = ["http", "blob:", "data:", "/"]
        .iter()
        .any(|start| name.starts_with(start));
    if is_address {
        name.to_owned()
    } else {
        format!("/api/uploads/{name}")
    }
}

/// What stands for a name where there is no picture.
pub(crate) fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map_or_default(|first| first.to_uppercase().collect())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("cat.webp", "/api/uploads/cat.webp")]
    #[case("/api/uploads/cat.webp", "/api/uploads/cat.webp")]
    #[case("https://example.com/cat.png", "https://example.com/cat.png")]
    fn a_picture_of_the_server_is_named_by_its_file(#[case] name: &str, #[case] address: &str) {
        assert_eq!(picture_address(name), address);
    }

    #[rstest]
    #[case("ábel", "Á")]
    #[case("", "")]
    fn a_name_starts_with_its_initial(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(initial(name), expected);
    }
}
