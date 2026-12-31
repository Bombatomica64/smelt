//! The types of `ty` as it shows them, and what an abstract collection stands for.

/// An abstract collection as it is written.
#[derive(Debug, Clone)]
pub(super) struct Collection {
    /// The container it stands for where nothing says what it is.
    pub(super) container: &'static str,
    /// Its arguments: `K, V` of a `Mapping[K, V]`.
    pub(super) arguments: String,
}

impl Collection {
    /// The one that `spelling` is, if it is one.
    pub(super) fn of(spelling: &str) -> Option<Self> {
        let (name, rest) = spelling.split_once('[').unwrap_or((spelling, ""));
        let container = match name.rsplit_once('.').map_or(name, |(_, last)| last) {
            "Iterable" | "Collection" | "Container" | "Reversible" | "Sequence"
            | "MutableSequence" => "list",
            "AbstractSet" | "Set" | "MutableSet" => "set",
            "Mapping" | "MutableMapping" => "dict",
            _ => return None,
        };
        Some(Self {
            container,
            arguments: rest.strip_suffix(']').unwrap_or(rest).to_owned(),
        })
    }

    /// The type that a value of type `given` has here. Where its items are those of a
    /// class with type parameters they are `items`, what the class says of them: a
    /// `list[str]` that a `Bag[T]` was made of is its `list[T]`. A tuple of a written
    /// length is one of any length.
    pub(super) fn holding(&self, given: &str, items: Option<&str>) -> String {
        let (name, rest) = given.split_once('[').unwrap_or((given, ""));
        let own = top_level_parts(rest.strip_suffix(']').unwrap_or(rest), ',');
        if name == "tuple" && (items.is_some() || own.last() != Some(&"...")) {
            return format!("tuple[{}, ...]", items.unwrap_or(&self.arguments));
        }
        // A container without items is one of those of the place.
        let is_empty =
            !given.contains('[') && matches!(name, "list" | "dict" | "set" | "frozenset");
        let Some(items) = items.or_else(|| is_empty.then_some(self.arguments.as_str())) else {
            return given.to_owned();
        };
        let is_mapping = self.container == "dict";
        match (name, own.as_slice()) {
            ("list" | "set" | "frozenset" | "deque" | "Iterator", _) => format!("{name}[{items}]"),
            ("dict" | "defaultdict" | "OrderedDict", _) if is_mapping => format!("{name}[{items}]"),
            ("dict" | "defaultdict" | "OrderedDict" | "dict_keys" | "odict_keys", [_, value]) => {
                format!("{name}[{items}, {value}]")
            }
            ("dict_values" | "odict_values", [key, _]) => format!("{name}[{key}, {items}]"),
            ("Counter", _) => format!(
                "{name}[{}]",
                top_level_parts(items, ',').first().unwrap_or(&items)
            ),
            // Any other is copied into the container the annotation stands for.
            ("dict" | "range" | "str" | "bytes" | "dict_items" | "odict_items", _) => {
                format!("{}[{items}]", self.container)
            }
            _ => given.to_owned(),
        }
    }
}

/// The parts of `spelling` between the `separator`s that no brackets enclose.
pub(super) fn top_level_parts(spelling: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0_usize, 0_usize);
    let mut quote = None;
    for (at, letter) in spelling.char_indices() {
        match letter {
            _ if quote.is_some() => {
                if quote == Some(letter) {
                    quote = None;
                }
            }
            '"' | '\'' => quote = Some(letter),
            '[' | '(' => depth = depth.saturating_add(1),
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if letter == separator && depth == 0 => {
                parts.extend(spelling.get(start..at));
                start = at.saturating_add(1);
            }
            _ => {}
        }
    }
    parts.extend(spelling.get(start..));
    parts.into_iter().map(str::trim).collect()
}

/// Where the first type of `spelling`, a part of an intersection, ends.
pub fn end_of_part(spelling: &str) -> usize {
    let mut depth = 0_usize;
    let mut quote = None;
    for (at, letter) in spelling.char_indices() {
        match letter {
            _ if quote.is_some() => {
                if quote == Some(letter) {
                    quote = None;
                }
            }
            '"' | '\'' => quote = Some(letter),
            '[' | '(' => depth = depth.saturating_add(1),
            ']' | ')' | ' ' | ',' if depth == 0 => return at,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    spelling.len()
}

/// `part` without brackets around it: `(str)` is what is left of a
/// `(str & ~Literal["a"]) | None`.
pub(super) fn without_brackets(part: &str) -> &str {
    let inner = part
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'));
    inner.unwrap_or(part)
}

/// The parts of `spelling`, a union, or `spelling` alone.
pub(super) fn union_members(spelling: &str) -> Vec<&str> {
    top_level_parts(spelling, '|')
        .into_iter()
        .map(without_brackets)
        .collect()
}

/// Whether `spelling` is an abstract collection.
pub(super) fn is_abstract(spelling: &str) -> bool {
    Collection::of(spelling).is_some()
}

/// The name of a container and its type arguments.
type Container<'a> = (&'a str, Vec<&'a str>);

/// The name and the type arguments of `spelling`, a container whose items are places.
pub(super) fn container_arguments(spelling: &str) -> Option<Container<'_>> {
    let (name, rest) = spelling.split_once('[')?;
    let arguments = top_level_parts(rest.strip_suffix(']')?, ',');
    let is_followed = match name.rsplit_once('.').map_or(name, |(_, last)| last) {
        "list" | "set" | "frozenset" | "deque" | "List" | "Set" | "Deque" => arguments.len() == 1,
        "dict" | "defaultdict" | "OrderedDict" | "Dict" | "DefaultDict" => arguments.len() == 2,
        "tuple" | "Tuple" => arguments.last() != Some(&"..."),
        _ => false,
    };
    is_followed.then_some((name, arguments))
}

/// The types of the items at `steps` in a container of type `spelling`, each `None`
/// where it is not known.
pub(super) fn item_types(spelling: &str, steps: &[u8]) -> Vec<Option<String>> {
    let Some((step, inner)) = steps.split_first() else {
        let members = union_members(spelling).into_iter();
        return members
            .map(|member| {
                (!is_abstract(member) && !holds_abstract(member)).then(|| member.to_owned())
            })
            .collect();
    };
    let of_member = |member: &str| match container_arguments(member) {
        Some((_, arguments)) => arguments
            .get(usize::from(*step))
            .map_or_else(|| vec![None], |argument| item_types(argument, inner)),
        // `None` has no items, and neither has a container that is new and empty.
        None if matches!(
            member,
            "None" | "list" | "dict" | "set" | "frozenset" | "tuple[()]"
        ) =>
        {
            Vec::new()
        }
        None => vec![None],
    };
    union_members(spelling)
        .into_iter()
        .flat_map(of_member)
        .collect()
}

/// Whether `spelling`, no abstract collection itself, holds one: `list[Iterable[int]]`.
pub(super) fn holds_abstract(spelling: &str) -> bool {
    let names = spelling.split(|letter: char| !(letter.is_alphanumeric() || letter == '_'));
    names.into_iter().any(is_abstract)
}

/// Which type argument of the container `name` is that of what `c[k]` gives.
pub(super) fn value_step(name: &str) -> u8 {
    u8::from(matches!(name, "dict" | "defaultdict" | "OrderedDict"))
}
