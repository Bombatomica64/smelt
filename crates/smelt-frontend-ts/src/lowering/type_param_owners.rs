//! Which declaring ITEM owns each type parameter of a module.
//!
//! `Type::TypeParam` is identified by its symbol alone, and every substitution
//! map in the pipeline is keyed by it, so the symbol has to say WHICH
//! parameter it is, not only how it is spelled. Two unrelated parameters that
//! share a spelling (`class Holder<Value>` and `class Parser<Value>`) must be
//! two types, or a substitution meant for one silently rewrites the other.
//!
//! The identity is the declaring item: the function, class, interface, type
//! alias or method that declares the parameter, plus the parameter's name. It
//! is deliberately NOT the declaration site: the overload signatures of one
//! function (`function pick<T, K>(..): ..; function pick<T, K>(..) {..}`) each
//! spell their own `<T, K>` list, but TypeScript treats them as one item, and a
//! body that reads `T` must see the same `T` its overloads describe. Likewise a
//! method's overloads and a merged `interface` share their parameters.
//!
//! The owner key is a path of item names from the module root (`Parser.set`,
//! `static Box.of`), qualified by the module. A declaration that is not a named
//! item (an arrow, a function or class expression, a function type, a call
//! signature in a type literal, a namespace block) has no overload set and is
//! keyed by its own source offset instead, which also keeps it distinct from a
//! same-named parameter of the item around it (`function f<T>() { const g =
//! <T>(x: T) => x }`).
//!
//! Rust has one more rule: a method may not name a parameter as its class does
//! (`class Shelf<T> { swapped<T>(item: T) .. }`), so the inner one is written
//! under a free name. A static method sees none of its class's.
//!
//! The scan is purely syntactic and runs once per parse, before any type
//! parameter is interned; both the predeclaration pass and the body pass key
//! the same declaration to the same owner.

use std::collections::{HashMap, HashSet};

use crate::context::ModuleKey;
use oxc::ast::ast::{
    ArrowFunctionExpression, Class, Function, FunctionType, MethodDefinition, MethodDefinitionKind,
    Program, TSCallSignatureDeclaration, TSConstructSignatureDeclaration, TSConstructorType,
    TSFunctionType, TSInterfaceBody, TSInterfaceDeclaration, TSMethodSignature, TSModuleBlock,
    TSSignature, TSTypeAliasDeclaration, TSTypeParameterDeclaration,
};
use oxc::ast_visit::{Visit, walk};
use oxc::semantic::ScopeFlags;

/// Which type parameter a declaration makes, and how Rust spells it.
#[derive(Debug, Clone)]
pub(super) struct TypeParamOwner {
    /// The module of the item that declares it, when it is not the one that spells
    /// the parameter: an interface of a `declare module` block shares its
    /// parameters with the declaration it adds to.
    pub(super) module: Option<ModuleKey>,
    /// The item's path in its module.
    pub(super) item: String,
    /// The name it is written under, where its own is taken.
    pub(super) written: Option<String>,
}

/// Map every type parameter's span start to the item that declares it (see the
/// module docs).
pub(super) fn type_param_owners(program: &Program<'_>) -> HashMap<u32, TypeParamOwner> {
    let mut collector = OwnerCollector::default();
    collector.visit_program(program);
    collector.owners
}

/// Walks a module and records the owner path of each type-parameter list.
#[derive(Default)]
struct OwnerCollector {
    /// Owner path segments from the module root down to the current item.
    path: Vec<String>,
    /// A segment chosen by the parent for the next owner node it visits
    /// (a class method's or interface member's name), consumed by that node.
    named_next: Option<String>,
    /// Type-parameter span start -> owner.
    owners: HashMap<u32, TypeParamOwner>,
    /// The type parameters of the class or interface around the current item.
    class_params: HashSet<String>,
    /// Where the list that declares them starts.
    class_list: Option<u32>,
}

impl OwnerCollector {
    /// Run `walk` with `segment` pushed as the innermost owner.
    fn within(&mut self, segment: String, walk: impl FnOnce(&mut Self)) {
        self.path.push(segment);
        walk(self);
        self.path.pop();
    }

    /// Run `walk` over the members of a class or interface that declares
    /// `params`.
    fn within_class(
        &mut self,
        segment: String,
        params: Option<&TSTypeParameterDeclaration<'_>>,
        walk: impl FnOnce(&mut Self),
    ) {
        let own = names_of(params);
        let around = std::mem::replace(&mut self.class_params, own);
        let around_at = std::mem::replace(&mut self.class_list, params.map(|list| list.span.start));
        self.within(segment, walk);
        self.class_params = around;
        self.class_list = around_at;
    }

    /// The segment of an owner node: the name its parent chose, else `@offset`.
    fn segment_or_offset(&mut self, start: u32) -> String {
        self.named_next
            .take()
            .unwrap_or_else(|| format!("@{start}"))
    }
}

/// The names `params` declares.
fn names_of(params: Option<&TSTypeParameterDeclaration<'_>>) -> HashSet<String> {
    params
        .into_iter()
        .flat_map(|list| &list.params)
        .map(|param| param.name.name.to_string())
        .collect()
}

impl<'a> Visit<'a> for OwnerCollector {
    fn visit_ts_type_parameter_declaration(&mut self, it: &TSTypeParameterDeclaration<'a>) {
        let path = self.path.join(".");
        let mut taken = names_of(Some(it));
        let is_the_class_list = self.class_list == Some(it.span.start);
        for param in &it.params {
            let name = param.name.name.as_str();
            let written = (!is_the_class_list && self.class_params.contains(name)).then(|| {
                let free = (2..=u32::MAX)
                    .map(|number| format!("{name}{number}"))
                    .find(|free| !taken.contains(free) && !self.class_params.contains(free));
                free.unwrap_or_else(|| name.to_owned())
            });
            taken.extend(written.clone());
            let owner = TypeParamOwner {
                module: None,
                item: path.clone(),
                written,
            };
            self.owners.insert(param.span.start, owner);
        }
        walk::walk_ts_type_parameter_declaration(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        // A named DECLARATION (an implementation or an overload signature) is
        // an item; an expression is not, even when it has a name.
        let declared_name = matches!(
            it.r#type,
            FunctionType::FunctionDeclaration | FunctionType::TSDeclareFunction
        )
        .then(|| it.id.as_ref().map(|id| id.name.to_string()))
        .flatten();
        let segment = self
            .named_next
            .take()
            .unwrap_or_else(|| declared_name.unwrap_or_else(|| format!("@{}", it.span.start)));
        self.within(segment, |this| walk::walk_function(this, it, flags));
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.named_next = None;
        let segment = format!("@{}", it.span.start);
        self.within(segment, |this| {
            walk::walk_arrow_function_expression(this, it);
        });
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.named_next = None;
        let segment = match (&it.id, it.is_declaration()) {
            (Some(id), true) => id.name.to_string(),
            _ => format!("@{}", it.span.start),
        };
        self.within_class(segment, it.type_parameters.as_deref(), |this| {
            walk::walk_class(this, it);
        });
    }

    fn visit_method_definition(&mut self, it: &MethodDefinition<'a>) {
        // Decorators and the key are visited first and outside the method, so
        // nothing in them can take the method's segment.
        self.visit_decorators(&it.decorators);
        self.visit_property_key(&it.key);
        let name = if it.computed {
            None
        } else {
            it.key
                .static_name()
                .map(|name| crate::lowering::js_text::static_name_text(name).into_owned())
                .or_else(|| it.key.private_name().map(|name| format!("#{name}")))
        };
        self.named_next = Some(match name {
            Some(name) if it.r#static => format!("static {name}"),
            Some(name) => name,
            None => format!("@{}", it.span.start),
        });
        let flags = match it.kind {
            MethodDefinitionKind::Get => ScopeFlags::Function | ScopeFlags::GetAccessor,
            MethodDefinitionKind::Set => ScopeFlags::Function | ScopeFlags::SetAccessor,
            MethodDefinitionKind::Constructor => ScopeFlags::Function | ScopeFlags::Constructor,
            MethodDefinitionKind::Method => ScopeFlags::Function,
        };
        if it.r#static {
            // The class's parameters are out of scope in it.
            let around = std::mem::take(&mut self.class_params);
            self.visit_function(&it.value, flags);
            self.class_params = around;
        } else {
            self.visit_function(&it.value, flags);
        }
    }

    fn visit_ts_interface_declaration(&mut self, it: &TSInterfaceDeclaration<'a>) {
        self.named_next = None;
        let segment = it.id.name.to_string();
        self.within_class(segment, it.type_parameters.as_deref(), |this| {
            walk::walk_ts_interface_declaration(this, it);
        });
    }

    fn visit_ts_interface_body(&mut self, it: &TSInterfaceBody<'a>) {
        // An interface's members are items of the interface: overloads of one
        // method (or of its call signature) share their parameters. The same
        // signatures inside a type literal are anonymous.
        for signature in &it.body {
            self.named_next = match signature {
                TSSignature::TSMethodSignature(method) if !method.computed => method
                    .key
                    .static_name()
                    .map(|name| crate::lowering::js_text::static_name_text(name).into_owned()),
                TSSignature::TSCallSignatureDeclaration(_) => Some("()".to_owned()),
                TSSignature::TSConstructSignatureDeclaration(_) => Some("new()".to_owned()),
                _ => None,
            };
            self.visit_ts_signature(signature);
            self.named_next = None;
        }
    }

    fn visit_ts_method_signature(&mut self, it: &TSMethodSignature<'a>) {
        let segment = self.segment_or_offset(it.span.start);
        self.within(segment, |this| walk::walk_ts_method_signature(this, it));
    }

    fn visit_ts_call_signature_declaration(&mut self, it: &TSCallSignatureDeclaration<'a>) {
        let segment = self.segment_or_offset(it.span.start);
        self.within(segment, |this| {
            walk::walk_ts_call_signature_declaration(this, it);
        });
    }

    fn visit_ts_construct_signature_declaration(
        &mut self,
        it: &TSConstructSignatureDeclaration<'a>,
    ) {
        let segment = self.segment_or_offset(it.span.start);
        self.within(segment, |this| {
            walk::walk_ts_construct_signature_declaration(this, it);
        });
    }

    fn visit_ts_type_alias_declaration(&mut self, it: &TSTypeAliasDeclaration<'a>) {
        self.named_next = None;
        let segment = it.id.name.to_string();
        self.within(segment, |this| {
            walk::walk_ts_type_alias_declaration(this, it);
        });
    }

    fn visit_ts_function_type(&mut self, it: &TSFunctionType<'a>) {
        self.named_next = None;
        let segment = format!("@{}", it.span.start);
        self.within(segment, |this| walk::walk_ts_function_type(this, it));
    }

    fn visit_ts_constructor_type(&mut self, it: &TSConstructorType<'a>) {
        self.named_next = None;
        let segment = format!("@{}", it.span.start);
        self.within(segment, |this| walk::walk_ts_constructor_type(this, it));
    }

    fn visit_ts_module_block(&mut self, it: &TSModuleBlock<'a>) {
        // Namespace members are items of THEIR namespace: `A.f` and `B.f`
        // are different functions.
        self.named_next = None;
        let segment = format!("@{}", it.span.start);
        self.within(segment, |this| walk::walk_ts_module_block(this, it));
    }
}

#[cfg(test)]
mod tests {
    use super::{TypeParamOwner, type_param_owners};
    use oxc::allocator::Allocator;
    use oxc::parser::Parser;
    use oxc::span::SourceType;

    /// Every type parameter of `source` in source order, as (spelling, owner).
    fn owners_of(source: &str) -> Vec<(String, String)> {
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let mut found = type_param_owners(&parsed.program)
            .into_iter()
            .collect::<Vec<_>>();
        found.sort_by_key(|(start, _)| *start);
        found
            .into_iter()
            .map(|(start, TypeParamOwner { item: owner, .. })| {
                let name = usize::try_from(start)
                    .ok()
                    .and_then(|start| source.get(start..))
                    .unwrap_or_default()
                    .chars()
                    .take_while(|c| c.is_alphanumeric())
                    .collect();
                (name, owner)
            })
            .collect()
    }

    /// A method's parameter named as its class's is written under a free name;
    /// a function in a function may repeat the name.
    #[test]
    fn a_method_does_not_repeat_the_name_of_its_class() {
        let source = "class Shelf<T, T2> { swap<T>(a: T): T { return a } static of<T>(a: T): void {} }\n\
                      interface Rack<T> { swap<T>(a: T): T }\n\
                      function outer<T>(a: T) { const g = <T>(x: T) => x; }";
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
        let mut found: Vec<_> = type_param_owners(&parsed.program).into_iter().collect();
        found.sort_by_key(|(start, _)| *start);
        let written: Vec<_> = found
            .iter()
            .map(|(_, owner)| owner.written.as_deref())
            .collect();
        assert_eq!(
            written,
            [None, None, Some("T3"), None, None, Some("T2"), None, None]
        );
    }

    /// Overload signatures of one function share the function as owner, while
    /// same-named parameters of different items have different owners.
    #[test]
    fn overloads_share_owner_and_items_do_not() {
        let owners = owners_of(
            "function pick<T>(a: T): T;\nfunction pick<T>(a: T): T { return a }\n\
             class Holder<Value> {}\nabstract class Parser<Value> { abstract parse<D>(d: D): Value; parse2<D>(d: D) {} }\n\
             interface I<T> { m<U>(u: U): U; m<U>(u: U, x: number): U; <C>(c: C): C }\n\
             type Alias<T> = { m<U>(u: U): U };\n\
             function outer<T>() { const g = <T>(x: T) => x; }",
        );
        let owner_list = owners
            .iter()
            .map(|(_, owner)| owner.as_str())
            .collect::<Vec<_>>();
        let named = [
            "pick",
            "pick",
            "Holder",
            "Parser",
            "Parser.parse",
            "Parser.parse2",
            "I",
            "I.m",
            "I.m",
            "I.()",
            "Alias",
        ];
        assert_eq!(
            owner_list.get(..named.len()),
            Some(named.as_slice()),
            "{owner_list:?}"
        );
        let tail = owner_list.get(named.len()..).unwrap_or_default();
        assert_eq!(tail.len(), 3, "{owner_list:?}");
        assert!(
            tail.first()
                .is_some_and(|owner| owner.starts_with("Alias.@")),
            "{owner_list:?}"
        );
        assert_eq!(tail.get(1), Some(&"outer"), "{owner_list:?}");
        assert!(
            tail.get(2)
                .is_some_and(|owner| owner.starts_with("outer.@")),
            "{owner_list:?}"
        );
    }
}
