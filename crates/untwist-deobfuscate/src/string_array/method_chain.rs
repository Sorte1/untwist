pub(super) const ARRAY_CHAIN_METHODS: [&str; 4] = ["concat", "join", "reverse", "slice"];

#[derive(Clone, Copy)]
enum Shape {
    Text,
    List,
    Other,
}

fn string_result(name: &str) -> Shape {
    match name {
        "split" | "match" => Shape::List,
        "charCodeAt" | "codePointAt" | "endsWith" | "includes" | "indexOf" | "lastIndexOf"
        | "localeCompare" | "matchAll" | "search" | "startsWith" => Shape::Other,
        _ => Shape::Text,
    }
}

fn list_result(name: &str) -> Shape {
    match name {
        "join" => Shape::Text,
        _ => Shape::List,
    }
}

pub(super) fn needs_arrays(first: &str, after: &[&str], strings: &[&str]) -> Option<bool> {
    let mut shape = string_result(first);
    let mut arrays = false;
    for name in after {
        shape = match shape {
            Shape::Text if strings.contains(name) => string_result(name),
            Shape::List if ARRAY_CHAIN_METHODS.contains(name) => {
                arrays = true;
                list_result(name)
            }
            _ => return None,
        };
    }
    Some(arrays)
}
