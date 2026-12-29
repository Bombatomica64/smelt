//! Spells the declaration of a Rust enum: its name, type parameters and arms.
//!
//! It decides nothing. Which types are enums, what each arm holds and which value
//! has to be behind a `Box` is the caller's to say, and so are the impls beyond the
//! derives it asks for.

#![expect(
    clippy::redundant_pub_crate,
    reason = "every part of the generator that declares an enum writes it with this"
)]

/// A Rust enum to declare.
pub(crate) struct EnumDecl<'text> {
    /// Its Rust name.
    pub(crate) name: &'text str,
    /// Its type parameters, each as the declaration spells it.
    pub(crate) params: &'text [String],
    /// The traits it derives.
    pub(crate) derives: &'text [&'text str],
    /// Its arms, in order.
    pub(crate) arms: &'text [EnumArm],
}

/// One arm.
pub(crate) struct EnumArm {
    /// Its Rust name.
    pub(crate) name: String,
    /// What it holds, if it holds anything.
    pub(crate) value: Option<ArmValue>,
}

/// What an arm holds.
pub(crate) struct ArmValue {
    /// The Rust type.
    pub(crate) ty: String,
    /// Whether it is behind a `Box`: a type that holds itself has no size without one.
    pub(crate) boxed: bool,
}

impl EnumDecl<'_> {
    /// The declaration, a line each for the derives, the head and every arm.
    pub(crate) fn text(&self) -> String {
        let derives = if self.derives.is_empty() {
            String::new()
        } else {
            format!("#[derive({})]\n", self.derives.join(", "))
        };
        let params = if self.params.is_empty() {
            String::new()
        } else {
            format!("<{}>", self.params.join(", "))
        };
        let arms: String = self.arms.iter().map(EnumArm::text).collect();
        format!("{derives}pub enum {}{params} {{\n{arms}}}\n", self.name)
    }
}

impl EnumArm {
    /// The arm's line.
    fn text(&self) -> String {
        let name = &self.name;
        match &self.value {
            None => format!("    {name},\n"),
            Some(ArmValue { ty, boxed: false }) => format!("    {name}({ty}),\n"),
            Some(ArmValue { ty, boxed: true }) => {
                format!("    {name}(::std::boxed::Box<{ty}>),\n")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ArmValue, EnumArm, EnumDecl};

    /// An arm named `name` that holds `value`: a type, and whether it is boxed.
    fn arm(name: &str, value: Option<(&str, bool)>) -> EnumArm {
        EnumArm {
            name: name.to_owned(),
            value: value.map(|(ty, boxed)| ArmValue {
                ty: ty.to_owned(),
                boxed,
            }),
        }
    }

    /// Arms without a value, and derives.
    #[test]
    fn declares_a_union_of_texts() {
        let decl = EnumDecl {
            name: "Mode",
            params: &[],
            derives: &["Clone", "Copy"],
            arms: &[arm("Fast", None), arm("Slow", None)],
        };
        assert_eq!(
            decl.text(),
            "#[derive(Clone, Copy)]\npub enum Mode {\n    Fast,\n    Slow,\n}\n"
        );
    }

    /// A type that holds itself: a parameter, a value and a boxed one.
    #[test]
    fn declares_a_recursive_generic_type() {
        let decl = EnumDecl {
            name: "Tree",
            params: &["T: Clone".to_owned()],
            derives: &[],
            arms: &[
                arm("Leaf", Some(("T", false))),
                arm("Node", Some(("Tree<T>", true))),
            ],
        };
        assert_eq!(
            decl.text(),
            "pub enum Tree<T: Clone> {\n    Leaf(T),\n    Node(::std::boxed::Box<Tree<T>>),\n}\n"
        );
    }
}
