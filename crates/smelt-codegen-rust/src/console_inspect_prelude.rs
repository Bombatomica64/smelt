//! `console.log`'s value formatter — Node's `util.inspect` — as emitted Rust.
//!
//! `console.log(value)` does not stringify a non-string argument with
//! `String(value)`; it renders it with `util.inspect`, whose output is a
//! JavaScript-literal-like picture of the value:
//!
//! | source | Node | before this module |
//! | --- | --- | --- |
//! | `console.log([1, 2, 3])` | `[ 1, 2, 3 ]` | `[1.0, 2.0, 3.0]` (Rust `Debug`) |
//! | `console.log(["age", 42] as [string, number])` | `[ 'age', 42 ]` | `("age", 42.0)` |
//! | `console.log({ x: 1 })` (an interface record) | `{ x: 1 }` | `[object Object]` |
//! | `console.log(new Map([["a", 1]]))` | `Map(1) { 'a' => 1 }` | `[object Object]` |
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631), whose debugging
//! guide (`docs/bundler/aot-debugging.mdx`) checks compiled output by comparing
//! it with the same program run by the JavaScript runtime: this formatter is
//! what made Smelt's `console.log` output comparable with Node's at all.
//!
//! # The rule
//!
//! The formatter is a trait, [`INSPECT_TRAIT`], with one impl per Rust storage
//! type a TypeScript value can have: the scalars, `Option`, tuples, the
//! generated containers (`SmeltList`, `SmeltRecord`, `SmeltJsMap`, the two set
//! containers), the erased carrier, and — emitted per program — every
//! non-generic generated record struct and concrete union enum. So the impl is
//! chosen by the value's REAL Rust type, the shape a hand-written Rust port
//! would give it (a `Display`-like trait per type), never by erasing the value
//! into `SmeltUnknown` to format it.
//!
//! Each impl follows `lib/internal/util/inspect.js` (Node 24):
//!
//! * `formatValue`/`formatRaw`: strings are quoted with `strEscape` inside a
//!   container (single quotes, falling back to `"` and then `` ` `` when the
//!   string contains the quote), numbers use the console number rule (`-0`),
//!   containers past depth 2 collapse to `[Array]` / `[Object]` /
//!   `[ClassName]` / `[Map]` / `[Set]`, and at most 100 entries are shown
//!   (`... N more items`).
//! * `reduceToSingleString`: entries go on one line (`[ a, b ]`, `{ k: v }`)
//!   when the innermost nesting below this container is shallower than 3 and
//!   the line fits in 80 columns, and one entry per line otherwise.
//! * `groupArrayElements`: an array of more than 6 short entries is laid out
//!   in aligned columns, numbers right-aligned and anything else left-aligned.
//! * `formatValue`'s cycle check: an object found inside itself prints as
//!   `[Circular *n]`, and the place it is drawn at starts with `<ref *n>`. Every
//!   container with an identity hands its object id to the drawing function
//!   (`SmeltInspectContext::circular_text`); a reference record's is the one its
//!   erased view has, so a cycle through both is still one object.
//!
//! A top-level `console.log` STRING argument prints raw, not quoted, which is
//! the trait's `smelt_console_text` entry point (a union holding a string
//! prints it raw too).
//!
//! # Behavioral and type-preservation requirements
//!
//! * Behavior: for every value this formatter accepts, the printed text is
//!   byte-identical to `node` 24's `console.log` of the same source value. The
//!   end-to-end corpus checks the generated program's stdout against the golden
//!   AND the golden against `node` itself (`verify_end_to_end_example`).
//! * Types: no value is erased to format it. A list of numbers is inspected as
//!   a `SmeltList<f64>`, a record as its generated struct; only a value that
//!   was ALREADY a `SmeltUnknown` (a source `unknown`) is inspected through the
//!   erased carrier's own impl.
//!
//! # Known gaps (documented, not silently wrong)
//!
//! * A shape the emitter cannot prove inspectable — a record
//!   holding a function, a `HashMap`-backed `Record` whose iteration order is
//!   not JavaScript's — keeps the previous rendering; see
//!   `FunctionEmitter::type_is_console_inspectable`.
//! * An erased object carrying runtime markers (`__smelt_*`, a `Map`/`Set`/
//!   `Error` view, a class view with prototype methods) or a function prints
//!   through `Display for SmeltUnknown` as before.
//! * `T | null` and `T | undefined` share one Rust `Option`, whose impl prints
//!   `undefined`. The type tells them apart (`TypeInterner::absent_is_null`),
//!   and the emitter hands a `T | null` position its own inspector
//!   (`emitter::absent_value`); a `T | null | undefined` prints `undefined`.
//! * Record struct fields print in DECLARATION order. A literal written in a
//!   different key order than its interface declares prints in the
//!   interface's order, where Node prints the literal's.
//! * Entry widths are counted in `char`s; Node counts display width, which
//!   differs for East-Asian wide characters.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are shared with the parent module and the emitter shards"
)]

/// The emitted trait's name.
pub(crate) const INSPECT_TRAIT: &str = "SmeltInspect";

/// The trait method a top-level `console.log` argument is rendered through.
pub(crate) const CONSOLE_TEXT_METHOD: &str = "smelt_console_text";

/// The largest tuple arity [`CORE`] implements the trait for.
pub(crate) const MAX_TUPLE_ARITY: usize = 12;

/// One field of a generated record struct, as the inspect impl reads it.
pub(crate) struct InspectField {
    /// The JavaScript property key (the SOURCE spelling).
    pub key: String,
    /// The Rust field identifier.
    pub rust_name: String,
    /// The field is an optional property of an object SHAPE (an interface or
    /// type literal): `None` means the property is absent, so it is skipped
    /// instead of printed as `undefined`.
    pub skip_when_absent: bool,
    /// How the field's value (the present value, for a skipped-when-absent
    /// one) is drawn, when its Rust type's impl would draw it wrong: a closure
    /// from `FunctionEmitter::console_inspector` (a `T | null` inside it).
    pub inspector: Option<String>,
    /// The field stores its key presence (`crate::presence_storage`): drawn,
    /// `undefined` included, exactly when the record carries the key.
    pub presence: bool,
    /// The field holds a plain value or a getter (`crate::accessor_prelude`): a
    /// getter is drawn as `[Getter]` and not run.
    pub accessor: bool,
    /// The field has a `Cell` of its own (`crate::record_cell`).
    pub own_cell: Option<String>,
}

/// The generics of a generated type's inspect impl.
pub(crate) struct InspectGenerics {
    /// The bounded parameter list its other impls declare (`<T: Clone + ..>`).
    pub impl_generics: String,
    /// The parameters' Rust names, in order.
    pub params: Vec<String>,
    /// Each parameter as the type lists it, with what follows it there
    /// (`crate::emitter::record_absence::listed_param`).
    pub listed: Vec<String>,
}

/// The method a generic type draws itself with, given one inspector per type
/// parameter; its `SmeltInspect` hands it the arguments' own.
const INSPECT_WITH_METHOD: &str = "smelt_inspect_with";

/// Wrap `body`, the statements that draw a value of `rust_name` from `self`,
/// `ctx` and `depth`, in its impls; `rest` is the trait's other methods.
///
/// A generic type's body is an inherent method over the inspectors of its
/// parameters (`FunctionEmitter::console_inspector_in` names them).
fn inspect_impl_text(
    rust_name: &str,
    generics: Option<&InspectGenerics>,
    body: &str,
    rest: &str,
) -> String {
    let Some(generic) = generics else {
        return format!(
            "impl {INSPECT_TRAIT} for {rust_name} {{\n    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {{{body}}}\n{rest}}}\n"
        );
    };
    let InspectGenerics {
        impl_generics,
        params,
        listed,
    } = generic;
    let args = listed.join(", ");
    let bounds = params
        .iter()
        .map(|param| format!("{param}: {INSPECT_TRAIT}"))
        .collect::<Vec<_>>()
        .join(", ");
    let inspectors = params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            format!(
                ", {}: SmeltInspector<'_, {param}>",
                param_inspector_name(index)
            )
        })
        .collect::<Vec<_>>()
        .concat();
    let own = format!(", &{INSPECT_TRAIT}::smelt_inspect").repeat(params.len());
    format!(
        "impl{impl_generics} {rust_name}<{args}> where {bounds} {{\n    fn {INSPECT_WITH_METHOD}(&self, ctx: &mut SmeltInspectContext, depth: usize{inspectors}) -> String {{{body}}}\n}}\n\nimpl{impl_generics} {INSPECT_TRAIT} for {rust_name}<{args}> where {bounds} {{\n    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {{ self.{INSPECT_WITH_METHOD}(ctx, depth{own}) }}\n{rest}}}\n"
    )
}

/// The name, inside a generic type's [`INSPECT_WITH_METHOD`], of the inspector
/// that draws the values of its type parameter at `index`.
pub(crate) fn param_inspector_name(index: usize) -> String {
    format!("smelt_draw_{index}")
}

/// What inspecting a view target needs beyond its own fields (see
/// [`struct_impl_text`]).
pub(crate) struct ViewInspect {
    /// The other records whose cell the handle can hold and that are inspectable
    /// themselves, tried in order: the condition that `self` is one and its handle
    /// (`crate::structural_views::cases::picked`).
    pub records: Vec<(String, String)>,
    /// The record's Rust type name, when the handle may hold a cell this impl
    /// cannot name (`StructuralViews::holds_unnamed_cells`): such an object is
    /// drawn from its erased form.
    pub other_cells: Option<String>,
    /// The test of whether the handle holds a class, which is printed from its erased
    /// form; `None` where no class is seen as the target.
    pub class_test: Option<String>,
    /// The accessor of each inspected field, in the fields' order.
    pub getters: Vec<String>,
}

/// Which object an inspected struct holds.
pub(crate) struct InspectedInstance {
    /// A Rust expression of the class name Node prints before the braces: a
    /// literal, or the name the instance itself carries. The empty string is an
    /// object shape's (Node shows a plain object).
    pub constructor: String,
    /// The Rust expression of its `[Symbol.toStringTag]`, for a class whose
    /// instances answer one.
    pub tag: Option<String>,
    /// How the container an instance of a class extending `Map` or `Set` holds
    /// is drawn.
    pub contents: Option<InspectedContents>,
    /// The subclasses whose cell a base class's handle can hold, each drawn as
    /// itself.
    pub subclasses: Vec<InspectedSubclass>,
    /// The statements by which the instance converts itself under a format
    /// directive (`FunctionEmitter::own_conversion_text`).
    pub conversions: String,
}

/// The container an instance holds ([`InspectedInstance`]).
pub(crate) struct InspectedContents {
    /// The Rust field that holds it.
    pub rust_name: String,
    /// The runtime's drawing of an instance with such contents.
    pub helper: &'static str,
    /// How its key and value, or its member, are drawn.
    pub inspectors: Vec<String>,
}

/// One subclass a base class's handle can hold ([`InspectedInstance`]).
pub(crate) struct InspectedSubclass {
    /// The subclass's Rust type name.
    pub rust_name: String,
    /// Its type arguments.
    pub params: SubclassParams,
}

/// The type arguments of a subclass that a base class's handle can hold.
pub(crate) enum SubclassParams {
    /// The parameters of the base each of its own is, by position.
    OfBase(Vec<usize>),
    /// Types that the program names.
    Given {
        /// Their list, as `<A, B>`.
        args: String,
        /// The function that draws a value of each.
        inspectors: Vec<String>,
    },
}

impl InspectedInstance {
    /// An instance of the class named `constructor`, and of no other.
    pub(crate) fn of(constructor: &str) -> Self {
        Self {
            constructor: format!("{constructor:?}"),
            tag: None,
            contents: None,
            subclasses: Vec::new(),
            conversions: String::new(),
        }
    }

    /// The expression that draws the instance, from its `entries`; `own_id` is
    /// the identity it is found inside itself by.
    fn drawing_text(&self, receiver: &str, own_id: &str) -> String {
        let constructor = &self.constructor;
        let tag = self.tag.as_deref().unwrap_or("JsString::new()");
        if let Some(contents) = &self.contents {
            let inspectors = contents.inspectors.join(", &");
            return format!(
                "{}(&{receiver}.{}, &SmeltInspectedInstance {{ constructor: {constructor}, tag: &{tag}, properties: &entries }}, ctx, depth, {own_id}, &{inspectors})",
                contents.helper, contents.rust_name
            );
        }
        if self.tag.is_some() {
            return format!(
                "smelt_inspect_object(ctx, depth, {own_id}, &smelt_inspect_prefix({constructor}, \"\", &{tag}), &entries)"
            );
        }
        format!("smelt_inspect_object(ctx, depth, {own_id}, {constructor}, &entries)")
    }

    /// The statements that draw `self` as the subclass's instance it holds.
    fn as_subclass_text(&self, generics: Option<&InspectGenerics>) -> String {
        if self.subclasses.is_empty() {
            return String::new();
        }
        let mut text = "        let smelt_instance_any = self.0.clone().smelt_any();\n".to_owned();
        for InspectedSubclass { rust_name, params } in &self.subclasses {
            let (args, inspectors) = match params {
                SubclassParams::OfBase(positions) => {
                    let names = positions
                        .iter()
                        .filter_map(|index| generics?.listed.get(*index).map(String::as_str))
                        .collect::<Vec<_>>();
                    let args = if names.is_empty() {
                        String::new()
                    } else {
                        format!("<{}>", names.join(", "))
                    };
                    let inspectors = positions.iter().map(|index| param_inspector_name(*index));
                    (args, inspectors.collect::<Vec<_>>())
                }
                SubclassParams::Given { args, inspectors } => (args.clone(), inspectors.clone()),
            };
            let draw = if inspectors.is_empty() {
                format!("{INSPECT_TRAIT}::smelt_inspect(&smelt_instance, ctx, depth)")
            } else {
                format!(
                    "smelt_instance.{INSPECT_WITH_METHOD}(ctx, depth, {})",
                    inspectors.join(", ")
                )
            };
            text.push_str(&format!(
                "        if let Ok(smelt_cell) = ::std::rc::Rc::clone(&smelt_instance_any).downcast::<{record_cell}>() {{ let smelt_instance = {rust_name}(smelt_cell); return {draw}; }}\n", record_cell = crate::record_cell::cell_type(rust_name, &args)));
        }
        text
    }
}

/// The impl of a type that is printed as the untyped value it becomes.
pub(crate) fn erased_impl_text(rust_name: &str) -> String {
    let body = " SmeltInspect::smelt_inspect(&IntoSmeltUnknown::into_smelt_unknown(self.clone()), ctx, depth) ";
    inspect_impl_text(rust_name, None, body, "")
}

/// Render `impl SmeltInspect` for one generated record struct.
///
/// `instance` says whose class name and fields are drawn. `identity` selects
/// the shared-cell storage (`struct Name(Rc<RefCell<NameInner>>)`), whose
/// fields are read through one borrow of the cell: it is the expression of the
/// object's id, by which an object inside itself is told. A by-value record
/// cannot hold itself and has none. `live` marks a live record
/// (`emitter::live_view`): once one of its views has added or deleted a
/// property, or the object's key order is not the declaration's, the fields
/// no longer describe what Node prints, and the record is inspected through
/// its erased view instead.
///
/// `view` marks a view target (`crate::structural_views`): its handle may
/// hold another record's cell, which is inspected as that record (Node prints
/// the object, not the static type it is seen through), and its own cell's
/// fields are read through its accessors. `generics` is `None` for a record
/// without type parameters ([`inspect_impl_text`]).
#[must_use]
pub(crate) fn struct_impl_text(
    rust_name: &str,
    instance: &InspectedInstance,
    fields: &[InspectField],
    identity: Option<&str>,
    live: Option<&str>,
    json_extras: bool,
    view: Option<&ViewInspect>,
    generics: Option<&InspectGenerics>,
) -> String {
    let receiver = if identity.is_some() {
        "__smelt_inner"
    } else {
        "self"
    };
    let mut text = format!(
        "\n{}{}",
        instance.as_subclass_text(generics),
        instance.conversions
    );
    if let Some(cell) = live {
        text.push_str(&format!("        if smelt_live_is_open(&{cell}) {{ return SmeltInspect::smelt_inspect(&IntoSmeltUnknown::into_smelt_unknown(self.clone()), ctx, depth); }}\n"));
    }
    if let Some(found) = view {
        for (condition, record) in &found.records {
            text.push_str(&format!(
                "        if {condition} {{ return SmeltInspect::smelt_inspect(&{record}, ctx, depth); }}\n"
            ));
        }
        if let Some(is_class) = &found.class_test {
            text.push_str(&format!(
                "        if {is_class} {{ return SmeltInspect::smelt_inspect(&IntoSmeltUnknown::into_smelt_unknown(self.clone()), ctx, depth); }}\n"
            ));
        }
        if let Some(own) = &found.other_cells {
            let params = generics.map_or_else(String::new, |spelled| {
                format!("<{}>", spelled.listed.join(", "))
            });
            text.push_str(&format!(
                "        if self.0.clone().smelt_any().downcast::<{record_cell}>().is_err() {{ return SmeltInspect::smelt_inspect(&IntoSmeltUnknown::into_smelt_unknown(self.clone()), ctx, depth); }}\n", record_cell = crate::record_cell::cell_type(own, &params)));
        }
        for (index, getter) in found.getters.iter().enumerate() {
            text.push_str(&format!("        let smelt_lent_{index} = {getter};\n"));
        }
    }
    let has_guard =
        fields.iter().any(|field| field.own_cell.is_none()) || instance.contents.is_some();
    if identity.is_some() && view.is_none() && has_guard {
        text.push_str("        let __smelt_inner = self.0.borrow();\n");
    }
    // The entries borrow what is drawn, so the value of a `Cell` is bound first.
    for (index, field) in fields.iter().enumerate() {
        if let Some(own) = &field.own_cell {
            text.push_str(&format!(
                "        let smelt_copied_{index} = self.0.{own}.get();\n"
            ));
        }
    }
    // Where a field is read: the record's own, or lent by the view.
    let place_of = |index: usize, field: &InspectField| {
        if field.own_cell.is_some() {
            format!("smelt_copied_{index}")
        } else if view.is_some() && field.accessor {
            format!("smelt_lent_{index}")
        } else if view.is_some() {
            format!("(*smelt_lent_{index})")
        } else {
            format!("{receiver}.{}", field.rust_name)
        }
    };
    // A field drawn by an inspector is wrapped first, so the entry list can
    // borrow the wrapper for the rest of the call.
    for (index, field) in fields.iter().enumerate() {
        let Some(inspector) = &field.inspector else {
            continue;
        };
        let read = place_of(index, field);
        if field.accessor {
            text.push_str(&format!(
                "        let smelt_field_{index} = SmeltInspectWith {{ value: &{read}, inspect: &|smelt_accessor, smelt_ctx, smelt_depth| smelt_accessor.smelt_inspect_with(smelt_ctx, smelt_depth, &{inspector}) }};\n"
            ));
            continue;
        }
        // A presence field is drawn from its value, an `Option` place.
        let place = if field.presence {
            format!("*{read}.value()")
        } else {
            read.clone()
        };
        text.push_str(&format!(
            "        let smelt_inspect_{index}: SmeltInspector<'_, _> = &{inspector};\n"
        ));
        if field.skip_when_absent {
            text.push_str(&format!(
                "        let smelt_field_{index} = {read}.as_ref().map(|value| SmeltInspectWith {{ value, inspect: smelt_inspect_{index} }});\n"
            ));
        } else {
            text.push_str(&format!(
                "        let smelt_field_{index} = SmeltInspectWith {{ value: &{place}, inspect: smelt_inspect_{index} }};\n"
            ));
        }
    }
    text.push_str("        let mut entries: Vec<(&str, &dyn SmeltInspect)> = Vec::new();\n");
    for (index, field) in fields.iter().enumerate() {
        let key = &field.key;
        let read = place_of(index, field);
        if field.presence {
            let value = if field.inspector.is_some() {
                format!("&smelt_field_{index}")
            } else {
                format!("&*{read}.value()")
            };
            text.push_str(&format!(
                "        if {read}.is_present() {{ entries.push(({key:?}, {value})); }}\n"
            ));
            continue;
        }
        if field.accessor {
            let value = if field.inspector.is_some() {
                format!("&smelt_field_{index}")
            } else {
                format!("&{read}")
            };
            let guard = if field.skip_when_absent {
                format!("if {read}.is_present() ")
            } else {
                String::new()
            };
            let push = format!("entries.push(({key:?}, {value}));");
            text.push_str(&if guard.is_empty() {
                format!("        {push}\n")
            } else {
                format!("        {guard}{{ {push} }}\n")
            });
            continue;
        }
        if field.inspector.is_some() && field.skip_when_absent {
            text.push_str(&format!(
                "        if let Some(value) = &smelt_field_{index} {{ entries.push(({key:?}, value)); }}\n"
            ));
        } else if field.inspector.is_some() {
            text.push_str(&format!(
                "        entries.push(({key:?}, &smelt_field_{index}));\n"
            ));
        } else if field.skip_when_absent {
            text.push_str(&format!(
                "        if let Some(value) = &{read} {{ entries.push(({key:?}, value)); }}\n"
            ));
        } else {
            text.push_str(&format!("        entries.push(({key:?}, &{read}));\n"));
        }
    }
    // A by-value record's undeclared properties (`crate::json_extras`) follow
    // its declared ones.
    if json_extras {
        text.push_str(&format!(
            "        let smelt_extras = {receiver}.{}.inspect_entries();\n        for (smelt_key, smelt_value) in &smelt_extras {{ entries.push((smelt_key.as_str(), *smelt_value)); }}\n",
            crate::json_extras::EXTRAS_FIELD
        ));
    }
    let own_id = identity.map_or_else(|| "None".to_owned(), |id| format!("Some({id})"));
    text.push_str(&format!(
        "        {}\n    ",
        instance.drawing_text(receiver, &own_id)
    ));
    inspect_impl_text(rust_name, generics, &text, "")
}

/// Render `impl SmeltInspect` for one concrete union enum: every
/// method delegates to the member the value holds.
///
/// `inspectors` has one entry per member: the closure that draws it when its
/// Rust type's impl would draw it wrong (`FunctionEmitter::console_inspector`),
/// else `None`. `text_inspectors` is that list without the inspectors of the
/// enum's type parameters, which only `smelt_inspect_with` is handed.
#[must_use]
pub(crate) fn union_impl_text(
    rust_name: &str,
    inspectors: &[Option<String>],
    text_inspectors: &[Option<String>],
    generics: Option<&InspectGenerics>,
) -> String {
    let arms = |inspectors: &[Option<String>], draw: &dyn Fn(&str) -> String, own: &str| {
        inspectors
            .iter()
            .enumerate()
            .map(|(index, member)| match member {
                Some(inspector) => format!("Self::M{index}(value) => {}", draw(inspector)),
                None => format!("Self::M{index}(value) => value.{own}"),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let body = format!(
        " match self {{ {} }} ",
        arms(
            inspectors,
            &|inspector| format!("({inspector})(value, ctx, depth)"),
            "smelt_inspect(ctx, depth)"
        )
    );
    let rest = format!(
        "    fn smelt_inspect_is_number(&self) -> bool {{ match self {{ {} }} }}\n    fn {CONSOLE_TEXT_METHOD}(&self) -> String {{ match self {{ {} }} }}\n",
        arms(
            text_inspectors,
            &|_| "value.smelt_inspect_is_number()".to_owned(),
            "smelt_inspect_is_number()"
        ),
        arms(
            text_inspectors,
            &|inspector| format!(
                "{{ let mut smelt_ctx = SmeltInspectContext::default(); ({inspector})(value, &mut smelt_ctx, 0) }}"
            ),
            &format!("{CONSOLE_TEXT_METHOD}()"),
        ),
    );
    inspect_impl_text(rust_name, generics, &body, &rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smelt_runtime::order::CONSOLE_INSPECT;

    /// Each container impl is gated on its own container: emitted with it, and
    /// absent without it, since the impl names the container's type.
    #[test]
    fn container_impls_follow_their_gates() {
        let with = crate::runtime_prelude::rendered_entries(CONSOLE_INSPECT, &|flag| {
            matches!(flag, "smelt_list" | "prim_set" | "unknown")
        });
        let without = crate::runtime_prelude::rendered_entries(CONSOLE_INSPECT, &|_| false);
        for gated in [
            "SmeltInspect for SmeltList<T>",
            "SmeltInspect for SmeltPrimSet<T>",
            "SmeltInspect for SmeltJsMap<K, V>",
            "SmeltInspect for SmeltUnknown",
        ] {
            assert!(
                with.contains(gated),
                "`{gated}` is missing with its container"
            );
        }
        for gated in ["SmeltList<T>", "SmeltPrimSet<T>", "for SmeltUnknown"] {
            assert!(
                !without.contains(gated),
                "`{gated}` is emitted without its container"
            );
        }
    }

    /// A shape skips an absent optional property; a class prints every field.
    #[test]
    fn struct_impl_distinguishes_absent_shape_properties() {
        let text = struct_impl_text(
            "Point",
            &InspectedInstance::of(""),
            &[
                InspectField {
                    key: "x".to_owned(),
                    rust_name: "x".to_owned(),
                    skip_when_absent: false,
                    inspector: None,
                    presence: false,
                    accessor: false,
                    own_cell: None,
                },
                InspectField {
                    key: "label".to_owned(),
                    rust_name: "label".to_owned(),
                    skip_when_absent: true,
                    inspector: None,
                    presence: false,
                    accessor: false,
                    own_cell: None,
                },
            ],
            None,
            None,
            false,
            None,
            None,
        );
        assert_eq!(
            text,
            "impl SmeltInspect for Point {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
        let mut entries: Vec<(&str, &dyn SmeltInspect)> = Vec::new();
        entries.push((\"x\", &self.x));
        if let Some(value) = &self.label { entries.push((\"label\", value)); }
        smelt_inspect_object(ctx, depth, None, \"\", &entries)
    }
}
"
        );
        let reference = struct_impl_text(
            "Node",
            &InspectedInstance::of("Node"),
            &[InspectField {
                key: "next".to_owned(),
                rust_name: "next".to_owned(),
                skip_when_absent: false,
                inspector: None,
                presence: false,
                accessor: false,
                own_cell: None,
            }],
            Some("cell_id(&self.0)"),
            None,
            false,
            None,
            None,
        );
        assert_eq!(
            reference,
            "impl SmeltInspect for Node {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
        let __smelt_inner = self.0.borrow();
        let mut entries: Vec<(&str, &dyn SmeltInspect)> = Vec::new();
        entries.push((\"next\", &__smelt_inner.next));
        smelt_inspect_object(ctx, depth, Some(cell_id(&self.0)), \"Node\", &entries)
    }
}
"
        );
    }

    /// Exact Rust for a generic record: its body is a method over one inspector
    /// per type parameter, which draws the fields of that type, and its trait
    /// impl hands each parameter's own drawing.
    #[test]
    fn generic_struct_impl_takes_an_inspector_per_parameter() {
        let text = struct_impl_text(
            "Cell",
            &InspectedInstance::of("Cell"),
            &[InspectField {
                key: "held".to_owned(),
                rust_name: "held".to_owned(),
                skip_when_absent: false,
                inspector: Some(param_inspector_name(0)),
                presence: false,
                accessor: false,
                own_cell: None,
            }],
            None,
            None,
            false,
            None,
            Some(&InspectGenerics {
                impl_generics: "<T: Clone>".to_owned(),
                params: vec!["T".to_owned()],
                listed: vec!["T".to_owned()],
            }),
        );
        assert_eq!(
            text,
            "impl<T: Clone> Cell<T> where T: SmeltInspect {
    fn smelt_inspect_with(&self, ctx: &mut SmeltInspectContext, depth: usize, smelt_draw_0: SmeltInspector<'_, T>) -> String {
        let smelt_inspect_0: SmeltInspector<'_, _> = &smelt_draw_0;
        let smelt_field_0 = SmeltInspectWith { value: &self.held, inspect: smelt_inspect_0 };
        let mut entries: Vec<(&str, &dyn SmeltInspect)> = Vec::new();
        entries.push((\"held\", &smelt_field_0));
        smelt_inspect_object(ctx, depth, None, \"Cell\", &entries)
    }
}

impl<T: Clone> SmeltInspect for Cell<T> where T: SmeltInspect {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { self.smelt_inspect_with(ctx, depth, &SmeltInspect::smelt_inspect) }
}
"
        );
    }
}
