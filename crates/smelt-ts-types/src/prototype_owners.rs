//! Whose prototype a member read by name is on, for the names the program gives
//! to a built-in's prototype (`Array.prototype.last = ..`).
//!
//! The type of an object names its class, not where one of its members is: a
//! class of the program has the members of `Object.prototype` unless it declares
//! its own. The declaration the checker resolves a read to says it.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::{HashMap, HashSet};

use tsrs_ast::{self as ast, Kind, Node, SourceFile};
use tsrs_core::P;

use crate::convert::Converter;
use crate::missing_members::for_each_node;
use crate::walk::span_key;

/// A prototype, and a name given to it.
type Given = (P<Node>, String);

/// The text of the interface that declares a member of a built-in, by the
/// built-in and the member.
type Signatures = HashMap<(String, String), String>;

/// The names some file gives to a prototype, as `X.prototype.name`,
/// `X.prototype["name"]`, `defineProperty(X.prototype, "name", ..)` or
/// `assign(X.prototype, { name })`.
#[derive(Default)]
pub(crate) struct PrototypeNames {
    /// The names.
    names: HashSet<String>,
    /// Each with the prototype it is given to.
    given: Vec<Given>,
}

impl PrototypeNames {
    /// Whether no file does.
    pub(crate) fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Add those of `file`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "no other kind of node names a member of a prototype"
    )]
    pub(crate) fn collect(&mut self, file: P<SourceFile>) {
        if !file.text().contains(".prototype") {
            return;
        }
        for_each_node(file.as_node(), &mut |node| match node.kind() {
            Kind::PropertyAccessExpression => {
                if let (Some(object), Some(name)) = (node.expression(), node.name()) {
                    self.add(object, name);
                }
            }
            Kind::ElementAccessExpression => {
                let access = node.as_element_access_expression();
                self.add_text(access.expression(), access.argument_expression());
            }
            Kind::CallExpression => {
                if let [object, given @ ..] = node.arguments() {
                    for argument in given {
                        self.add_text(*object, *argument);
                        self.add_members(*object, *argument);
                    }
                }
            }
            _ => {}
        });
    }

    /// Add the name `key` is the text of, when `object` is a prototype.
    fn add_text(&mut self, object: P<Node>, key: P<Node>) {
        if key.kind() == Kind::StringLiteral {
            self.add(object, key);
        }
    }

    /// Add the names of the members of `argument`, when that is an object
    /// literal and `object` a prototype.
    fn add_members(&mut self, object: P<Node>, argument: P<Node>) {
        if argument.kind() == Kind::ObjectLiteralExpression {
            for member in argument.properties() {
                if let Some(name) = member.name() {
                    self.add(object, name);
                }
            }
        }
    }

    /// Add the text of `name`, when `object` is a prototype. A key that is
    /// computed (`{ [Symbol.iterator]: .. }`) has none.
    fn add(&mut self, object: P<Node>, name: P<Node>) {
        if let Some(prototype) = prototype(object)
            && let Some(text) = ast::try_get_text_of_property_name(name)
        {
            self.names.insert(text.clone());
            self.given.push((prototype, text));
        }
    }
}

/// The text of the interface that declares each member of a built-in that the
/// program gives another value, by the built-in and the member: the library's
/// `get` of `Map.prototype.get = ..`. A member with several signatures gives a
/// function no types, so it is left out.
pub(crate) fn collect_signatures(
    converter: &mut Converter<'_>,
    names: &PrototypeNames,
) -> Signatures {
    let mut signatures = HashMap::new();
    for (prototype, name) in &names.given {
        let ty = converter.checker().get_type_at_location(*prototype);
        let declared = converter
            .checker()
            .get_properties_of_type_exported(ty)
            .iter()
            .find(|property| property.name() == name.as_str())
            .map(|property| property.declarations());
        let Some([declaration]) = declared else {
            continue;
        };
        let Some(interface) = declaration.parent() else {
            continue;
        };
        if let Some(host) = global_interface(interface)
            && let Some(file) = ast::get_source_file_of_node(interface)
            && let Some(member) = text_of(file, *declaration)
        {
            let parameters = interface
                .type_parameters()
                .iter()
                .filter_map(|parameter| text_of(file, *parameter))
                .collect::<Vec<_>>();
            let list = if parameters.is_empty() {
                String::new()
            } else {
                format!("<{}>", parameters.join(", "))
            };
            let text = format!("interface {host}{list} {{ {member} }}");
            signatures.insert((host, name.clone()), text);
        }
    }
    signatures
}

/// What `file` says at `node`.
fn text_of(file: P<SourceFile>, node: P<Node>) -> Option<&'static str> {
    let (start, end) = span_key(file.text(), node)?;
    file.text()
        .get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
}

/// The `X.prototype` that `node` is, whatever type it is stated to be of.
fn prototype(node: P<Node>) -> Option<P<Node>> {
    let mut inner = node;
    while matches!(
        inner.kind(),
        Kind::ParenthesizedExpression | Kind::AsExpression | Kind::TypeAssertionExpression
    ) {
        inner = inner.expression()?;
    }
    (inner.kind() == Kind::PropertyAccessExpression
        && inner.name().is_some_and(|name| name.text() == "prototype"))
    .then_some(inner)
}

/// The built-in whose prototype has the member, for each read in `file` of one of
/// `names`, by where the name starts.
pub(crate) fn collect_owners(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
    names: &PrototypeNames,
) -> HashMap<u32, String> {
    let mut owners = HashMap::new();
    for_each_node(file.as_node(), &mut |node| {
        if node.kind() == Kind::PropertyAccessExpression
            && let Some(name) = node.name()
            && names.names.contains(name.text())
            && let Some((start, _)) = span_key(file.text(), name)
            && let Some(owner) = owner(converter, name)
        {
            owners.insert(start, owner);
        }
    });
    owners
}

/// The one global interface every declaration of the member `name` is in.
fn owner(converter: &mut Converter<'_>, name: P<Node>) -> Option<String> {
    let symbol = converter.checker().get_symbol_at_location_exported(name)?;
    let mut owners = symbol
        .declarations()
        .iter()
        .map(|declaration| declaration.parent().and_then(global_interface));
    let first = owners.next()??;
    owners
        .all(|owner| owner.as_deref() == Some(first.as_str()))
        .then_some(first)
}

/// The built-in whose instances `node` describes, when it is an interface of the
/// global scope.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a declaration in any other place is not global"
)]
fn global_interface(node: P<Node>) -> Option<String> {
    if node.kind() != Kind::InterfaceDeclaration {
        return None;
    }
    let scope = node.parent()?;
    let is_global = match scope.kind() {
        Kind::SourceFile => ast::is_global_source_file(scope),
        Kind::ModuleBlock => scope
            .parent()
            .is_some_and(ast::is_global_scope_augmentation),
        _ => false,
    };
    is_global.then(|| {
        smelt_ts_model::prototype_host(node.name().map_or("", |name| name.text())).to_owned()
    })
}
