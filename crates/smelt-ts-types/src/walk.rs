//! Span-keyed type collection over the analysed source files.
//!
//! This is the walk behind TypeScript's `.types` conformance baselines
//! (`tsrs_testrunner::type_symbol_baseline`): every expression, identifier and
//! declaration name that is not itself part of a type annotation is asked for
//! `getTypeAtLocation`. The result is keyed by the node's token span, which is
//! `skip_trivia(pos)..end`: the same byte range oxc reports for the node, so
//! the frontend can look a type up with the span it already holds.
//!
//! When several nodes share one span (an identifier that is also a whole
//! expression statement's expression, a parenthesised node), the outermost
//! node wins because the walk is pre-order and keeps the first entry.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the span walk and its key types are used by the crate root"
)]

use std::collections::HashMap;

use smelt_ts_model::TsTypeKind;
use tsrs_ast::{self as ast, Kind, Node, SourceFile, Symbol};
use tsrs_checker::Type;
use tsrs_core::P;

use crate::convert::Converter;
use crate::{FileTypes, SpanKey};

/// Span-keyed types of one file: value positions and type annotations.
pub(crate) struct CollectedTypes {
    /// `getTypeAtLocation` of every value-position node.
    pub(crate) values: FileTypes,
    /// `getTypeFromTypeNode` of every type annotation node.
    pub(crate) type_nodes: FileTypes,
    /// The evolved type of each evolving-array variable, keyed by its
    /// declaration name; see [`EvolvingArrays`].
    pub(crate) evolved_arrays: FileTypes,
    pub(crate) calls: HashMap<SpanKey, (smelt_ts_model::model::TsSignature, usize)>,
}

/// The evolved types of one evolving array's reads, in source order.
type EvolvedReads = Vec<P<Type>>;

/// Variables declared `const x = []` (no annotation), whose type TypeScript
/// grows with every `x.push(..)` and `x[i] = ..` ("evolving arrays").
///
/// TypeScript reports `any[]` at the declaration and at every mutation
/// receiver. Only a later plain read (`return x`) shows the type the pushes
/// built so far (`T[]`). A Rust port declares the local once with a type that
/// holds every element any path pushes, so the facts carry, per declaration
/// name, the array of the UNION of the element types of all its reads whose
/// element is neither `any` nor `never`.
///
/// Not the last read's: flow typing grows an evolving array along each path,
/// not across branches, so in `if (c) { xs.push(1); use(xs) } xs.push("a");
/// return xs` the last read is `string[]` and misses the `number` the first
/// branch pushed.
struct EvolvingArrays<'text> {
    /// The text of the file being walked, which spans are keyed in.
    text: &'text str,
    /// Declared symbol → span of its declaration name.
    declarations: HashMap<P<Symbol>, SpanKey>,
    /// The declared names, to skip the symbol lookup for every other identifier.
    names: std::collections::HashSet<&'static str>,
    /// Every evolved read of each declaration, in source order.
    reads: HashMap<SpanKey, EvolvedReads>,
}

impl<'text> EvolvingArrays<'text> {
    /// A tracker for the file whose text is `text`, with nothing declared.
    fn new(text: &'text str) -> Self {
        Self {
            text,
            declarations: HashMap::new(),
            names: std::collections::HashSet::new(),
            reads: HashMap::new(),
        }
    }

    /// Records `node` when it declares an evolving array.
    fn declare(&mut self, node: P<Node>) {
        if node.kind() != Kind::VariableDeclaration {
            return;
        }
        let declaration = node.as_variable_declaration();
        let Some(initializer) = declaration.initializer() else {
            return;
        };
        if declaration.type_().is_some()
            || initializer.kind() != Kind::ArrayLiteralExpression
            || !initializer.elements().is_empty()
            || declaration.name().kind() != Kind::Identifier
        {
            return;
        }
        let (Some(symbol), Some(key)) = (node.symbol(), span_key(self.text, declaration.name()))
        else {
            return;
        };
        self.declarations.insert(symbol, key);
        self.names.insert(declaration.name().text());
    }

    /// Records a value-position `node` of type `ty` (converted to `id`) as a
    /// read of the evolving array it names, when it reads one and TypeScript
    /// has resolved its element there ([`is_evolved_array`]).
    fn observe_value(
        &mut self,
        converter: &mut Converter<'_>,
        node: P<Node>,
        id: crate::TsTypeId,
        ty: P<Type>,
    ) {
        if is_evolved_array(converter, id)
            && let Some(declaration) = self.read_of(converter, node)
        {
            self.reads.entry(declaration).or_default().push(ty);
        }
    }

    /// The evolved type of each declaration with at least one evolved read,
    /// keyed by its declaration name ([`joined_evolved_array`]).
    fn into_evolved_types(self, converter: &mut Converter<'_>) -> FileTypes {
        let mut evolved = FileTypes::new();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "keyed inserts, one per declaration"
        )]
        for (declaration, reads) in self.reads {
            if let Some(id) = joined_evolved_array(converter, &reads) {
                evolved.insert(declaration, id);
            }
        }
        evolved
    }

    /// The declaration-name span of the evolving array `node` reads, when it
    /// is a read of one (and not the declaration name itself).
    fn read_of(&self, converter: &mut Converter<'_>, node: P<Node>) -> Option<SpanKey> {
        if node.kind() != Kind::Identifier || !self.names.contains(node.text()) {
            return None;
        }
        let symbol = converter.checker().get_symbol_at_location_exported(node)?;
        let declaration = *self.declarations.get(&symbol)?;
        (span_key(self.text, node) != Some(declaration)).then_some(declaration)
    }
}

/// Whether `id` is an array type whose element TypeScript has resolved: not
/// the `any[]` of an evolving array still being built, nor the `never[]` of
/// one nothing was ever pushed to.
fn is_evolved_array(converter: &Converter<'_>, id: crate::TsTypeId) -> bool {
    let Some(TsTypeKind::Array { element, .. }) = converter.kind_of_converted(id) else {
        return false;
    };
    !matches!(
        converter.kind_of_converted(*element),
        None | Some(TsTypeKind::Any | TsTypeKind::Never)
    )
}

/// Collects the type of every value-position node and type node in `file`.
pub(crate) fn collect_file_types(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
) -> CollectedTypes {
    let mut collected = CollectedTypes {
        values: HashMap::new(),
        type_nodes: HashMap::new(),
        evolved_arrays: HashMap::new(),
        calls: HashMap::new(),
    };
    let text = file.text();
    let mut evolving = EvolvingArrays::new(text);
    let mut work: Vec<P<Node>> = vec![file.as_node()];
    while let Some(node) = work.pop() {
        evolving.declare(node);
        proto_dump_call(converter, text, node);
        if node.kind() == Kind::CallExpression && std::env::var_os("SMELT_PROTO").is_some()
            && let Some(key) = span_key(text, node)
        {
            let signature = converter.checker().get_resolved_signature_exported(node);
            let index = signature.declaration().and_then(|declaration| {
                declaration.symbol()?.declarations().iter()
                    .filter(|other| other.kind() == declaration.kind() && other.body().is_none())
                    .position(|other| *other == declaration)
            }).unwrap_or(usize::MAX);
            let converted = converter.signature(signature);
            collected.calls.insert(key, (converted, index));
        }
        if let Some(key) = span_key(text, node) {
            if is_value_position(node) && !collected.values.contains_key(&key) {
                let ty = converter.checker().get_type_at_location(node);
                let id = converter.convert_root(ty);
                collected.values.insert(key, id);
                evolving.observe_value(converter, node, id, ty);
            } else if is_annotation_type_node(node) && !collected.type_nodes.contains_key(&key) {
                let ty = converter.checker().get_type_from_type_node_exported(node);
                collected.type_nodes.insert(key, converter.convert_root(ty));
            }
        }
        push_children_in_order(node, &mut work);
    }
    collected.evolved_arrays = evolving.into_evolved_types(converter);
    collected
}

/// The array type holding every element type of `reads`, the evolved types of
/// one evolving array's reads: one read's type as it is, or an array of the
/// union of their element types.
fn joined_evolved_array(
    converter: &mut Converter<'_>,
    reads: &[P<Type>],
) -> Option<crate::TsTypeId> {
    let (&first, rest) = reads.split_first()?;
    if rest.iter().all(|&read| read == first) {
        return Some(converter.convert_root(first));
    }
    let mut elements: Vec<P<Type>> = Vec::new();
    for &read in reads {
        let element = *converter
            .checker()
            .get_type_arguments_exported(read)
            .first()?;
        if !elements.contains(&element) {
            elements.push(element);
        }
    }
    let union = converter.checker().get_union_type_exported(&elements);
    let element = converter.convert_root(union);
    Some(converter.array_of(element))
}

/// Whether `node` is a type annotation whose evaluated type is meaningful on its own.
///
/// Heritage clauses (`extends Base<T>`) are expressions with type arguments,
/// `infer X` only binds inside a conditional, and a type predicate
/// (`x is T`) is a boolean-returning signature form; none is a standalone type.
fn is_annotation_type_node(node: P<Node>) -> bool {
    ast::is_type_node(node)
        && !matches!(node.kind(), Kind::ExpressionWithTypeArguments)
        && !ast::is_infer_type_node(node)
        && !ast::is_type_predicate_node(node)
}

/// Whether `node` denotes a value whose type the frontend may ask about.
///
/// Two syntactic positions the `.types` baseline prints are left out because
/// the checker answers a different question there than "the type of this
/// value": a spread (`...xs` in a call or array, `...o` in an object literal)
/// reports the *iterated element* type, and the key of a non-shorthand
/// object-literal property (`{ ada: 10 }`) reports the *property's* type.
/// Shorthand properties (`{ id }`) stay: their name is also the value read.
fn is_value_position(node: P<Node>) -> bool {
    (ast::is_expression_node(node)
        || node.kind() == Kind::Identifier
        || ast::is_declaration_name(node))
        && !ast::is_part_of_type_node(node)
        && !ast::is_omitted_expression(node)
        && !matches!(node.kind(), Kind::SpreadElement | Kind::SpreadAssignment)
        && !is_object_literal_key(node)
}

/// Whether `node` is the key of a non-shorthand object-literal property.
fn is_object_literal_key(node: P<Node>) -> bool {
    node.parent()
        .is_some_and(|parent| ast::is_property_assignment(parent) && parent.name() == Some(node))
}

/// The node's token span, or `None` for synthesized nodes without source positions.
fn span_key(text: &str, node: P<Node>) -> Option<SpanKey> {
    let pos = node.pos().source_offset()?;
    let end = node.end().source_offset()?;
    Some((tsrs_scanner::skip_trivia(text, pos), end))
}

/// Pushes the children of `node` so they pop in source order (keeping the walk pre-order).
fn push_children_in_order(node: P<Node>, work: &mut Vec<P<Node>>) {
    let mut children = Vec::new();
    node.for_each_child(&mut |child| {
        children.push(child);
        false
    });
    children.reverse();
    work.append(&mut children);
}

/// PROTOTYPE: append one TSV line per call, with the checker's resolved signature.
fn proto_dump_call(converter: &mut Converter<'_>, text: &str, node: P<Node>) {
    use std::io::Write as _;
    let Ok(path) = std::env::var("SMELT_PROTO_SIGS") else { return };
    if node.kind() != Kind::CallExpression { return }
    let Some((start, end)) = span_key(text, node) else { return };
    let signature = converter.checker().get_resolved_signature_exported(node);
    let caller = crate::convert::location_of(node).map_or(String::new(), |at| at.file);
    let Some(declaration) = signature.declaration() else { return };
    let Some(at) = crate::convert::location_of(declaration) else { return };
    let mut siblings = 0;
    let mut index = 0;
    let mut has_body = declaration.body().is_some();
    if let Some(symbol) = declaration.symbol() {
        for &other in symbol.declarations() {
            if other.kind() != declaration.kind() { continue }
            if other.body().is_some() { has_body = true; continue }
            if other == declaration { index = siblings; }
            siblings += 1;
        }
    }
    let generic = signature.target().is_some_and(|t| !t.type_parameters().is_empty());
    let printed = converter.checker().signature_to_string_ex(signature, None, tsrs_checker::TypeFormatFlags::NoTruncation, None);
    let converted = converter.signature(signature);
    let mut roots: Vec<_> = converted.parameters.iter().map(|p| p.ty).collect();
    roots.push(converted.return_type);
    let mut flags = std::collections::BTreeSet::new();
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = roots.pop() {
        if !seen.insert(id) { continue }
        match converter.kind_of_converted(id) {
            Some(TsTypeKind::Any) => { flags.insert("any".to_owned()); }
            Some(TsTypeKind::Unknown) => { flags.insert("unknown".to_owned()); }
            Some(TsTypeKind::TypeParameter { name, .. }) => { flags.insert(format!("T:{name}")); }
            Some(TsTypeKind::Deferred(_)) => { flags.insert("deferred".to_owned()); }
            Some(TsTypeKind::Truncated) => { flags.insert("truncated".to_owned()); }
            Some(TsTypeKind::Array { element, .. }) => roots.push(*element),
            Some(TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members)) => roots.extend(members),
            Some(TsTypeKind::Tuple { elements, .. }) => roots.extend(elements.iter().map(|e| e.ty)),
            Some(TsTypeKind::Named { type_arguments, .. }) => roots.extend(type_arguments),
            Some(TsTypeKind::Object(object)) => {
                roots.extend(object.properties.iter().map(|p| p.ty));
                for s in &object.call_signatures { roots.extend(s.parameters.iter().map(|p| p.ty)); roots.push(s.return_type); }
            }
            _ => {}
        }
    }
    let at_ty = converter.checker().get_type_at_location(node);
    let at_text = converter.checker().type_to_string_exported(at_ty).replace(['\n','\t'], " ");
    let generic_result = converter.checker().get_signatures_of_type_exported(at_ty, tsrs_checker::SignatureKind::Call).iter().any(|s| !s.type_parameters().is_empty());
    let name = declaration.symbol().map_or(String::new(), |s| s.name().to_owned());
    let flags = flags.into_iter().collect::<Vec<_>>().join(",");
    if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(out, "{caller}\t{start}\t{end}\t{}\t{}\t{name}\t{index}\t{siblings}\t{has_body}\t{generic}\t{flags}\t{generic_result}\t{at_text}\t{}", at.file, at.start, printed.replace(['\n','\t'], " "));
    }
}
