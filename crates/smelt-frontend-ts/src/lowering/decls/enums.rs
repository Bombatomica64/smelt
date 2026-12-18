//! TypeScript `enum` declaration lowering into const-folded member values.
//!
//! Smelt does not materialize a distinct HIR enum type. Instead it treats an
//! `enum` as a namespace of compile-time constants: each member folds to a
//! numeric or string [`Literal`], exactly as TypeScript itself computes enum
//! member values. The folded values are stored in
//! the module's constant registry (and mirrored into
//! [`crate::context::HirCtx::enums`] for later modules), so that
//! `EnumName.Member` reads and `case EnumName.Member:` switch labels can inline
//! the same literal a manual `const` would produce.
//!
//! This keeps enum usage flowing through the general const-folding rules rather
//! than a per-enum special case: a member is registered only when its value can
//! be resolved at compile time (an explicit literal/foldable initializer, an
//! implicit auto-increment from the previous numeric member, or a reference to
//! an already-folded member of the same enum). Members whose value cannot be
//! resolved statically are simply not registered, so a later reference falls
//! through to the honest unsupported-lowering blocker instead of silently
//! producing a wrong value.
//!
//! A TypeScript `enum` also names a *type* (`function f(c: Color)`). Since an
//! enum is lowered to its member literals, its natural underlying type is the
//! primitive those literals share — `Float` for a numeric enum, `String` for a
//! string enum. When every folded member shares one primitive, the enum name is
//! registered as a HIR type alias to that primitive so `c: Color` lowers to the
//! concrete `f64`/`String` and a `switch (c)` over folded numeric/string case
//! labels type-checks. Mixed or unresolved enums register no alias and keep
//! their opaque type.

use crate::lowering::js_text::{has_lone_surrogate, js_str_text};
use oxc::ast::ast::{ComputedMemberExpression, Expression, TSEnumDeclaration, TSEnumMemberName};
use std::borrow::Cow;

use crate::error::SmeltError;
use crate::lowering::resolve::{EnumBinding, ValueBinding};
use crate::lowering::{ConstLiteral, EnumFacts, ModuleBuilder};
use smelt_hir::{Body, Expr, ExprId, ExprKind, Item, Literal, Type, TypeAlias};

impl ModuleBuilder<'_> {
    /// Const-fold every statically-resolvable member of an `enum` declaration
    /// and register the results under the enum's name.
    ///
    /// Mirrors TypeScript's own member-value computation:
    /// - An explicit initializer is folded through the shared const-expression
    ///   folder ([`Self::literal_const_expression`]); numeric results also
    ///   advance the auto-increment counter to `value + 1`.
    /// - A member without an initializer takes the running auto-increment value
    ///   (starting at `0`), then advances the counter.
    /// - A member initializer may reference an earlier member of the same enum
    ///   (`A = 1, B = A`); those references resolve against members folded so
    ///   far in this call.
    ///
    /// Registration is best-effort: any member whose value cannot be resolved
    /// at compile time is skipped so its later use produces the ordinary
    /// unsupported blocker rather than an incorrect constant.
    pub(in crate::lowering) fn collect_enum_declaration(&mut self, decl: &TSEnumDeclaration<'_>) {
        self.collect_enum_members(decl, true);
    }

    /// [`Self::collect_enum_declaration`], publishing the folded members to
    /// later modules only when `publish` (a module-level declaration they can
    /// import).
    pub(in crate::lowering) fn collect_enum_members(
        &mut self,
        decl: &TSEnumDeclaration<'_>,
        publish: bool,
    ) {
        let enum_name = decl.id.name.to_string();
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        // A later declaration of the same enum adds to the object the earlier
        // ones built, and its initializers may read their members.
        let symbol = decl.id.symbol_id.get();
        let earlier = symbol.and_then(|symbol| self.enums_by_symbol.get(&symbol).cloned());
        let mut reverse = earlier
            .as_ref()
            .map(|facts| facts.reverse_names.clone())
            .unwrap_or_default();
        let mut members: std::collections::HashMap<String, ConstLiteral> = earlier
            .as_ref()
            .map(|facts| facts.members.clone())
            .unwrap_or_default();
        // Running value for members declared without an initializer. TypeScript
        // starts implicit numbering at 0 and increments after each numeric
        // member (implicit or explicit numeric).
        let mut next_auto = 0.0_f64;
        // The enum object's assignments in the order the emitted code runs
        // them: `E[E["A"] = 0] = "A"` writes `A`, then its reverse key `"0"`.
        let mut assignments: Vec<(String, Literal)> = earlier
            .as_ref()
            .map(|facts| facts.assignments.clone())
            .unwrap_or_default();
        let mut unfolded = earlier
            .as_ref()
            .map(|facts| facts.unfolded.clone())
            .unwrap_or_default();

        for member in &decl.body.members {
            let Some(member_name) = Self::enum_member_name(&member.id) else {
                continue;
            };

            let value = if let Some(initializer) = &member.initializer {
                // Unresolvable initializer: skip this member. A string member
                // (or any non-numeric value) also stops implicit auto-increment
                // in TypeScript, but since we could not fold it we leave the
                // counter untouched and let downstream code report the gap.
                let Some(value) =
                    self.enum_member_initializer_literal(&enum_name, initializer, &members)
                else {
                    unfolded.push(member_name.into_owned());
                    continue;
                };
                value
            } else {
                let literal = ConstLiteral {
                    literal: Literal::Float(next_auto),
                    ty: float_ty,
                };
                next_auto += 1.0_f64;
                literal
            };

            // Keep the auto-increment counter aligned after an explicit numeric
            // member so a following implicit member continues from `value + 1`.
            if let Literal::Float(number) = value.literal {
                next_auto = number + 1.0_f64;
            }

            assignments.push((member_name.to_string(), value.literal.clone()));
            if let Literal::Float(number) = value.literal {
                reverse.push((number, member_name.to_string()));
                assignments.push((
                    Self::numeric_property_key_name(number),
                    Literal::String(member_name.to_string()),
                ));
            }
            members.insert(member_name.into_owned(), value);
        }

        if members.is_empty() {
            return;
        }
        // Register the enum name as a type alias to the primitive its members
        // share, so `c: EnumName` annotations lower to `f64`/`String` and the
        // switch scrutinee matches the folded case labels.
        self.register_enum_underlying_type(decl, &enum_name, &members);

        // Publish to the current module for immediate use, and to the shared
        // context so later modules that import this enum fold its members too.
        let facts = std::rc::Rc::new(EnumFacts {
            members,
            // TypeScript gives a numeric member a reverse entry (`E[0] === "A"`);
            // a string member has none.
            reverse_names: reverse,
            object_entries: unfolded
                .is_empty()
                .then(|| Self::enum_object_entries(assignments.clone())),
            assignments,
            unfolded,
        });
        if let Some(symbol) = symbol {
            self.enums_by_symbol
                .insert(symbol, std::rc::Rc::clone(&facts));
        }
        self.consts
            .set_enum(enum_name.clone(), std::rc::Rc::clone(&facts));
        if publish {
            self.publish_export(|ctx| &mut ctx.enums, enum_name, facts);
        }
    }

    /// The own properties of an enum object, from its assignments in run order.
    ///
    /// A later assignment to a key already written replaces its value in place
    /// (two members with one value: the reverse key keeps the later name). The
    /// result is in JavaScript's own-key order: array-index keys (`"0"`, `"1"`)
    /// first in ascending numeric order, then the other keys in insertion order.
    /// So `enum E { A, B }` is `{ "0": "A", "1": "B", A: 0, B: 1 }`, which is
    /// what `Object.keys(E)` lists.
    fn enum_object_entries(assignments: Vec<(String, Literal)>) -> Vec<(String, Literal)> {
        /// A canonical array index: the decimal spelling of an integer below 2^32 - 1.
        fn array_index(key: &str) -> Option<u32> {
            let index = key.parse::<u32>().ok()?;
            (index != u32::MAX && index.to_string() == key).then_some(index)
        }
        let mut entries: Vec<(String, Literal)> = Vec::new();
        for (key, value) in assignments {
            match entries.iter_mut().find(|(existing, _)| *existing == key) {
                Some(entry) => entry.1 = value,
                None => entries.push((key, value)),
            }
        }
        let (mut indexed, named): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .partition(|(key, _)| array_index(key).is_some());
        indexed.sort_by_key(|(key, _)| array_index(key));
        indexed.extend(named);
        indexed
    }

    /// Lower a bare enum name read as a value to the object TypeScript emits
    /// for it: `Object.values(Status)`, `Object.keys(Color)`, `const e = Status`.
    ///
    /// The object is a string-keyed record whose values are the members' folded
    /// literals plus, for a numeric member, its reverse entry (`"0": "Red"`).
    /// Its value type is the primitive those values share: `string` for a
    /// string enum, `number | string` once any member is numeric (as the
    /// reverse names are strings), which is how TypeScript types
    /// `Object.values` of a numeric enum. Returns `None` for an enum with a
    /// member that did not fold; the read then reaches the unresolved-name
    /// blocker rather than a partial object.
    pub(in crate::lowering) fn enum_object_value(
        &mut self,
        binding: &EnumBinding<'_>,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Option<ExprId> {
        let entries = self.consts.enum_facts(binding)?.object_entries.clone()?;
        let span = self.span(start, end);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let mut value_tys: Vec<smelt_hir::TypeId> = Vec::new();
        for (_, value) in &entries {
            let ty = match value {
                Literal::Float(_) => float_ty,
                Literal::String(_) => string_ty,
                _ => return None,
            };
            if !value_tys.contains(&ty) {
                value_tys.push(ty);
            }
        }
        let value_ty = match value_tys.as_slice() {
            [single] => *single,
            _ => self.union_of_member_types(&value_tys),
        };
        let pairs = entries
            .into_iter()
            .map(|(key, value)| {
                let key = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(key)),
                    ty: string_ty,
                    span,
                });
                let literal_ty = if matches!(value, Literal::Float(_)) {
                    float_ty
                } else {
                    string_ty
                };
                let value = body.push_expr(Expr {
                    kind: ExprKind::Literal(value),
                    ty: literal_ty,
                    span,
                });
                (key, value)
            })
            .collect();
        let ty = self.ctx.krate.types.intern(Type::Dict(string_ty, value_ty));
        Some(body.push_expr(Expr {
            kind: ExprKind::DictLit(pairs),
            ty,
            span,
        }))
    }

    /// Lower `E[key]` on a numeric member of an `enum` to the member's name, the reverse mapping TypeScript emits for every
    /// numeric member (`enum Color { Red }` defines `Color[0] = "Red"`).
    ///
    /// A key that folds to a constant reads its entry statically; any other key
    /// indexes the reverse table `{ "0": "Red", .. }` as a `Record<number, string>`
    /// read would, which is how TypeScript types it (`string`). Two members with
    /// one value keep the later name, as the emitted assignments do. Returns
    /// `None` for every other computed read, including a string key (`E["Red"]`)
    /// and an enum name shadowed by a local binding.
    pub(in crate::lowering) fn enum_reverse_mapping_read(
        &mut self,
        member: &ComputedMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some(facts) = self.enum_named(member.object.without_parentheses()) else {
            return Ok(None);
        };
        let mut table: Vec<(f64, String)> = Vec::new();
        for (value, name) in facts.reverse_names.iter().cloned() {
            match table
                .iter_mut()
                .find(|(existing, _)| existing.to_bits() == value.to_bits())
            {
                Some(entry) => entry.1 = name,
                None => table.push((value, name)),
            }
        }
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let span = self.span(member.span.start, member.span.end);
        let folded = self.literal_const_expression(&member.expression).ok();
        match folded.map(|key| key.literal) {
            Some(Literal::Float(key)) => {
                let Some((_, name)) = table
                    .iter()
                    .find(|(value, _)| value.to_bits() == key.to_bits())
                else {
                    return Ok(None);
                };
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(name.clone())),
                    ty: string_ty,
                    span,
                })));
            }
            Some(_) => return Ok(None),
            None => {}
        }
        let index = self.expression(&member.expression, body)?;
        if !matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, index)),
            Some(Type::Float)
        ) {
            return Ok(None);
        }
        let reverse_entries = table
            .into_iter()
            .map(|(value, member_name)| {
                let value_key = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(Self::numeric_property_key_name(
                        value,
                    ))),
                    ty: string_ty,
                    span,
                });
                let name_value = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(member_name)),
                    ty: string_ty,
                    span,
                });
                (value_key, name_value)
            })
            .collect();
        let table_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Dict(string_ty, string_ty));
        let reverse_table = body.push_expr(Expr {
            kind: ExprKind::DictLit(reverse_entries),
            ty: table_ty,
            span,
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Index {
                receiver: reverse_table,
                index,
            },
            ty: string_ty,
            span,
        })))
    }

    /// Register the enum name as a HIR type alias to its underlying primitive.
    ///
    /// Only registers when every folded member shares one primitive literal
    /// kind (all numeric or all string); a mixed or heterogeneous enum keeps its
    /// opaque type so no incorrect concrete type leaks. The alias mirrors an
    /// ordinary `type EnumName = number`-style declaration and is
    /// pushed into the shared crate so later modules resolve the imported enum's
    /// type identically.
    fn register_enum_underlying_type(
        &mut self,
        decl: &TSEnumDeclaration<'_>,
        enum_name: &str,
        members: &std::collections::HashMap<String, ConstLiteral>,
    ) {
        let all_float = members
            .values()
            .all(|value| matches!(value.literal, Literal::Float(_)));
        let all_string = members
            .values()
            .all(|value| matches!(value.literal, Literal::String(_)));
        let underlying = if all_float {
            Type::Float
        } else if all_string {
            Type::String
        } else {
            return;
        };
        let ty = self.ctx.krate.types.intern(underlying);
        let name_text = self.types.qualify(enum_name);
        let name = self.declared_type_name_symbol(enum_name, &name_text);
        let item = self.ctx.krate.push_item(Item::TypeAlias(TypeAlias {
            name,
            type_params: Vec::new(),
            ty,
            span: self.span(decl.span.start, decl.span.end),
            decode_facts: None,
        }));
        self.items.insert(name_text, item);
    }

    /// Fold an `enum` member initializer, resolving references to earlier
    /// members of the same enum against `members`.
    ///
    /// Returns `None` when the initializer is not a compile-time constant so the
    /// caller can skip registering the member.
    fn enum_member_initializer_literal(
        &mut self,
        enum_name: &str,
        initializer: &Expression<'_>,
        members: &std::collections::HashMap<String, ConstLiteral>,
    ) -> Option<ConstLiteral> {
        // `A = 1, B = A, AB = A | B`: a name of an earlier member, bare or
        // qualified by the enum (`F.A`), folds to that member's value anywhere
        // in the initializer. The scope is consulted before every other name
        // (`resolve_const_literal_by_name`), so an enum-local name shadows a
        // module const with the same spelling, as in TypeScript.
        let previous = self
            .enum_folding_scope
            .replace((enum_name.to_owned(), members.clone()));
        let value = self.literal_const_expression(initializer).ok();
        self.enum_folding_scope = previous;
        value
    }

    /// The value of member `name` of the `enum` being folded, when `enum_name`
    /// is that enum (`None` for a bare name) and the member is folded already.
    pub(in crate::lowering) fn enum_folding_member(
        &self,
        enum_name: Option<&str>,
        name: &str,
    ) -> Option<ConstLiteral> {
        let (folding, members) = self.enum_folding_scope.as_ref()?;
        if enum_name.is_some_and(|enum_name| enum_name != folding) {
            return None;
        }
        members.get(name).cloned()
    }

    /// Return the source spelling of a supported enum member name.
    ///
    /// Only plain identifier and string-literal member names have a stable
    /// runtime key that a `case EnumName.Member:` label or `EnumName.Member`
    /// read can reference; computed names are not lowered.
    fn enum_member_name<'a>(name: &'a TSEnumMemberName<'a>) -> Option<Cow<'a, str>> {
        match name {
            TSEnumMemberName::Identifier(ident) => Some(Cow::Borrowed(ident.name.as_str())),
            TSEnumMemberName::String(string) if has_lone_surrogate(string.value) => None,
            TSEnumMemberName::String(string) => Some(js_str_text(string.value)),
            TSEnumMemberName::ComputedString(_) | TSEnumMemberName::ComputedTemplateString(_) => {
                None
            }
        }
    }

    /// What the enum `object` names folds to: an enum this module declares or
    /// imports, or one read through a namespace import (`ns.Mode`).
    ///
    /// The name is resolved first ([`Self::resolve_value`]): a local that
    /// shadows the enum is not it.
    pub(in crate::lowering) fn enum_named(
        &self,
        object: &Expression<'_>,
    ) -> Option<std::rc::Rc<EnumFacts>> {
        let path = self.module_binding_path(object)?;
        let ValueBinding::Enum(binding) = self.resolve_value(&path) else {
            return None;
        };
        self.consts.enum_facts(&binding).cloned()
    }

    /// Resolve `EnumName.Member` to its const-folded member value, if known.
    ///
    /// Shared by the switch-label folder and the ordinary static-member reader
    /// so both inline the identical literal for an enum member reference.
    pub(in crate::lowering) fn enum_member_literal(
        &self,
        object: &Expression<'_>,
        member_name: &str,
    ) -> Option<ConstLiteral> {
        self.enum_named(object)?.members.get(member_name).cloned()
    }
}
