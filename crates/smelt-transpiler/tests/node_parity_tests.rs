//! Valid TypeScript whose generated Rust must print what Node prints.
//!
//! Each `fixtures/node-parity/<name>.ts` runs through a full `smelt build` and a
//! compile of the generated crate, and its stdout is compared with the committed
//! `<name>.stdout` and with Node itself. These programs pin a language rule rather
//! than a corpus shape, so they sit outside the example corpus the typedness and
//! `SmeltUnknown` baselines measure: their `unknown` parameters are the dynamic
//! boundary the rule is about.

mod common;
mod node_parity;

use std::fs;

use common::{
    BUILD, CachedCrateCheck, TempProject, TestResult, cargo_run_manifest_with_env, ensure,
    ensure_build_prints, ensure_eq, ensure_node_agrees, ensure_node_agrees_in_zone, ensure_stores,
    ensure_stores_among, generated_fn, smelt_in, some_record_stores, stored_fields,
    verify_generated_crate_stdout, with_generated_binary, workspace_root,
};

/// Build fixture `name` and check its stdout against the golden and Node.
fn verify_node_parity(name: &str) -> TestResult {
    verify_node_parity_with(name, &[])
}

/// [`verify_node_parity`] for a program that imports `modules`, the sibling
/// files of `fixtures/node-parity/<name>/`.
fn verify_node_parity_with(name: &str, modules: &[&str]) -> TestResult {
    verified_program(name, modules).map(drop)
}

/// [`verify_node_parity_with`], returning the generated sources for a check of
/// the emitted types.
fn verified_program(name: &str, modules: &[&str]) -> TestResult<String> {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, modules)?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &expected, name)?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    generated_sources(&project)
}

/// The text of every module generated in `project`.
fn generated_sources(project: &TempProject) -> TestResult<String> {
    Ok(fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n"))
}

/// [`verified_program`] for a rule on which Smelt differs from Node on purpose:
/// `<name>.stdout` holds the generated program's output and `<name>.node.stdout`
/// Node's, so the lines in which they differ are the whole difference.
fn verify_decided_difference(name: &str) -> TestResult {
    decided_difference_program(name).map(drop)
}

/// [`verify_decided_difference`], for the text of the generated program.
fn decided_difference_program(name: &str) -> TestResult<String> {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let node = fs::read_to_string(fixtures.join(format!("{name}.node.stdout")))?;
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &[])?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &node, name)?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    generated_sources(&project)
}

/// Build fixture `name` in the time zones `zones`: one `smelt build`, then for
/// each zone the golden `<name>.<zone>.stdout` (`/` spelled `_`) is checked
/// against Node and against the generated program, both run with `TZ` set to
/// the zone. For programs whose output is local time.
fn verify_node_parity_in_zones(name: &str, modules: &[&str], zones: &[&str]) -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let (files, project) = build_fixture(name, modules)?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    for zone in zones {
        let golden = format!("{name}.{}.stdout", zone.replace('/', "_"));
        let expected = fs::read_to_string(fixtures.join(&golden))?;
        let label = format!("{name} (TZ={zone})");
        ensure_node_agrees_in_zone(&borrowed, "main.ts", &expected, &label, zone)?;
        run_in_zone(&project, &label, zone, &expected)?;
    }
    Ok(())
}

/// A fixture's source files, as `(file name, text)` pairs.
type FixtureFiles = Vec<(String, String)>;

/// The sources of fixture `name` (its `main.ts` and `modules`), built by
/// `smelt build` into a temporary project's `dist`.
fn build_fixture(name: &str, modules: &[&str]) -> TestResult<(FixtureFiles, TempProject)> {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let mut files = vec![(
        "main.ts".to_owned(),
        fs::read_to_string(fixtures.join(format!("{name}.ts")))?,
    )];
    for module in modules {
        files.push((
            (*module).to_owned(),
            fs::read_to_string(fixtures.join(name).join(module))?,
        ));
    }
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    for (file, text) in &files {
        fs::write(root.join("src").join(file), text)?;
    }
    // No import names a file of ambient declarations.
    let ambient = modules
        .iter()
        .filter(|module| module.ends_with(".d.ts"))
        .map(|module| format!(", \"src/{module}\""))
        .collect::<Vec<_>>()
        .concat();
    fs::write(
        root.join("Smelt.toml"),
        format!(
            r#"[project]
name = "node-parity"
version = "0.1.0"

[sources]
entries = ["src/main.ts"{ambient}]

[output]
target = "./dist"
crate-name = "node_parity"
build = false
"#
        ),
    )?;
    smelt_in(root, BUILD)?;
    Ok((files, project))
}

/// Run the program built in `project` with `TZ` set to `zone`, the zone Node
/// ran in, and compare its stdout with `expected`.
fn run_in_zone(project: &TempProject, label: &str, zone: &str, expected: &str) -> TestResult {
    let mismatch_label = format!("{label}: generated Rust stdout");
    verify_generated_crate_stdout(
        &CachedCrateCheck {
            project_root: project.path(),
            profile: "dev",
            comparison_mode: "node-parity-zone",
            env: &[("TZ", zone)],
            unset: &[],
            expected,
            mismatch_label: &mismatch_label,
        },
        |manifest| cargo_run_manifest_with_env(manifest, &[("TZ", zone)], &[]),
    )
}

/// Truthiness of every value kind, nullish fallbacks, non-null forwarding, by-reference
/// list aliasing, method-reference identity and absent keyed reads.
#[test]
fn truthiness_absence_identity() -> TestResult {
    verify_node_parity("truthiness_absence_identity")
}

/// `??` whose fallback is an erased `?.` chain treats a present `undefined` or
/// `null` as absent and keeps a present `0`, so the chain's own last fallback
/// still applies (it was `NaN`).
#[test]
fn erased_nullish_chain() -> TestResult {
    verify_node_parity("erased_nullish_chain")
}

/// A `let`/`const` read in its temporal dead zone throws a catchable
/// `ReferenceError`, through a closure called early or a `switch` case that
/// skipped the declaration; a hoisted function or a recursive arrow that runs
/// after the binding it reads is initialized is unaffected (C8).
#[test]
fn temporal_dead_zone() -> TestResult {
    verify_node_parity("temporal_dead_zone")
}

/// A closure in a loop body or a bare block that reads a `let`/`const`
/// declared later in the same block reads that block's binding: the value of
/// this iteration once declared, a catchable `ReferenceError` when called
/// early, and never an outer binding of the same name.
#[test]
fn block_temporal_dead_zone() -> TestResult {
    verify_node_parity("block_temporal_dead_zone")
}

/// `JSON.parse` of 200 000 nested arrays/objects, and dropping the result, do
/// not overflow the stack: the parse follows nesting on a heap stack and the
/// drop releases nested erased containers from a heap worklist.
#[test]
fn deep_json_values() -> TestResult {
    verify_node_parity("deep_json_values")
}

/// Shapes that contain themselves by value (mutual and self recursion through
/// optional fields, union arms, generic nodes, a by-value generic wrapper, a
/// class with an optional parameter property) compile as reference handles and
/// keep JavaScript's sharing; a cycle through an array stays a value.
#[test]
fn recursive_shapes() -> TestResult {
    verify_node_parity("recursive_shapes")
}

/// Each run of a `let` declaration is its own binding: a `for (let ..)` head
/// per iteration, a body `let` and a `for..of`/`for..in` head per run, in
/// functions, arrows, generators and async bodies; a closure keeps its own
/// iteration's value, including writes made after it was created.
#[test]
fn for_let_per_iteration() -> TestResult {
    verify_node_parity("for_let_per_iteration")
}

/// An object literal's getters and setters are accessor properties: reads run
/// the getter and writes the setter with the object as `this`, and keys,
/// values, entries, spread, destructuring and `console.log` see them as Node
/// does.
#[test]
fn object_literal_accessors() -> TestResult {
    verify_node_parity("object_literal_accessors")
}

/// The `Number.*` predicates answer `false` for every non-Number (an erased
/// string, `null`, a union's string arm, an absent optional) while the global
/// `isNaN`/`isFinite` convert their argument first.
#[test]
fn number_predicates_do_not_coerce() -> TestResult {
    verify_node_parity("number_predicates_do_not_coerce")
}

/// `typeof null` is `"object"`, for the literal and for a `T | null` holding
/// `null`, in the expression and in `typeof` guards; an absent optional stays
/// `"undefined"`.
#[test]
fn typeof_null() -> TestResult {
    verify_node_parity("typeof_null")
}

/// `typeof x === "object"` keeps a union's type-parameter arm, which may be
/// an array or a class instance, in an `if` guard and a `switch` arm.
#[test]
fn typeof_object_generic_arm() -> TestResult {
    verify_node_parity("typeof_object_generic_arm")
}

/// A callback stored as one arm of a union parameter lifts its `T` when
/// another argument pins it; a `T` arm answers `typeof`, `Array.isArray` and a
/// narrowing guard from its run-time value.
#[test]
fn union_callback_arm_lift() -> TestResult {
    verify_node_parity("union_callback_arm_lift")
}

/// A user function runs as written whatever its name: no library helper's
/// spelling is rewritten.
#[test]
fn same_name_user_functions() -> TestResult {
    verify_node_parity("same_name_user_functions")
}

/// `Object.fromEntries` reads any iterable of entries: a map's entries, a map,
/// a generator, a set, a list.
#[test]
fn object_from_entries_iterables() -> TestResult {
    verify_node_parity("object_from_entries_iterables")
}

/// `push(a, b, ...xs)` evaluates every argument before appending any, and a
/// multi-argument push inside a loop pushes that iteration's values.
#[test]
fn multi_argument_push() -> TestResult {
    verify_node_parity("multi_argument_push")
}

/// `ToString` is one rule across templates, `+` and `String(x)`: arrays join
/// (nested and absent elements included), a `toString` of a class or object
/// literal is called, sets, maps and plain objects keep their tags, and `null`
/// and `undefined` are their words; `Number(array)` reads that string.
#[test]
fn to_string_rule() -> TestResult {
    verify_node_parity("to_string_rule")
}

/// `Math.max`/`Math.min` propagate `NaN` from any argument, scalar or spread,
/// and order `-0` below `+0`.
#[test]
fn math_extrema() -> TestResult {
    verify_node_parity("math_extrema")
}

/// `JSON.stringify` applies `toJSON` (a class method, an object literal's, a
/// `Date`'s), getters and a replacer function or key array per property;
/// `JSON.parse` reads deep nesting, `1e400`, `-0` and lone surrogates, and
/// throws `SyntaxError` on non-JSON numbers and trailing commas.
#[test]
fn json_serialize_property() -> TestResult {
    verify_node_parity("json_serialize_property")
}

/// The generator protocol: a finished generator answers `undefined`, leaving a
/// `for...of` early closes it (its `finally` runs), `.next(v)` sends `v` at
/// the type its `yield` result is used at, and an object with a
/// `*[Symbol.iterator]()` is iterated, spread and `Array.from`ed through it.
#[test]
fn generator_protocol() -> TestResult {
    verify_node_parity("generator_protocol")
}

/// An out-of-range number read is `undefined` (falsy, `NaN` in arithmetic,
/// `null` in JSON) and `NaN` is falsy; a `T | null` holding `null` is never
/// `=== undefined` and prints `null`; `localeCompare` uses the root collation;
/// an ISO date-time without an offset is local time; an object-literal
/// method passes a callback on; an optional interface method builds from `{}`.
#[test]
fn absence_collation_dates() -> TestResult {
    verify_node_parity("absence_collation_dates")
}

/// bigint arithmetic, its tag behind `unknown`, 64-bit views and its catchable errors.
#[test]
fn bigint_boundaries() -> TestResult {
    verify_node_parity("bigint_boundaries")
}

/// Destructuring defaults: a default replaces `undefined` only (a present
/// `null`, `0`, `false` or `""` is kept), an `unknown` source keeps its
/// binding `unknown` instead of taking the default's type, and the default is
/// evaluated only when it applies.
#[test]
fn destructuring_defaults() -> TestResult {
    verify_node_parity("destructuring_defaults")
}

/// `console.log` renders lists, records and class instances as `util.inspect` does.
#[test]
fn console_inspect_shapes() -> TestResult {
    verify_node_parity("console_inspect_shapes")
}

/// `console.log` of a nullable string-keyed record (an anonymous object type of
/// one value type) in a program with no erased value prints it as Node does:
/// its inspect impl is gated on the record, not on the erased carrier.
#[test]
fn nullable_record_inspect() -> TestResult {
    verify_node_parity("nullable_record_inspect")
}

/// `o.m?.()` and `f()?.m?.()` through a field that may hold no function run the
/// present function with the object as `this` and are `undefined` (typed
/// `R | undefined`) when the field or the link is absent.
#[test]
fn optional_call_receiver() -> TestResult {
    verify_node_parity("optional_call_receiver")
}

/// `.match`/`.search` on an `any` receiver are resolved by its run-time value:
/// a string answers `String.prototype`, an object its own member, and a value
/// without one throws a catchable `TypeError`; a match array prints with its
/// `index`, `input` and `groups`.
#[test]
fn erased_pattern_methods() -> TestResult {
    verify_node_parity("erased_pattern_methods")
}

/// String methods on concrete and erased receivers, and strings in boolean position.
#[test]
fn string_method_semantics() -> TestResult {
    verify_node_parity("string_method_semantics")
}

/// Replacement callbacks, flags, match values, named groups and `lastIndex`.
#[test]
fn regexp_semantics() -> TestResult {
    verify_node_parity("regexp_semantics")
}

/// Searches with `u` or `v` that start between the halves of a surrogate pair,
/// and back references to one half.
#[test]
fn regexp_start_inside_a_pair() -> TestResult {
    verify_node_parity("regexp_start_inside_a_pair")
}

/// Date parsing, setters and ISO output, and URL host accessors.
#[test]
fn date_semantics() -> TestResult {
    verify_node_parity("date_semantics")
}

/// Captures share one cell, a method call supplies its receiver, a function value
/// is an object, and every call shape honours the callee's argument ABI.
#[test]
fn function_value_semantics() -> TestResult {
    verify_node_parity("function_value_semantics")
}

/// `Function.prototype.name` of typed functions: a declaration's own name, the
/// name `NamedEvaluation` gives an anonymous arrow or function expression (a
/// `const`, a later assignment, a TypeScript `as`), a named function
/// expression's own name, a copied function value, a method read off an
/// instance, and nested local functions.
#[test]
fn function_names() -> TestResult {
    verify_node_parity("function_names")
}

/// A typed function's `name` in a program with no erased runtime is a static
/// string (it used to emit an erased read the runtime scan did not predict).
#[test]
fn function_name_typed_only() -> TestResult {
    verify_node_parity("function_name_typed_only")
}

/// A builtin function read as a value (`const g = parseInt`, `Math.floor`,
/// `String`) reports the property key it is installed under as its `name` and
/// its specified `length` (`parseInt.length` is 2, though the adapter Smelt
/// builds takes one parameter), through copies and the erased namespace path.
#[test]
fn builtin_function_names() -> TestResult {
    verify_node_parity("builtin_function_names")
}

/// A class field initialized to a function (static, instance, and static on a
/// class evaluated per call) holds that function: calls through it run it, and
/// it reports the field key as its `name` and its declared `length`.
#[test]
fn function_valued_class_fields() -> TestResult {
    verify_node_parity("function_valued_class_fields")
}

/// `JSON.stringify`/`JSON.parse`, `Object.is`/`Object.hasOwn`, `Date.now` and
/// `Reflect.ownKeys` read as values are callable through the copy and report
/// Node's `name` and `length`.
#[test]
fn namespace_function_values() -> TestResult {
    verify_node_parity("namespace_function_values")
}

/// A function used at an object type (`const n: Named = hello`, an argument,
/// `unknown` cast back to the record) is the record of its own `name` and
/// `length`, and an optional member it lacks reads `undefined`.
#[test]
fn function_at_object_type() -> TestResult {
    verify_node_parity("function_at_object_type")
}

/// A record built from a function value (`const n: Named = hello`) is that
/// function: `===` and `Object.is` between them, and between two records built
/// from it, agree with Node, through parameters, returns and lists; records
/// built from different (even short-lived) closures stay distinct.
#[test]
fn function_identity_records() -> TestResult {
    verify_node_parity("function_identity_records")
}

/// A function keeps one identity across its representations: erased into
/// `unknown`, read at a typed slot, stored in a list, a `Set` or a `Map`, and
/// found again with `===`, `indexOf`, `includes`, `has` and `get`.
#[test]
fn function_identity() -> TestResult {
    verify_node_parity("function_identity")
}

/// A `catch` runs wherever its `try` sits: a loop, a closure, an `if` arm, a callback.
#[test]
fn throw_and_catch_forms() -> TestResult {
    verify_node_parity("throw_and_catch_forms")
}

/// Callback ABI forms: a callback writing its parameter's field reaches the
/// caller's object, rest callbacks in `forEach`/`map` get the tuple of their
/// arguments, `===` on borrowed callbacks compares identity, a borrowed
/// erased-rest callback forwards to a typed slot, a `switch` with no default
/// returns from an arrow, and a method fits a generic interface field.
#[test]
fn closure_abi_forms() -> TestResult {
    verify_node_parity("closure_abi_forms")
}

/// Async closures, generators and timers behave as Node runs them.
#[test]
fn async_forms() -> TestResult {
    verify_node_parity("async_forms")
}

/// `setTimeout`, `setInterval` and `clearInterval` used as values schedule
/// and cancel like direct calls, every pending timer runs before the program
/// exits, and an interval's callback can cancel the interval it belongs to.
#[test]
fn timer_values() -> TestResult {
    verify_node_parity("timer_values")
}

/// A throw from a generator body reaches the `try` around whatever resumed
/// it (`.next()`, `for...of`, a spread, `Array.from`, a `yield*` in another
/// generator), whatever value is thrown, and the generator is done afterwards.
#[test]
fn generator_throws() -> TestResult {
    verify_node_parity("generator_throws")
}

/// A throw delivers its operand whole through one channel, whatever it is, and
/// a `try` around a call that cannot throw still builds and runs.
#[test]
fn thrown_payload_channel() -> TestResult {
    verify_node_parity("thrown_payload_channel")
}

/// Loops, switch fallthrough, rest packing, parameter defaults and optional
/// callbacks evaluate the way the language defines them.
#[test]
fn frontend_control_flow() -> TestResult {
    verify_node_parity("frontend_control_flow")
}

/// A computed key read from an `any` receiver names the property at run time.
#[test]
fn computed_member_object_keys() -> TestResult {
    verify_node_parity("computed_member_object_keys")
}

/// An escaping closure keeps its body when it captures a callback parameter: a
/// body-local sharing a parameter's name owns its callback, so the capture is
/// judged by the local's identity (radash `series`).
#[test]
fn closure_over_defaulted_callback() -> TestResult {
    verify_node_parity("closure_over_defaulted_callback")
}

/// The expression of an `export default` runs, in source order.
#[test]
fn export_default_effects() -> TestResult {
    verify_node_parity("export_default_effects")
}

/// `Object` and `Symbol` are values `.constructor` compares equal to, a module
/// const aliasing a builtin is callable from any body, and a list callback picked
/// by a conditional is not replaced by one of its arms.
#[test]
fn builtin_constructor_values() -> TestResult {
    verify_node_parity("builtin_constructor_values")
}

/// A self-reaching class or list erases to one cycle, `c ? [] : {}` keeps the array,
/// and a callback selected at run time is the one that runs.
#[test]
fn cyclic_erasure_and_selected_values() -> TestResult {
    verify_node_parity("cyclic_erasure_and_selected_values")
}

/// An erased primitive `Set` keeps the `Set` shape: `instanceof`, `toString`,
/// iteration and `console.log` match Node.
#[test]
fn erased_set_view() -> TestResult {
    verify_node_parity("erased_set_view")
}

/// A nested `async function` without a return annotation still returns a Promise.
#[test]
fn nested_async_declaration_return() -> TestResult {
    verify_node_parity("nested_async_declaration_return")
}

/// A keyed write through an erased view reaches the instance, an implementation
/// whose overloads return an array or an object returns what it built, and
/// `Object.fromEntries` accepts `[k, v]` entries spelled as plain arrays.
#[test]
fn keyed_view_write_and_shape_overloads() -> TestResult {
    verify_node_parity("keyed_view_write_and_shape_overloads")
}

/// A closure in a declaration's initializer reads and writes the binding
/// declared, in a module, a function, a block and each run of a loop.
#[test]
fn own_initializer() -> TestResult {
    verified_program("own_initializer", &[]).map(drop)
}

/// A Proxy answers through its handler's traps on object, function and callable
/// object targets, and `f(x)(...args)` spreads into the returned function.
#[test]
fn proxy_traps() -> TestResult {
    verify_node_parity("proxy_traps")
}

/// `+` on contextually typed parameters concatenates, and symbol keys survive a
/// `keyof` array assertion.
#[test]
fn contextual_add_and_symbol_keys() -> TestResult {
    verify_node_parity("contextual_add_and_symbol_keys")
}

/// A subclass upcast to its generic polymorphic base builds the base handle
/// through a turbofish constructor path.
#[test]
fn polymorphic_generic_upcast() -> TestResult {
    verify_node_parity("polymorphic_generic_upcast")
}

/// A type parameter bounded by an interface keeps its type inside a container
/// argument (`T[]`, `Record<string, T>`, `[T, string]`).
#[test]
fn bounded_generic_containers() -> TestResult {
    verify_node_parity("bounded_generic_containers")
}

/// `Promise.allSettled` entries are the tagged union of the fulfilled and the
/// rejected record, discriminated by `status`.
#[test]
fn all_settled_entries() -> TestResult {
    verify_node_parity("all_settled_entries")
}

/// A method declared in an inline type literal is a member of its struct:
/// `x.get()` calls the value's own function, never a dictionary lookup.
#[test]
fn type_literal_methods() -> TestResult {
    verify_node_parity("type_literal_methods")
}

/// An optional call of an absent callee evaluates none of its arguments.
#[test]
fn optional_call_short_circuit() -> TestResult {
    verify_node_parity("optional_call_short_circuit")
}

/// A `Number.*` predicate passed as a callback takes the callback slot's
/// parameter type and, like the direct call, never coerces it.
#[test]
fn number_predicate_callbacks() -> TestResult {
    verify_node_parity("number_predicate_callbacks")
}

/// A `function` object-literal property value, with or without an explicit
/// `this:` parameter, is a function the property holds: its body runs on each
/// call, never once on the read.
#[test]
fn object_literal_function_values() -> TestResult {
    verify_node_parity("object_literal_function_values")
}

/// A union of present types and a nullish arm is the optional of the present
/// union.
#[test]
fn nullable_unions() -> TestResult {
    verify_node_parity("nullable_unions")
}

/// A `T | null` keeps its `null` inside lists, records, maps, sets and tuples,
/// printed and erased alike.
#[test]
fn nullable_containers() -> TestResult {
    verify_node_parity("nullable_containers")
}

/// Programs that end with an uncaught throw or rejection, with the message
/// Node prints for each (see `uncaught_throw_exits_one_with_its_message`).
/// One uncaught-throw case: its name, its source, and the message on stderr.
type UncaughtCase = (&'static str, &'static str, &'static str);

const UNCAUGHT_PROGRAMS: [UncaughtCase; 7] = [
    (
        "returned out of main",
        "throw new TypeError('top level');\n",
        "TypeError: top level",
    ),
    (
        "through a callback",
        "function boom(n: number): number { throw new RangeError('nope ' + n); }\n[1].map(boom);\n",
        "RangeError: nope 1",
    ),
    (
        "floating rejection",
        "async function fail(): Promise<void> { throw new Error('floating'); }\nfail();\nsetTimeout(() => console.log('never'), 50);\n",
        "Error: floating",
    ),
    (
        "floating erased rejection",
        "const host: any = { async fail(): Promise<void> { throw new Error('erased floating'); } };\nhost.fail();\nsetTimeout(() => console.log('never'), 50);\n",
        "Error: erased floating",
    ),
    (
        "rejection down an unhandled erased chain",
        "const host: any = { async fail(): Promise<void> { throw new Error('down an unhandled chain'); } };\nhost.fail().then(() => 1);\nsetTimeout(() => console.log('never'), 50);\n",
        "Error: down an unhandled chain",
    ),
    (
        "rejection of an async callback in a void slot",
        "const run = (job: (n: number) => void): void => job(1);\nrun(async (n) => { await null; throw new Error(`dropped ${n}`); });\nsetTimeout(() => console.log('never'), 50);\n",
        "Error: dropped 1",
    ),
    (
        "handler attached in a later timer",
        "const host: any = { async fail(): Promise<void> { throw new Error('caught too late'); } };\nconst p = host.fail();\nsetTimeout(() => p.catch(() => console.log('late')), 10);\nsetTimeout(() => console.log('never'), 50);\n",
        "Error: caught too late",
    ),
];

/// An uncaught throw exits as Node does: status 1, with the thrown class and
/// message on stderr. Covers a throw returned out of `main`, one that crosses
/// a callback through the panic route, and a rejection nothing handles by the
/// time the job queue drains: a floating typed or erased promise, the end of an
/// erased chain, and a promise whose handler arrives only in a later timer.
#[test]
fn uncaught_throw_exits_one_with_its_message() -> TestResult {
    let programs = UNCAUGHT_PROGRAMS;
    for (name, source, message) in programs {
        let project = TempProject::new()?;
        let root = project.path();
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("src/main.ts"), source)?;
        fs::write(
            root.join("Smelt.toml"),
            r#"[project]
name = "node-parity"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "node_parity"
build = false
"#,
        )?;
        smelt_in(root, BUILD)?;
        with_generated_binary(root, |binary| {
            let output = std::process::Command::new(binary).output()?;
            ensure_eq(
                &output.status.code(),
                &Some(1_i32),
                format!("{name}: exit status"),
            )?;
            let stderr = String::from_utf8_lossy(&output.stderr);
            ensure(
                stderr.contains(message),
                format!("{name}: stderr was {stderr}"),
            )
        })?;
    }
    Ok(())
}

/// The rest of a Proxy's observable behaviour: `deleteProperty`, a bare read that
/// runs its `get` trap, and enumeration following direct writes to the target.
#[test]
fn proxy_completion() -> TestResult {
    verify_node_parity("proxy_completion")
}

/// A copy keeps its value when a closure writes the source afterwards, whether the
/// copy sits in a function or a closure and however deep the writing closure is.
#[test]
fn copy_before_write() -> TestResult {
    verify_node_parity("copy_before_write")
}

/// An operand keeps the value it had where it was evaluated.
#[test]
fn evaluation_order() -> TestResult {
    verify_node_parity("evaluation_order")
}

/// Rest arguments are packed on every kind of callee.
#[test]
fn rest_arguments() -> TestResult {
    verify_node_parity("rest_arguments")
}

/// Rest arguments are packed by the frontend on every route through a function value.
#[test]
fn rest_value_calls() -> TestResult {
    verify_node_parity("rest_value_calls")
}

/// A list packed for a callee that is all rest goes inside the call, in order.
#[test]
fn rest_call_fusion() -> TestResult {
    verify_node_parity("rest_call_fusion")
}

/// An imported `value is T` narrows where it answers true, and only there.
#[test]
fn imported_type_predicate() -> TestResult {
    verify_node_parity_with("imported_type_predicate", &["predicates.ts"])
}

/// `JSON.stringify` of interfaces from a module imported only for its types,
/// which lowers after the module that serializes them.
#[test]
fn json_type_only_interface() -> TestResult {
    verify_node_parity_with("json_type_only_interface", &["types.ts"])
}

/// A class's prototype is one object with identity: `.constructor` is the
/// class, the chain runs through the base prototype, and `Object.create`,
/// `setPrototypeOf`, `isPrototypeOf` and `instanceof` agree with it
/// (docs/design/class-prototypes.md).
#[test]
fn class_prototypes() -> TestResult {
    verify_node_parity("class_prototypes")
}

/// Methods on the class prototype, shared by instances, clones and
/// `Object.create(C.prototype)` objects; an early `.constructor` is the class;
/// host classes have one chained prototype object each
/// (docs/design/class-prototypes.md, section 7).
#[test]
fn prototype_methods_and_hosts() -> TestResult {
    verify_node_parity("prototype_methods_and_hosts")
}

/// A host constructor read as a value is the one constructor object: callable
/// through `new`, `===` across reads and to `instance.constructor`, and an
/// erased Map or Set built through it answers its methods by name.
#[test]
fn host_constructor_values() -> TestResult {
    verify_node_parity("host_constructor_values")
}

/// A typed Map's or Set's `keys()`/`values()`/`entries()` is a live,
/// single-pass iterator that stringifies as `{}` and is its own iterator.
#[test]
fn collection_iterators() -> TestResult {
    verify_node_parity("collection_iterators")
}

/// A throw from a `map` or `sort` callback reaches the enclosing `try`.
#[test]
fn try_around_raising_callback() -> TestResult {
    verify_node_parity("try_around_raising_callback")
}

/// `+` on erased operands concatenates where the checker says it does.
#[test]
fn heterogeneous_object_constant() -> TestResult {
    verify_node_parity("heterogeneous_object_constant")
}

/// A run-time key reads the methods of a class instance too.
#[test]
fn class_function_field_by_key() -> TestResult {
    verify_node_parity("class_function_field_by_key")
}

/// A class reads its own static fields from its method bodies.
#[test]
fn local_class_static_self_read() -> TestResult {
    verify_node_parity("local_class_static_self_read")
}

/// Calling what a value does not hold throws `TypeError`; reading it does not.
#[test]
fn call_of_what_a_value_lacks() -> TestResult {
    verify_node_parity("call_of_what_a_value_lacks")
}

/// `new value.constructor()` builds the value's kind, and prints as one.
#[test]
fn construct_through_constructor() -> TestResult {
    verify_node_parity("construct_through_constructor")
}

/// A generic called through a namespace import types as a direct call does.
#[test]
fn namespace_generic_call() -> TestResult {
    verify_node_parity_with("namespace_generic_call", &["lib.ts"])
}

/// A field typed `T | boolean` is stored erased at every instantiation.
#[test]
fn generic_union_field() -> TestResult {
    verify_node_parity("generic_union_field")
}

/// `super.method()` runs the base implementation, through every level.
#[test]
fn super_method_call() -> TestResult {
    verify_node_parity("super_method_call")
}

/// A subclass reads and calls its ancestors' statics.
#[test]
fn inherited_statics() -> TestResult {
    verify_node_parity("inherited_statics")
}

/// A class whose base is chosen at run time is specialised per arm.
#[test]
fn conditional_base_class() -> TestResult {
    verify_node_parity("conditional_base_class")
}

/// A type alias another module declares is in scope only where it is imported.
#[test]
fn type_alias_scope() -> TestResult {
    verify_node_parity_with("type_alias_scope", &["helpers.ts"])
}

/// A needle typed by a parameter bounded by `string` is a string.
#[test]
fn string_bound_needle() -> TestResult {
    verify_node_parity("string_bound_needle")
}

/// A receiver's own `startsWith`/`includes` wins over the string methods.
#[test]
fn member_named_like_string_method() -> TestResult {
    verify_node_parity_with("member_named_like_string_method", &["pattern.ts"])
}

/// A parameter does not hide a module constant from other functions.
#[test]
fn parameter_shadows_module_const() -> TestResult {
    verify_node_parity("parameter_shadows_module_const")
}

/// `replace` substitutes `ToString` of the replacer's answer.
#[test]
fn replace_callback_tostring() -> TestResult {
    verify_node_parity("replace_callback_tostring")
}

/// A class satisfies `implements` through its base chain.
#[test]
fn implements_inherited_members() -> TestResult {
    verify_node_parity("implements_inherited_members")
}

/// A container of a type parameter prints through `util.inspect`, never Rust `Debug`.
#[test]
fn console_erased_generic() -> TestResult {
    verify_node_parity("console_erased_generic")
}

/// A value typed exactly `undefined` prints, stringifies, compares and erases
/// as `undefined`, one typed exactly `null` as `null`, at a concrete site and
/// inside a generic body instantiated at either (`()` and `JsNull`).
#[test]
fn bare_undefined_values() -> TestResult {
    verify_node_parity("bare_undefined_values")
}

/// A dictionary or object handed to a generic parameter, lifted or erased, is
/// the caller's object: writes on either side are seen by the other and the
/// two are `===` (a mutated record is never retyped and copied to fit an
/// erased slot).
#[test]
fn record_identity_generic() -> TestResult {
    verify_node_parity("record_identity_generic")
}

/// A string-keyed record handed to a LIFTED generic body that erases its `T`
/// (`stash<T>` pushes it into an `unknown[]`, `assignInto<T>` writes through
/// it) stays one object: the erased handle is a live view of the record, not
/// a copy (`SmeltFromUnknown::smelt_into_shared_unknown`).
#[test]
fn record_identity_erased_generic() -> TestResult {
    let program = verified_program("record_identity_erased_generic", &[])?;
    // Type preservation, on the same source: both bodies stay Rust generics,
    // and the record keeps its declared value type.
    for expected in [
        "fn stash<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(",
        "fn assign_into<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(",
        "(value.clone()).smelt_into_shared_unknown()",
        "SmeltRecord<JsString, bool>",
    ] {
        ensure(
            program.contains(expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// `console.log` follows `util.inspect`: quoting, depth, grouping, line breaks,
/// absent optional properties, class prefixes, tuples and collections.
#[test]
fn console_inspect_layout() -> TestResult {
    verify_node_parity("console_inspect_layout")
}

/// `console.log` breaks a value over lines at the width at which `util.inspect`
/// does, and not one character before.
#[test]
fn console_line_width() -> TestResult {
    verify_node_parity("console_line_width")
}

/// A class stored in a value keeps its identity for `instanceof` and `new`.
#[test]
fn class_values() -> TestResult {
    verify_node_parity("class_values")
}

/// `f(a, (a = 2))`: an assignment as an argument evaluates in place.
#[test]
fn assignment_argument() -> TestResult {
    verify_node_parity("assignment_argument")
}

/// A nested closure writes the enclosing closure's parameter.
#[test]
fn closure_param_written_by_closure() -> TestResult {
    verify_node_parity("closure_param_written_by_closure")
}

/// A `Set` that crosses `unknown` keeps its members and insertion order.
#[test]
fn erased_set_order() -> TestResult {
    verify_node_parity("erased_set_order")
}

/// Same-named classes in different scopes stay different classes.
#[test]
fn block_local_classes() -> TestResult {
    verify_node_parity("block_local_classes")
}

/// A block-local alias redeclared later is the later block's type, and
/// `new Map(..)` takes the map arm of a union contextual type.
#[test]
fn block_local_type_alias_redeclaration() -> TestResult {
    verify_node_parity("block_local_type_alias_redeclaration")
}

/// Source items named like Rust prelude items (`Fn`, `Iterator`, `Clone`,
/// `Default`, `drop`) neither shadow the prelude nor lose their own meaning.
#[test]
fn prelude_named_items() -> TestResult {
    verify_node_parity("prelude_named_items")
}

/// Names that render alike stay distinct: same-named static and instance
/// members, a module body function and the module's own export, a `_` key.
#[test]
fn rendered_name_collisions() -> TestResult {
    verify_node_parity_with("rendered_name_collisions", &["is-even.ts"])
}

/// Enum members auto-increment, string members fold, numeric members map back
/// to their names, and an enum may be declared inside a function.
#[test]
fn enums() -> TestResult {
    verify_node_parity("enums")
}

/// A string key is a property name on whatever the erased receiver holds.
#[test]
fn string_key_on_erased_receiver() -> TestResult {
    verify_node_parity("string_key_on_erased_receiver")
}

/// An interface with a numeric index signature admits a list.
#[test]
fn array_like_interface() -> TestResult {
    verify_node_parity("array_like_interface")
}

/// A method called on an erased value is what the value holds.
#[test]
fn erased_member_calls() -> TestResult {
    verify_node_parity("erased_member_calls")
}

/// A generator's `T` reachable only through a union stays what the definition yields.
#[test]
fn generator_type_through_union() -> TestResult {
    verify_node_parity("generator_type_through_union")
}

/// Array-valued ternary arms join instead of one adopting the other's type.
#[test]
fn conditional_list_arms() -> TestResult {
    verify_node_parity("conditional_list_arms")
}

/// A declared `any` return is not inferred over.
#[test]
fn declared_erased_return() -> TestResult {
    verify_node_parity("declared_erased_return")
}

/// `typeof` of an optional is runtime, and its `case "object"` keeps dynamic members.
#[test]
fn typeof_of_optional() -> TestResult {
    verify_node_parity("typeof_of_optional")
}

/// `DOMException` is an `Error`, `File` a `Blob`, a `TypeError` an `Error`, and a
/// union arm answers for its base classes.
#[test]
fn builtin_prototype_chains() -> TestResult {
    verify_node_parity("builtin_prototype_chains")
}

/// A declared member beats the builtin of that name on every receiver shape.
#[test]
fn declared_members_win() -> TestResult {
    verify_node_parity("declared_members_win")
}

/// A value thrown from a callback keeps its class, not just a message.
#[test]
fn thrown_from_callback() -> TestResult {
    verify_node_parity("thrown_from_callback")
}

/// A closure's omitted argument takes its default, per call and in the callee.
#[test]
fn closure_parameter_defaults() -> TestResult {
    verify_node_parity("closure_parameter_defaults")
}

/// Statement and expression forms in a callback body mean what they mean anywhere.
#[test]
fn callback_bodies() -> TestResult {
    verify_node_parity("callback_bodies")
}

/// `T` is what TypeScript infers across every candidate position of a call.
#[test]
fn generic_call_candidates() -> TestResult {
    verify_node_parity("generic_call_candidates")
}

/// A declared function type is what a call through the binding sees.
#[test]
fn declared_function_types() -> TestResult {
    verify_node_parity("declared_function_types")
}

/// `value` and `done` are ordinary fields except on an iterator result.
#[test]
fn iterator_results_and_fields() -> TestResult {
    verify_node_parity("iterator_results_and_fields")
}

/// An operation after narrowing a union reads the real value.
#[test]
fn narrowed_union_receivers() -> TestResult {
    verify_node_parity("narrowed_union_receivers")
}

/// `_.iterate(..)` answers what `iterate(..)` answers.
#[test]
fn namespace_generic_calls() -> TestResult {
    verify_node_parity_with("namespace_generic_calls", &["lib.ts"])
}

/// A namespace re-exported under a name is the module's namespace in the
/// importer, and a class may name itself from its own members.
#[test]
fn namespace_reexports() -> TestResult {
    verify_node_parity_with(
        "namespace_reexports",
        &["index.ts", "patterns.ts", "symbols.ts"],
    )
}

/// `import * as NS` used as a value is a typed struct of the module's value
/// exports: passed as `typeof NS`, enumerated in sorted order, indexed by a
/// literal-union key.
#[test]
fn namespace_value_struct() -> TestResult {
    verify_node_parity_with("namespace_value_struct", &["shapes.ts", "ops.ts"])
}

/// A store under a computed key calls the setter of the property it names.
#[test]
fn computed_key_setter() -> TestResult {
    verify_node_parity("computed_key_setter")
}

/// An operand, and the object of a spread, are read before a later operand runs code
/// that writes them: a method of a union, a setter, a getter, a conversion.
#[test]
fn operand_before_running_code() -> TestResult {
    verify_node_parity("operand_before_running_code")
}

/// A spread fills a rest parameter element by element through a function value.
#[test]
fn spread_into_rest() -> TestResult {
    verify_node_parity("spread_into_rest")
}

/// An uppercasing replacer is an ordinary callback, for each kind of match.
#[test]
fn regex_replace_uppercase_callback() -> TestResult {
    verify_node_parity("regex_replace_uppercase_callback")
}

/// A push through a dict entry appends in place and inserts a missing key.
#[test]
fn dict_entry_push_in_place() -> TestResult {
    verify_node_parity("dict_entry_push_in_place")
}

/// `parseInt` and `parseFloat` read the longest valid prefix, `parseInt`
/// detects `0x` without a radix, and `xs.map(parseInt)` parses in the index radix.
#[test]
fn parse_number_prefix() -> TestResult {
    verify_node_parity("parse_number_prefix")
}

/// Every string index counts UTF-16 code units: the ones `indexOf`, `search`,
/// a match's `index` and `lastIndex` answer and the ones `slice`, `substring`,
/// `substr`, `charAt`, `s[i]` and `padEnd` take, for non-ASCII and astral text.
#[test]
fn string_utf16_indices() -> TestResult {
    verify_node_parity("string_utf16_indices")
}

/// A list or typed-array element read past the end is `undefined` wherever
/// the reader's type can hold `undefined`, and in range it is the element.
#[test]
fn element_read_misses() -> TestResult {
    verify_node_parity("element_read_misses")
}

/// A generic body reads a missing element as the `undefined` of whatever `T`
/// is instantiated at: the number hole at `number` (as the typed `number[]`
/// read), `undefined` at an optional and behind `unknown`; a hole compares
/// `=== undefined` wherever it is read.
#[test]
fn generic_missing_element() -> TestResult {
    verify_node_parity("generic_missing_element")
}

/// A regexp's absent values: a non-participating group is `undefined`,
/// `indices` exists with the `d` flag, a missing property is `undefined`, and
/// `RegExpMatchArray`/`RegExpExecArray` annotations name the match value.
#[test]
fn regexp_absent_values() -> TestResult {
    verify_node_parity("regexp_absent_values")
}

/// Environment variable names are case-sensitive: only `TZ` is the zone.
#[test]
fn env_names_case_sensitive() -> TestResult {
    verify_node_parity("env_names_case_sensitive")
}

/// A class the program declares under a host constructor's name is that class,
/// for `new` and for `instanceof`.
#[test]
fn declared_class_shadows_host() -> TestResult {
    verify_node_parity("declared_class_shadows_host")
}

/// `Reflect.has(target, key)` answers like `key in target`.
#[test]
fn reflect_has_is_in() -> TestResult {
    verify_node_parity("reflect_has_is_in")
}

/// An object literal's getter runs on every read, at its point of evaluation,
/// whatever spells its key.
#[test]
fn object_literal_getters() -> TestResult {
    verify_node_parity("object_literal_getters")
}

/// `String` of an erased array joins its elements.
#[test]
fn erased_string_joins_arrays() -> TestResult {
    verify_node_parity("erased_string_joins_arrays")
}

/// A field read keeps its value when a later argument writes the field through
/// a computed key or `Object.assign`.
#[test]
fn field_read_before_keyed_write() -> TestResult {
    verify_node_parity("field_read_before_keyed_write")
}

/// `a ?? b!` evaluates the asserted fallback only when it is selected.
#[test]
fn coalesce_asserted_fallback_is_lazy() -> TestResult {
    verify_node_parity("coalesce_asserted_fallback_is_lazy")
}

/// A primitive consequent does not convert a different primitive alternate.
#[test]
fn conditional_primitive_arms() -> TestResult {
    verify_node_parity("conditional_primitive_arms")
}

/// An argument is spread only when the call writes `...arg`.
#[test]
fn spread_is_syntax() -> TestResult {
    verify_node_parity("spread_is_syntax")
}

/// A `throw` inside an `if` in a `try` runs the `catch` before the code after it.
#[test]
fn throw_in_branch_reaches_catch() -> TestResult {
    verify_node_parity("throw_in_branch_reaches_catch")
}

/// The code after a `try` whose `catch` may rethrow runs, a later loop included.
#[test]
fn code_after_nested_try_with_loop() -> TestResult {
    verify_node_parity("code_after_nested_try_with_loop")
}

/// A record is an object: an alias, an array element and a parameter all
/// reach the same object.
#[test]
fn record_aliasing() -> TestResult {
    verify_node_parity("record_aliasing")
}

/// A lone surrogate is a string value of its own (`"\ud83d"`, a cut through a
/// surrogate pair), and strings sort by UTF-16 code unit.
#[test]
fn lone_surrogate_strings() -> TestResult {
    verify_node_parity("lone_surrogate_strings")
}

/// A read of an object's state happens where it is evaluated, ahead of a later
/// argument that changes it: `re.test(s)` moving `lastIndex`, and a method
/// writing its own field.
#[test]
fn sibling_reads_before_a_state_change() -> TestResult {
    verify_node_parity("sibling_reads_before_a_state_change")
}

/// `Object.assign` writes onto its target and returns it, for an interface
/// record, a member of an object and a parameter, across interface heritage.
#[test]
fn object_assign_write_through() -> TestResult {
    verify_node_parity("object_assign_write_through")
}

/// A generic record rebuilt from the erased instantiation a generic function
/// returns converts its callable fields across the type argument, a nested
/// callback included, and a callback handed to a slot meets the slot's
/// declared ABI (ts-pattern's `Match<i>`).
#[test]
fn record_callable_type_arguments() -> TestResult {
    verify_node_parity("record_callable_type_arguments")
}

/// A Date setter on an erased receiver (a `D extends Date` generic) borrows
/// the receiver to read its timestamp and writes the new one into the same
/// object, so the receiver is not moved twice and every alias sees the write.
#[test]
fn date_setter_erased_receiver() -> TestResult {
    verify_node_parity("date_setter_erased_receiver")
}

/// A generic alias over a union with an object arm (`{ value: V; rest: string }
/// | null`) lowers to an optional generic record, a generic helper mapping it
/// stays generic, and `if (!r) return r;` returns the narrowed `null`.
#[test]
fn generic_record_result_alias() -> TestResult {
    verify_node_parity("generic_record_result_alias")?;
    // Type preservation, on the same source: `mapValue` keeps both
    // parameters as Rust generics, and each call passes its arrow at the
    // instantiated type (`(n) => n * 2` takes `&f64`), not through an erased
    // adapter. The arrow's parameter type is TypeScript's instantiated one
    // (`callbacks::body_lowering::names_type_param_out_of_scope`); with the
    // callee's bare `A` the call bound `A` to `SmeltUnknown` (E0631).
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("generic_record_result_alias.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"generic-record\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let mut source = String::new();
    for entry in fs::read_dir(root.join("dist/src"))? {
        source.push_str(&fs::read_to_string(entry?.path())?);
    }
    let map_value = source
        .lines()
        .find(|line| line.contains("fn map_value<"))
        .ok_or("map_value did not keep its generics")?;
    ensure(
        !map_value.contains("SmeltUnknown>") && !map_value.contains(": SmeltUnknown"),
        map_value.to_owned(),
    )?;
    for call in source
        .lines()
        .filter(|line| line.contains("map_value(") && !line.contains("fn map_value"))
    {
        ensure(
            !call.contains("&SmeltUnknown"),
            format!("erased callback adapter: {call}"),
        )?;
    }
    Ok(())
}

/// An integer-valued expression fills a union's `number` arm, and
/// `String.prototype.match` with an absent pattern matches the empty pattern.
#[test]
fn number_union_and_optional_pattern() -> TestResult {
    verify_node_parity("number_union_and_optional_pattern")
}

/// A narrowing proved inside one class member (a method, a constructor) does
/// not leak into a sibling member's same-named local, so that member's own
/// null test survives instead of folding to `true` and unwrapping `None`.
#[test]
fn member_narrowing_scope() -> TestResult {
    verify_node_parity("member_narrowing_scope")
}

/// `String(x)` on a value of a real Rust generic `T`, and a concrete Date
/// erased by a callee: the erased view reads and writes the same date.
#[test]
fn generic_string_and_shared_date() -> TestResult {
    verify_node_parity("generic_string_and_shared_date")
}

/// ts-pattern's library shapes: a 3-tuple record field recovered from an
/// erased value, a generic union with a generic class arm, a closure nested in
/// a closure over a multiply-assigned local, and `new` of a later-declared
/// class whose parameter only a `never` argument instantiates.
#[test]
fn ts_pattern_lib_shapes() -> TestResult {
    verify_node_parity("ts_pattern_lib_shapes")
}

/// ts-pattern's test-suite shapes: erased values typed by the checker at their
/// bindings, `new Set(..)` built at its parameter's type, a record keyed by a
/// block-local symbol, a member-less abstract class as its subclasses' union,
/// and classes that hold their own class.
#[test]
fn ts_pattern_test_shapes() -> TestResult {
    verify_node_parity("ts_pattern_test_shapes")?;
    // Type preservation for the symbol-keyed record: it is a property-key
    // record of property-key records of strings, as the literal is, not an
    // erased record (`SmeltRecord<JsString, SmeltUnknown>`).
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("ts_pattern_test_shapes.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"ts-pattern-shapes\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let mut source = String::new();
    for entry in fs::read_dir(root.join("dist/src"))? {
        source.push_str(&fs::read_to_string(entry?.path())?);
    }
    ensure(
        source.contains("closure_arg_0: SmeltPropKeyRecord<SmeltPropKeyRecord<JsString>>"),
        "the symbol-keyed record lost its value types",
    )
}

/// A class value carries its static methods, so a computed-key call finds
/// them, and a block-local class used as a value constructs that class, not
/// another class of the same name.
#[test]
fn class_value_statics() -> TestResult {
    verify_node_parity("class_value_statics")
}

/// A lone surrogate survives in a template literal part and an object key, and
/// `isWellFormed`/`toWellFormed` read a string's UTF-16 code units.
#[test]
fn well_formed_strings_and_lone_keys() -> TestResult {
    verify_node_parity("well_formed_strings_and_lone_keys")
}

/// At the host edges a lone surrogate is what JavaScript makes of it:
/// `JSON.stringify` writes its escape, `JSON.parse` reads it back, the URI
/// encoders throw a `URIError`, and `TextEncoder` writes U+FFFD.
#[test]
fn lone_surrogates_at_host_edges() -> TestResult {
    verify_node_parity("lone_surrogates_at_host_edges")
}

/// A class instance erased with `as any` and read back as an interface keeps
/// its methods that take a callback or a rest parameter.
#[test]
fn erased_instance_callback_methods() -> TestResult {
    verify_node_parity("erased_instance_callback_methods")
}

/// A computed string-literal key is the string's value: escapes decoded and a
/// lone surrogate kept, not the source text between the quotes.
#[test]
fn computed_string_literal_keys() -> TestResult {
    verify_node_parity("computed_string_literal_keys")
}

/// A static string key holding a lone surrogate stays exact wherever it is a
/// runtime key, and two different halves stay two different keys.
#[test]
fn lone_surrogate_static_keys() -> TestResult {
    verify_node_parity("lone_surrogate_static_keys")
}

/// `==`/`!=` are JavaScript's loose equality: nullish, numeric-string,
/// boolean, bigint and object-identity cases.
#[test]
fn loose_equality() -> TestResult {
    verify_node_parity("loose_equality")
}

/// `Pick`, `Omit`, `Partial` and `Required` whose keys the annotation fixes
/// enumerate exactly the properties the utility leaves.
#[test]
fn utility_record_subsets_literal() -> TestResult {
    verify_node_parity("utility_record_subsets_literal")
}

/// A generic `K extends keyof T` is fixed per call, and each call's result
/// enumerates exactly the keys it asked for.
#[test]
fn utility_record_subsets_generic() -> TestResult {
    verify_node_parity("utility_record_subsets_generic")
}

/// Loops inside closure bodies are structured, never a run-time abort: a
/// do/while back edge on the false arm, an inner loop left into the outer one, a
/// `try` around a throwing call in one arm of a rejoining branch, `while (true)`
/// left by `break` and `return`, and a loop headed by a call.
#[test]
fn closure_control_flow() -> TestResult {
    verify_node_parity("closure_control_flow")
}

/// Program locals spelled like the emitter's template temporaries (`value`,
/// `item`, `key`, `index`, `acc`, `smelt_needle`, a generator parameter `co`)
/// keep their own values inside the code those templates splice.
#[test]
fn template_hygiene() -> TestResult {
    verify_node_parity("template_hygiene")
}

/// An erased object projected into an interface reads each property by its
/// source spelling (`isHTML`, `URL`, `snake_case`, `camelCase`), never by a
/// name rebuilt from the Rust field.
#[test]
fn record_source_keys() -> TestResult {
    verify_node_parity("record_source_keys")
}

/// Loosely binding operands spliced into postfix and operator positions keep
/// their meaning: `"" + -n`, `(-n).toFixed(1)`, `s + -1`.
#[test]
fn splice_precedence() -> TestResult {
    verify_node_parity("splice_precedence")
}

/// Labelled statements: `continue outer` and `break search` across nested
/// loops, a labelled block left by `break`, a `break outer` that runs the
/// `finally` it crosses, labels inside a closure body, and a labelled
/// `do`/`while` at module level.
#[test]
fn labeled_statements() -> TestResult {
    verify_node_parity("labeled_statements")
}

/// A loop whose condition is a call or `await`: the loop header ends in a
/// terminator rather than a statement, so the edge back to the decision is not
/// a `Goto`. Bodies with ternaries, joins, `break`/`continue` and `try`; `for`
/// and `do`/`while`; the same loops nested in an outer loop, an `if` and a
/// closure. Call counts pin that nothing in the body runs twice.
#[test]
fn loop_call_condition() -> TestResult {
    verify_node_parity("loop_call_condition")
}

/// `new Set(set)`, `new Map(map)`, `new Map(pairs)` and
/// `new Map(Object.entries(o))` build NEW collections in iteration order: a
/// later write to either side leaves the other unchanged, a repeated key keeps
/// its first position and its last value, and an erased iterable of pairs is
/// read entry by entry.
#[test]
fn collection_copies() -> TestResult {
    verify_node_parity("collection_copies")
}

/// `RegExp(pattern, flags)` called without `new` constructs the same regular
/// expression `new RegExp(pattern, flags)` does, for a literal or a computed
/// pattern.
#[test]
fn regexp_call_form() -> TestResult {
    verify_node_parity("regexp_call_form")
}

/// An erased value converted to a declared record keeps its present fields,
/// leaves optional ones absent, tolerates a guarded `null`, and does not treat
/// a member an instance's view omits as missing.
#[test]
fn erased_record_conversion() -> TestResult {
    verify_node_parity("erased_record_conversion")
}

/// `??` on an optional chain over an erased receiver tests the value read.
#[test]
fn erased_optional_coalesce() -> TestResult {
    verify_node_parity("erased_optional_coalesce")
}

/// A record parameter the body tests for presence accepts an absent value.
#[test]
fn presence_tested_parameters() -> TestResult {
    verify_node_parity("presence_tested_parameters")
}

/// A thrown value reaches its catch whole, through every channel.
#[test]
fn thrown_payload() -> TestResult {
    verify_node_parity("thrown_payload")
}

/// `typeof` of a statically undefined value is `"undefined"`, not `"object"`.
#[test]
fn typeof_undefined() -> TestResult {
    verify_node_parity("typeof_undefined")
}

/// `<=` and `>=` hold at equality for numbers, strings, bigints, dates and erased values.
#[test]
fn ordering_boundaries() -> TestResult {
    verify_node_parity("ordering_boundaries")
}

/// `indexOf` and friends on an erased receiver start at the first element.
#[test]
fn erased_array_search() -> TestResult {
    verify_node_parity("erased_array_search")
}

/// A nested function reads before its declaration; computed member keys name fields.
#[test]
fn forward_references_and_computed_keys() -> TestResult {
    verify_node_parity("forward_references_and_computed_keys")
}

/// Index signatures, erased projection, statics, typed arrays and inheritance behave like TypeScript.
#[test]
fn classes_behaviour() -> TestResult {
    verify_node_parity("classes_behaviour")
}

/// Generic classes, functions and callbacks behave like TypeScript on every lift and demotion path.
#[test]
fn generics_behaviour() -> TestResult {
    verify_node_parity("generics_behaviour")
}

/// `Array.prototype.pop` on an empty array answers `undefined` for every element shape.
#[test]
fn list_pop_empty() -> TestResult {
    verify_node_parity("list_pop_empty")
}

/// Loop shapes, JSON, host values and global numeric helpers behave like Node.
#[test]
fn json_loops_and_globals() -> TestResult {
    verify_node_parity("json_loops_and_globals")
}

/// Callbacks, optional parameters and the builtin calls reached from them behave like TypeScript.
#[test]
fn callback_options_behaviour() -> TestResult {
    verify_node_parity("callback_options_behaviour")
}

/// Closures as values capture their bindings and adapt between call shapes like TypeScript.
#[test]
fn closure_values_behaviour() -> TestResult {
    verify_node_parity("closure_values_behaviour")
}

/// Promises, erased calls and the object runtime they reach behave like TypeScript.
#[test]
fn promise_calls_behaviour() -> TestResult {
    verify_node_parity("promise_calls_behaviour")
}

/// Array methods: every callback spelling, search bounds, slices, in-place mutators and copies.
#[test]
fn collection_array_methods() -> TestResult {
    verify_node_parity("collection_array_methods")
}

/// Record and object key order, reads, writes, rest copies, and interface literals.
#[test]
fn collection_objects_records() -> TestResult {
    verify_node_parity("collection_objects_records")
}

/// Map and Set methods, projections, optional receivers, erasure and reference identity.
#[test]
fn collection_maps_sets() -> TestResult {
    verify_node_parity("collection_maps_sets")
}

/// Typed-array codecs, view/storage construction, own keys and tags; the `arguments` object.
#[test]
fn collection_typed_arrays() -> TestResult {
    verify_node_parity("collection_typed_arrays")
}

/// An integer view stores the value modulo two to its width and 0 for the
/// infinities (ECMA-262 `ToInt8` .. `ToUint32`), whichever way the element is
/// written and whether the view is typed or erased; `value as i64` saturated,
/// so `Infinity` and `2 ** 64` stored -1. Twenty thousand sampled doubles
/// compare the 32-bit views with `| 0` and `>>> 0`.
#[test]
fn typed_array_conversions() -> TestResult {
    verify_node_parity("typed_array_conversions")
}

/// A number halfway between its two shortest texts prints the even one
/// (ECMA-262 `Number::toString`); Rust's own formatting takes the larger, so
/// `562949953421312.25` printed `.3`. Through `String`, a template, an erased
/// value, `console.log`, `JSON.stringify` and `toExponential`.
#[test]
fn number_text_ties() -> TestResult {
    verify_node_parity("number_text_ties")
}

/// Callable objects, overload slots, rest adapters, tuples at erased boundaries.
#[test]
fn collection_callable_objects() -> TestResult {
    verify_node_parity("collection_callable_objects")
}

/// Option bags, module slots, IIFE typing, generators, optional sort, statics and boxed primitives run as Node runs them.
#[test]
fn emission_rules_behaviour() -> TestResult {
    verify_node_parity("emission_rules_behaviour")
}

/// A method whose callback parameter is optional (a default, or `?`) is
/// callable through an erased instance: an absent argument takes the
/// default, a given callback is called.
#[test]
fn erased_optional_callback_method() -> TestResult {
    verify_node_parity("erased_optional_callback_method")
}

/// `Object.assign` onto a value of a type parameter writes into that object
/// and returns it, keeping its own symbol-keyed method and gaining the
/// sources' members.
#[test]
fn object_assign_erased_target() -> TestResult {
    verify_node_parity("object_assign_erased_target")
}

/// A parameter the call passes no argument for is `undefined`, never `null`,
/// through a function, a constructor, a static method and a tuple rest element.
#[test]
fn missing_argument_undefined() -> TestResult {
    verify_node_parity("missing_argument_undefined")
}

/// `args.length` of a rest tuple with optional elements counts the arguments
/// given, through erased and typed optional elements.
#[test]
fn optional_tuple_rest_length() -> TestResult {
    verify_node_parity("optional_tuple_rest_length")
}

/// An erased error enumerates the own keys Node does: never `message`,
/// `stack` or `cause`, and `name` only when a constructor assigned it.
#[test]
fn erased_error_own_keys() -> TestResult {
    verify_node_parity("erased_error_own_keys")
}

/// `new Map([..])`/`new Set([..])` passed to an `unknown` or generic parameter
/// are built from their entries, and a generic `size` read counts them.
#[test]
fn new_map_into_erased_slot() -> TestResult {
    verify_node_parity("new_map_into_erased_slot")
}

/// A method returning an anonymous object type of functions erases with its
/// function values: an erased matcher is still callable.
#[test]
fn erased_record_of_functions() -> TestResult {
    verify_node_parity("erased_record_of_functions")
}

/// `new (date.constructor)(value)` builds a date from a time value, another
/// date or an ISO string, as `new Date(value)` does (date-fns' `constructFrom`).
#[test]
fn construct_like_date() -> TestResult {
    verify_node_parity("construct_like_date")
}

/// Inheritance, reference classes, throwing getters, reassigned methods and dynamic host constructor reads run as Node runs them.
#[test]
fn class_inheritance_behaviour() -> TestResult {
    verify_node_parity("class_inheritance_behaviour")
}

/// `const view = erased as T` keeps the erased value: a type guard that asserts
/// and then probes a symbol-keyed member answers for arrays, strings, numbers,
/// `null`, booleans and plain objects; a truthiness test and a bracket read
/// probe the value; a dot read and a read of the view as a value use a `T`.
#[test]
fn assertion_view_probes() -> TestResult {
    verify_node_parity("assertion_view_probes")
}

/// A `value is Object` guard leaves an erased value erased, as tsc does, so
/// `Array.isArray` still answers for it, while a union still narrows; in a
/// condition, the right operand of `&&` is tested for truthiness.
#[test]
fn object_guard_and_condition() -> TestResult {
    verify_node_parity("object_guard_and_condition")
}

/// `Object.assign` copies own enumerable symbol-keyed properties too: a
/// symbol flag, and `Symbol.iterator`, which makes the target iterable.
#[test]
fn assign_symbol_keys() -> TestResult {
    verify_node_parity("assign_symbol_keys")
}

/// `new Set(xs)` and `new Map(xs)` with an absent optional iterable build an
/// empty collection at the present type, as JavaScript's constructors do.
#[test]
fn absent_iterable_constructors() -> TestResult {
    verify_node_parity("absent_iterable_constructors")
}

/// `toFixed`, `toPrecision`, `toExponential` and `toString(radix)` round and
/// throw as Node does, typed and through an erased receiver's member read.
#[test]
fn number_format_methods() -> TestResult {
    verify_node_parity("number_format_methods")
}

/// A reducer that can throw folds plain accumulator values, and its throw
/// reaches the enclosing `catch`, with and without an initial value.
#[test]
fn throwing_reduce_callback() -> TestResult {
    verify_node_parity("throwing_reduce_callback")
}

/// An abstract generic parser hierarchy (date-fns' `parse` shape): inherited
/// and overridden members reach the base's `run` through their slots, a
/// mutating setter slot takes its state `&mut`, and a callback the base hands
/// to a generic class at its own `Value` passes without an erased adapter.
#[test]
fn abstract_parser_slots() -> TestResult {
    verify_node_parity("abstract_parser_slots")
}

/// A prototype method read off a number, string or array takes its receiver
/// from the call: detached it throws Node's `TypeError`, while member calls,
/// `.call`, `.apply` and `.bind` supply the receiver; typed and erased
/// receivers read the same unbound function.
#[test]
fn unbound_method_values() -> TestResult {
    verify_node_parity("unbound_method_values")
}

/// A manifest's entries run as a JavaScript program evaluates its module
/// graph: every module body once, a module's imports before it, several
/// entries in the order the manifest lists them. An entry not named
/// `main.ts` (or nested under a source root) is the program too; it once
/// produced an empty `main` that ran nothing.
#[test]
fn entry_modules_run_in_order() -> TestResult {
    let fixtures =
        workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity/entry_modules");
    let read = |path: &str| fs::read_to_string(fixtures.join(path));
    let (shared, app, second, start, both) = (
        read("shared.ts")?,
        read("app.ts")?,
        read("second.ts")?,
        read("app/start.ts")?,
        read("both.ts")?,
    );
    let files = [
        ("shared.ts", shared.as_str()),
        ("app.ts", app.as_str()),
        ("second.ts", second.as_str()),
        ("app/start.ts", start.as_str()),
        ("both.ts", both.as_str()),
    ];
    // (manifest `[sources]`, what Node prints for the same program)
    let cases = [
        (
            "entries = [\"src/app.ts\"]",
            "app.ts",
            "shared body\napp body 1\n",
        ),
        (
            "roots = [\"src\"]\nentries = [\"src/app/start.ts\"]",
            "app/start.ts",
            "shared body\nstart body 1\n",
        ),
        (
            "entries = [\"src/app.ts\", \"src/second.ts\"]",
            "both.ts",
            "shared body\napp body 1\nsecond body 1\n",
        ),
    ];
    for (sources, node_entry, expected) in cases {
        ensure_node_agrees(&files, node_entry, expected, "entry_modules_run_in_order")?;
        let project = TempProject::new()?;
        let root = project.path();
        fs::create_dir_all(root.join("src/app"))?;
        for (file, text) in &files {
            if *file != "both.ts" {
                fs::write(root.join("src").join(file), text)?;
            }
        }
        fs::write(
            root.join("Smelt.toml"),
            format!(
                "[project]\nname = \"entries\"\nversion = \"0.1.0\"\n\n[sources]\n{sources}\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"entries\"\nbuild = false\n"
            ),
        )?;
        ensure_build_prints(
            root,
            expected,
            format!("entries `{sources}`: generated Rust stdout"),
        )?;
    }
    Ok(())
}

/// A module that awaits at top level cannot run when several entries do: the
/// build says so instead of emitting a `main` that skips it.
#[test]
fn awaiting_module_of_several_entries_is_a_build_error() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("src/slow.ts"),
        "await Promise.resolve();\nconsole.log(\"slow body\");\nexport const ready = true;\n",
    )?;
    fs::write(
        root.join("src/app.ts"),
        "import { ready } from \"./slow\";\nconsole.log(\"app body\", ready);\n",
    )?;
    fs::write(root.join("src/other.ts"), "console.log(\"other body\");\n")?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"entries\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/app.ts\", \"src/other.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    let Err(error) = smelt_in(root, BUILD) else {
        return Err("a build whose imported module awaits at top level succeeded".into());
    };
    ensure(
        error
            .to_string()
            .contains("awaits at top level, and the program runs several entries"),
        format!("the build failed for another reason: {error}"),
    )
}

/// A Python entry runs an imported module's body at its first import, before
/// its own code, as `CPython` does (`helper body` then `app body 2`, checked
/// against `python3 app.py`).
#[test]
fn python_entry_runs_imported_module_body() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root)?;
    fs::write(
        root.join("helper.py"),
        "print(\"helper body\")\nVALUE = 2\n",
    )?;
    fs::write(
        root.join("app.py"),
        "import helper\nprint(\"app body\", helper.VALUE)\n",
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"pymods\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"app.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"pymods\"\nbuild = false\n",
    )?;
    ensure_build_prints(
        root,
        "helper body\napp body 2\n",
        "a Python entry's import ran its module body",
    )
}

/// An optional call on an erased receiver short-circuits as `?.` does (a
/// nullish link ends the chain and skips the arguments), and a computed member
/// call reads the member its literal or dynamic key names.
#[test]
fn optional_erased_calls() -> TestResult {
    verify_node_parity("optional_erased_calls")
}

/// A conditional, comma or logical callee is a value, so it is called with
/// `this` undefined (a member read inside it loses its receiver); a
/// parenthesized member keeps its receiver; comma expressions evaluate every
/// operand and yield the last.
#[test]
fn callee_value_calls() -> TestResult {
    verify_node_parity("callee_value_calls")
}

/// `fn.apply(thisArg, list)` on a typed callee: a fixed-arity callee reads its
/// parameters from the list by index (`apply(x, [])` on `() => T` is a
/// zero-argument call), a leading-positional callee splits the list into its
/// positionals and its rest, and the leading operand is the receiver.
#[test]
fn apply_argument_lists() -> TestResult {
    verify_node_parity("apply_argument_lists")
}

/// A generator reached through an erased value is iterable: spread, `for...of`,
/// `Array.from` and destructuring drive its `[Symbol.iterator]`, and a partly
/// consumed generator resumes where it stopped.
#[test]
fn erased_generator_iteration() -> TestResult {
    verify_node_parity("erased_generator_iteration")
}

/// A promise reached through an erased value settles and runs its
/// continuations, and an async method of an `any` object literal returns a
/// promise rather than its bare value.
#[test]
fn erased_async_calls() -> TestResult {
    verify_node_parity("erased_async_calls")
}

/// Every call supplies its callee's `this`: a member call, `.call`/`.apply`/
/// `.bind` supply a receiver and a plain call supplies `undefined`, typed or
/// erased; an arrow sees its enclosing plain function's `this`; a callable
/// object forwarding its receiver (es-toolkit's `throttle`) keeps it.
#[test]
fn receiver_frames() -> TestResult {
    verify_node_parity("receiver_frames")
}

/// A rejection handled before the job queue drains is not reported: a handler
/// attached later in the same turn, inside a microtask, by awaiting, or on a
/// derived promise down the chain, for erased and typed promises alike. The
/// unhandled counterparts exit 1 in `uncaught_throw_exits_one_with_its_message`.
#[test]
fn handled_rejections() -> TestResult {
    verify_node_parity("handled_rejections")
}

/// A continuation released by a timer runs before the clock reaches the next
/// timer, inside a `Promise.race` too: work due at 900 ms beats a 1000 ms
/// timeout, typed or through an erased value (hono's timeout middleware).
#[test]
fn race_continuations_before_timers() -> TestResult {
    verify_node_parity("race_continuations_before_timers")
}

/// A function declared to return `Promise<T>` that returns an erased value hands
/// out the promise that value holds, arrow, `async` or declared, and its
/// rejection.
#[test]
fn erased_promise_returns() -> TestResult {
    verify_node_parity("erased_promise_returns")
}

/// Typed and erased promise reactions share JavaScript's one FIFO job queue: a
/// reaction on a settled promise is queued when it is registered, one on a
/// pending promise when that promise settles, so typed and erased chains
/// interleave in Node's order.
#[test]
fn microtask_order() -> TestResult {
    verify_node_parity("microtask_order")
}

/// A generic class's or interface's callback-typed field keeps the ABI its
/// declaration gives it at every instantiation (`(value: T) => T` takes `T`
/// by reference), called directly or through a receiver bind.
#[test]
fn generic_callback_fields() -> TestResult {
    verify_node_parity("generic_callback_fields")
}

/// `Promise.race` settles at the union of its racers' types and with the racer
/// that settles first, and a promise handed to `race` or `all` can be awaited,
/// raced or collected again afterwards.
#[test]
fn promise_combinator_operands() -> TestResult {
    verify_node_parity("promise_combinator_operands")
}

/// An exported object of methods read as a value across modules is the one
/// object (not an unmodeled placeholder): indexed by a run-time key, its
/// looked-up member tested for presence, enumerated and compared by identity.
/// Module-level objects and object-valued const items are likewise one
/// allocation per declaration, so a locale stored and compared elsewhere is
/// `===` the imported binding.
#[test]
fn object_namespace_values() -> TestResult {
    verify_node_parity_with("object_namespace_values", &["formatters.ts"])
}

/// A keyed write or delete through an `as any` / `as unknown as Record<..>`
/// view of a declared record lands on the record's own fields.
#[test]
fn asserted_record_key_writes() -> TestResult {
    verify_node_parity("asserted_record_key_writes")
}

/// A fact a branch proves inside a `forEach` callback, `for…of`, `for…in` or
/// C-style loop body holds for that branch of that iteration only.
#[test]
fn loop_narrowing_scopes() -> TestResult {
    verify_node_parity("loop_narrowing_scopes")
}

/// An erased `RegExp` answers `test`/`exec`/`toString` read as members, with a
/// global pattern's `lastIndex` advancing across erased calls.
#[test]
fn erased_regexp_methods() -> TestResult {
    verify_node_parity("erased_regexp_methods")
}

/// A `switch` over an erased or optional-erased discriminant, or with
/// non-literal labels (`case undefined`), runs as a chain of `===` tests.
#[test]
fn switch_equality_chains() -> TestResult {
    verify_node_parity("switch_equality_chains")
}

/// `"key" in record` answers an interface's optional property by presence and
/// compares keys by their JavaScript spelling; a class field is always own.
#[test]
fn optional_field_presence() -> TestResult {
    verify_node_parity("optional_field_presence")
}

/// Only a plain `function` owns a `prototype`; arrows, async functions and
/// methods do not, and a builtin constructor value is a `function`.
#[test]
fn constructor_prototypes() -> TestResult {
    verify_node_parity("constructor_prototypes")
}

/// Date constructor parts and `Date.UTC` carry out-of-range values into the
/// next unit and read a 0..99 year as 19xx.
#[test]
fn date_part_carry() -> TestResult {
    verify_node_parity("date_part_carry")
}

/// A generic class read as a value carries its static methods (named and
/// symbol-keyed), a direct static call on it compiles, and a class value is a
/// `function`, not an `object`.
#[test]
fn generic_class_statics() -> TestResult {
    verify_node_parity("generic_class_statics")
}

/// More module slots than one `thread_local!` block can declare (the macro
/// recurses once per static) still compile and keep their state.
#[test]
fn many_module_globals() -> TestResult {
    verify_node_parity("many_module_globals")
}

/// A record whose elements the program writes with an `any` value holds what
/// was written (`undefined`, scalars, arrays), not the declared element type's
/// conversion of it.
#[test]
fn any_written_slots() -> TestResult {
    verify_node_parity("any_written_slots")
}

/// An interface method with several call signatures is one function taking
/// every overload's arguments: a two-pattern or guarded call reaches it whole.
#[test]
fn overloaded_interface_methods() -> TestResult {
    verify_node_parity("overloaded_interface_methods")
}

/// An erased value recovers into the union arm its shape belongs to: tuples by
/// their elements' kinds, lists by their elements, and same-field object shapes
/// by their literal discriminant.
#[test]
fn union_arm_recovery() -> TestResult {
    verify_node_parity("union_arm_recovery")
}

/// `JSON.stringify` answers every value as ECMA-262 does: `undefined` for a
/// top-level `undefined`, function or symbol; omitted or `null` inside a
/// container; a match result as its array and no match as `null`.
#[test]
fn json_stringify_any_value() -> TestResult {
    verify_node_parity("json_stringify_any_value")
}

/// A callable parameter (a construct-or-call union, a `Map` value) the
/// function stores enters owned: `seen.push(make)` / `map.set(k, cb)`.
#[test]
fn construct_or_call_params() -> TestResult {
    verify_node_parity("construct_or_call_params")
}

/// Erasing a typed promise keeps its future: the erased promise settles, every
/// erasure of one promise is that promise (`===`), and two promises erased
/// from two calls stay two (the erasure used to key a hollow, never-settling
/// promise on the local's stack address).
#[test]
fn erased_promise_identity() -> TestResult {
    verify_node_parity("erased_promise_identity")
}

/// An async function or a generator writing through a collection or class
/// parameter writes the caller's object, while two calls over the same object
/// are pending at once (an `&mut` parameter failed with E0499/E0597).
#[test]
fn async_parameter_writes() -> TestResult {
    verify_node_parity("async_parameter_writes")
}

/// `Promise.allSettled` answers one `{ status, value | reason }` record per
/// input in input order, over an array literal or a list; a rejected input is
/// an entry, never an unhandled rejection.
#[test]
fn promise_all_settled() -> TestResult {
    verify_node_parity("promise_all_settled")
}

/// A type written `T | null` erases its absent value as `null` at dynamic
/// boundaries; `T | undefined` and optional fields stay `undefined`.
#[test]
fn null_absent_optionals() -> TestResult {
    verify_node_parity("null_absent_optionals")
}

/// Parameters of functions in an object literal cast `as any` accept any value.
#[test]
fn as_any_object_params() -> TestResult {
    verify_node_parity("as_any_object_params")
}

/// `await v` of a value that is not a promise suspends for one job turn: the
/// jobs queued before it and the caller's synchronous code run first (it
/// resumed at once).
#[test]
fn await_non_promise_suspends() -> TestResult {
    verify_node_parity("await_non_promise_suspends")
}

/// An async call runs its body to the first `await` at the call, bound to a
/// local, awaited later or floating; the rest runs as jobs in Node's order
/// (a free async function's body used to wait until something awaited it).
#[test]
fn async_calls_run_eagerly() -> TestResult {
    verify_node_parity("async_calls_run_eagerly")
}

/// A `.then` chain of any length, a job that queues the next job, and deep
/// async recursion all finish before the first timer (the job queue used to
/// stop after 64 passes and let the timer overtake it).
#[test]
fn long_promise_chains() -> TestResult {
    verify_node_parity("long_promise_chains")
}

/// A self-recursive async local function stays alive while a call of it is
/// pending: hono's `compose` calls `dispatch(i + 1)` from a later job, after
/// the frame that defined `dispatch` returned (its `Weak` self-reference was
/// dead by then).
#[test]
fn self_recursive_async_local() -> TestResult {
    verify_node_parity("self_recursive_async_local")
}

/// A closure that is not `async` and returns a promise returns that same
/// promise (`===` holds, no extra job turn), function items used as values
/// forward their promise, and an `async` closure makes a new one.
#[test]
fn promise_forwarding_closures() -> TestResult {
    verify_node_parity("promise_forwarding_closures")
}

/// A class instance at an interface-typed slot is the same object there:
/// writes both ways, `===`, keys, JSON, inspection and `instanceof`, for a
/// leaf class, subclasses and a polymorphic hierarchy
/// (`docs/design/record-identity.md`, step 1).
#[test]
fn class_instance_views() -> TestResult {
    verify_node_parity("class_instance_views")
}

/// Fields that copy have a `Cell` of their own: the order of reads and writes, a
/// generic field, unions, tuples, cycles and every walk over the record.
#[test]
fn cell_fields() -> TestResult {
    verify_node_parity("cell_fields")
}

/// The same in a class hierarchy, whose `Cell`s every class of the object reaches.
#[test]
fn cell_fields_in_a_hierarchy() -> TestResult {
    verify_node_parity("cell_fields_in_a_hierarchy")
}

/// Members named like the methods of a `Cell` or of an object's storage (`deref`,
/// `borrow`, `swap`, `smelt_cells`), and classes named like the storage of another.
#[test]
fn cell_fields_named_like_storage() -> TestResult {
    verify_node_parity("cell_fields_named_like_storage")
}

/// The object a write goes to is chosen before its value is computed, and the fields of a
/// literal are computed in the order written, whichever of them have a `Cell`.
#[test]
fn cell_fields_order() -> TestResult {
    verify_node_parity("cell_fields_order")
}

/// A function with properties, also as the copy that a call with a `this` is made on.
#[test]
fn cell_fields_of_callables() -> TestResult {
    verify_node_parity("cell_fields_of_callables")
}

/// A record marked `@columns` that is a shared object keeps its rows and its `Cell`s, and
/// an object with `Cell`s holds a list that is stored as columns.
#[test]
fn cell_fields_beside_columns() -> TestResult {
    verify_node_parity("cell_fields_beside_columns")
}

/// The same written through a wider type of the object, which may leave a value of
/// another type there: a wider instance of a generic class, a union, an interface and
/// a base class. Every read that takes any value finds it, also where the field is not
/// generic, and one written at the field's own type replaces it.
#[test]
fn cell_fields_written_wider() -> TestResult {
    verify_node_parity("cell_fields_written_wider")
}

/// A typed list at an `unknown[]` slot is the same array there: index
/// stores, `push`, `splice` and `length` through either handle are read
/// through the other, and identity holds (`docs/design/record-identity.md`,
/// step 2).
#[test]
fn unknown_list_views() -> TestResult {
    verify_node_parity("unknown_list_views")
}

/// A typed function adapted to another function type is the same function
/// (`===`, `prototype`); `"prototype" in f` answers from the function value;
/// and an erased class instance prints as `P { x: 1 }`
/// (`docs/design/record-identity.md`).
#[test]
fn function_identity_and_inspection() -> TestResult {
    verify_node_parity("function_identity_and_inspection")
}

/// `for...of` over a tuple, heterogeneous or not, visits each element in order
/// as the union of the element types: the loop variable narrows by `typeof`,
/// each iteration reads the tuple's current element (a write to a later one is
/// seen), `break`/`continue`/labels hold, a closure captures its iteration's
/// value, and same-typed pairs destructure. A runtime-indexed tuple read was
/// rejected by codegen before.
#[test]
fn tuple_for_of() -> TestResult {
    verify_node_parity("tuple_for_of")
}

/// A generic function returning a union over its own type parameter keeps
/// the arm it returns (`pick(true, 5, "s")` is the number 5) and each call
/// converts the generic enum at its own instantiation
/// (`docs/design/record-identity.md`, generic unions).
#[test]
fn generic_union_returns() -> TestResult {
    verify_node_parity("generic_union_returns")
}

/// An unannotated `function` expression returns what the checker inferred
/// (`add(2, 3)` is a `number`, `pair(4)` a list), as an unannotated arrow
/// does, and a typed view of a function reports that function's own
/// `length`: `partial(add, 1)` returns a rest-parameter function, so its
/// `length` is 0 although its type is `(b: number) => number`.
#[test]
fn function_expression_inferred_return() -> TestResult {
    verify_node_parity("function_expression_inferred_return")
}

/// A rest-parameter function stored in a fixed-arity function slot receives
/// the slot's arguments as JavaScript binds `...args`: `sum` in a
/// `(a: number) => number` slot gets the list `[a]`, a `() => number` slot
/// an empty list, and a list-typed slot parameter is one element of the
/// rest list rather than spread into it. The slot keeps its typed
/// signature; only `describe(...values: unknown[])` holds erased elements.
#[test]
fn rest_parameter_fixed_slot() -> TestResult {
    verify_node_parity("rest_parameter_fixed_slot")
}

/// `Object.freeze(o)` and `Object.defineProperty(o, symbolKey, d)` answer
/// their target with its own type (they answered `null`); a target that is
/// not a plain name is evaluated once, before the other arguments.
#[test]
fn object_metadata_answers_target() -> TestResult {
    verify_node_parity("object_metadata_answers_target")
}

/// An enum member initialised from earlier members, bare or qualified by the
/// enum, folds through the bitwise operators (`AB = A | B`), as TypeScript's
/// constant enum expressions do; the enum vanished before.
#[test]
fn enum_constant_expressions() -> TestResult {
    verify_node_parity("enum_constant_expressions")
}

/// `Number.isInteger(5.0)` on a float literal compiles (its receiver is
/// called through `f64::`, as the other predicates already were).
#[test]
fn number_predicates_on_literals() -> TestResult {
    verify_node_parity("number_predicates_on_literals")
}

/// An unannotated generator method (`*[Symbol.iterator]() { yield i; }`)
/// returns the generator type the checker infers; its erased return did
/// not compile.
#[test]
fn generator_method_inferred_type() -> TestResult {
    verify_node_parity("generator_method_inferred_type")
}

/// A mutating call on a value read out of a map (`m.get(k)!.push(x)`)
/// changes the stored list; it was an internal MIR error.
#[test]
fn map_read_mutation() -> TestResult {
    verify_node_parity("map_read_mutation")
}

/// `toString()`/`valueOf()` on a record reach `Object.prototype` (the call
/// threw `value is not a function`), and `join` / `ToString` of an array of
/// instances whose class defines `toString` call it (join was refused, a
/// template answered `[object Object]`).
#[test]
fn object_prototype_to_string() -> TestResult {
    verify_node_parity("object_prototype_to_string")
}

/// A class whose `[Symbol.iterator](): Iterator<number>` answers an object
/// literal `{ next, return }` iterates through `for-of`, spread, `Array.from`
/// and destructuring (with and without rest); `return()` runs on `break`, on a
/// `return` and a throw out of the loop, and after a destructuring took what
/// it binds, but not after a `done` step or a throwing `next()`; a computed
/// `done` ends the iteration. It was refused (#552).
#[test]
fn iterator_protocol_object_literal() -> TestResult {
    verify_node_parity("iterator_protocol_object_literal")
}

/// Classes that are their own iterator (`IterableIterator<T>`, `return this`),
/// one generic over `T` with a `return()`, drive every consumer (`Array.from`,
/// `for-of` with `break`, spread, `new Set`, `new Map`, destructuring), user
/// code's own `next()`, an `Iterator<number>` parameter (given a class or a
/// generator) and an `Iterable<number>` one.
#[test]
fn iterator_protocol_iterable_iterator() -> TestResult {
    verify_node_parity("iterator_protocol_iterable_iterator")
}

/// An infinite hand-written iterator is driven lazily: a `for-of` with
/// `break` and a fixed-count destructuring ask only for the steps they use,
/// then close it.
#[test]
fn iterator_protocol_infinite() -> TestResult {
    verify_node_parity("iterator_protocol_infinite")
}

/// A hand-written iterator receives what its consumer sends: `next(v)`,
/// `return(v)` and `throw(e)` reach its own methods through an
/// `Iterator<T, R, N>` value (the first `next(v)` included, a carrier that
/// completed still calls `next()` again), `for...of` and destructuring call
/// `next()` and `return()` with no argument, and `yield*` forwards each
/// (`next(v)`, `throw(e)`, and `return(v)` ending the outer generator with
/// the delegate's value through its `finally`); without `throw` the delegate
/// is closed and a `TypeError` thrown. The protocol used to drop every sent
/// value and `yield*` refused a hand-written iterator.
#[test]
fn iterator_protocol_resume() -> TestResult {
    verify_node_parity("iterator_protocol_resume")
}

/// A class adapted at its annotated `[Symbol.iterator](): IterableIterator<T>`
/// (`return this`) stays that object: `obj[Symbol.iterator]() === obj`, two
/// adapters of one object are `===` and share its state, another instance is
/// not it. The adapter used to be a fresh value, `!==` its object.
#[test]
fn iterator_protocol_identity() -> TestResult {
    verify_node_parity("iterator_protocol_identity")
}

/// An annotated `next(): IteratorResult<T>` (the lib leaves `TReturn` at
/// `any`) keeps the value of its `done: true` steps, typed from the steps the
/// body returns, where Smelt used to read the open `TReturn` as `undefined`
/// and drop it; a body whose completions are all `undefined` stays so.
#[test]
fn iterator_protocol_open_return() -> TestResult {
    verify_node_parity("iterator_protocol_open_return")
}

/// A parameter typed `Iterable<T>` receives the iterable itself, iterated
/// lazily and afresh by each consumer: an infinite generator works with the
/// producer's logs interleaved with the consumer's, iterating twice restarts
/// an array and finds a generator exhausted, and arrays, sets, maps, strings,
/// generators and classes with `[Symbol.iterator]()` pass to every consumer
/// (`for-of`, spread, `Array.from`, `new Set`, destructuring, `yield*`), also
/// returned and passed on. It used to be drained into a list at the call, so
/// an infinite one never returned.
#[test]
fn iterable_parameters() -> TestResult {
    verify_node_parity("iterable_parameters")
}

/// An unannotated method, static method, getter, async method, abstract
/// override or function declaration returns the type TypeScript inferred
/// from its body, as an unannotated function expression already did.
#[test]
fn inferred_method_returns() -> TestResult {
    verify_node_parity("inferred_method_returns")?;
    // Type preservation, on the same source: each method's Rust signature
    // spells the checker's inferred return. Before, every one of them
    // returned `SmeltUnknown` (`missing-annotation`).
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("inferred_method_returns.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"inferred-returns\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let mut source = String::new();
    for entry in fs::read_dir(root.join("dist/src"))? {
        source.push_str(&fs::read_to_string(entry?.path())?);
    }
    for signature in [
        "fn who(&self) -> JsString",
        "fn to_string(&self) -> JsString",
        "fn pair(&self, x: f64) -> SmeltList<f64>",
        "fn maybe(&self, flag: bool) -> Option<JsString>",
        "fn later(&self, x: f64) -> SmeltFuture<f64>",
        "fn bump() -> f64",
        "fn __smelt_get_size(&self) -> f64",
        "fn area(&self) -> f64",
        "fn describe(&self) -> Result<JsString,",
        "fn scaled(xs: &SmeltList<f64>, k: f64) -> SmeltList<f64>",
    ] {
        ensure(
            source.contains(signature),
            format!("missing typed signature `{signature}`"),
        )?;
    }
    Ok(())
}

/// A discriminant comparison (`s.kind === "circle"`, `!==`, `switch` arms,
/// grouped labels, `default`, a failed `in`) narrows a union to the arms
/// whose literal field admits the value, for interface and anonymous arms,
/// string, number and boolean discriminants; an arm whose field is a plain
/// `string` is never ruled out.
#[test]
fn discriminated_union_narrowing() -> TestResult {
    verify_node_parity("discriminated_union_narrowing")?;
    // Type preservation, on the same source: every narrowed read projects
    // the arm (`SmeltUnionN::M0(value) => value` then `.r`) instead of
    // reading the field through the erased value, so the program holds no
    // `SmeltUnknown` at all. Before, `s.r` became
    // `smelt_get_unknown_field(&s.clone().into_smelt_unknown(), "r")`.
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("discriminated_union_narrowing.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"du-narrowing\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let program = fs::read_to_string(root.join("dist/src/source_main.rs"))?;
    for line in program.lines() {
        ensure(
            !line.contains("SmeltUnknown") && !line.contains("smelt_get_unknown_field"),
            format!("erased read in a narrowed branch: {line}"),
        )?;
    }
    // A parameter that is only narrowed to read a field is lent, and the arm is matched
    // through the reference: the union is never copied for it.
    ensure(
        program.contains("fn area(s: &SmeltUnion") && !program.contains("match s.clone()"),
        "`area` copies the union it only reads".to_owned(),
    )?;
    Ok(())
}

/// Loops whose body leaves them other than through their exit, in sequence:
/// `for...of` over generators (a throwing `next()`, `break`, an early `return`)
/// in a function, in a closure and nested in an outer loop, and a `while`
/// (plain, compound or call condition) with code after it in
/// `try`/`catch`/`finally`. Their shared continuation is now
/// emitted once behind a labelled exit block (`loop_exit_join`); every path
/// must still run the same code in the same order, closing each generator.
#[test]
fn sequential_loop_exits() -> TestResult {
    verify_node_parity("sequential_loop_exits")
}

/// Branches whose arms meet again only transitively, in sequence: a `switch`
/// whose cases call (`n` such statements rendered the rest `3^n` times),
/// throw or return; a `try` in a loop body; an `if`/`else` holding a call
/// inside a `try`; an `if` whose arm may throw; in functions, a loop body and
/// a closure. Their shared continuation is emitted once at the branch's
/// post-dominator; every path must still run the same code in the same order.
#[test]
fn sequential_branch_rejoins() -> TestResult {
    verify_node_parity("sequential_branch_rejoins")
}

/// Branches whose arms share a `return`/`throw` before they meet, in sequence:
/// a `switch` inside a `try` whose two calling `case`s throw into one `catch`
/// that returns or rethrows, in a function, a loop body and a closure. Such a
/// branch kept the per-arm emission (`3^n` copies of the rest); the code
/// after it is now emitted once (`shared_exit_join_candidates`), and every
/// path, thrown or not, must still run the same code in the same order.
#[test]
fn shared_exit_rejoins() -> TestResult {
    verify_node_parity("shared_exit_rejoins")
}

/// Unannotated protocol methods take the iterator type the TypeScript checker
/// infers from their result's structure (`checker_types::iterator_shape`): a
/// `[Symbol.iterator]()` answering an object literal `{ next, return }` (whose
/// `return()` runs on `break` and after a destructuring, not after a `done`
/// step), one whose steps complete with `undefined`, a `next()` answering step
/// literals, and `[Symbol.iterator]() { return this; }`. They were refused
/// (an erased record has no step type).
///
/// Type preservation, on the same source: each method's Rust signature is
/// the typed carrier (`SmeltGenerator<f64, f64, ()>`,
/// `SmeltGenerator<Option<JsString>, Option<JsString>, ()>`, `SmeltGeneratorResult<f64, f64>`, the
/// class itself), never an erased value.
#[test]
fn iterator_protocol_inferred() -> TestResult {
    verify_node_parity("iterator_protocol_inferred")?;
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("iterator_protocol_inferred.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"inferred-iterators\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let dist = root.join("dist/src");
    let program = fs::read_dir(&dist)?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    for signature in [
        "fn __smelt_symbol_iterator(&self) -> SmeltGenerator<f64, f64, ()>",
        // The checker widens both steps' `done` to `boolean`, so either may
        // yield or complete: TypeScript's element type is `string | undefined`.
        "fn __smelt_symbol_iterator(&self) -> SmeltGenerator<Option<JsString>, Option<JsString>, ()>",
        "fn next(&self) -> SmeltGeneratorResult<f64, f64>",
        "fn __smelt_symbol_iterator(&self) -> Range",
    ] {
        ensure(
            program.contains(signature),
            format!("missing typed signature `{signature}`"),
        )?;
    }
    Ok(())
}

/// A generic function whose callback parameter is owned (held across an
/// `await`, or stored) keeps its type parameter, and each call adapts its
/// arrow to the slot instantiated there; a lifted caller forwards its own `T`.
#[test]
fn async_generic_callbacks() -> TestResult {
    verify_node_parity("async_generic_callbacks")?;
    // Type preservation, on the same source: each callee stays generic over
    // `T` with its owned slot spelled `Rc<dyn Fn(&T) -> ..>`. Before, an owned
    // callback demoted the whole function: `first_of(xs:
    // SmeltList<SmeltUnknown>, f: Rc<dyn Fn(&SmeltUnknown) -> ..>)`.
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("async_generic_callbacks.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"async-generic-callbacks\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let mut source = String::new();
    for entry in fs::read_dir(root.join("dist/src"))? {
        source.push_str(&fs::read_to_string(entry?.path())?);
    }
    for (name, slot) in [
        (
            "first_of",
            "f: ::std::rc::Rc<dyn Fn(&T) -> SmeltFuture<bool>>",
        ),
        (
            "count_async",
            "f: ::std::rc::Rc<dyn Fn(&T, f64) -> SmeltFuture<bool>>",
        ),
        (
            "any_of",
            "f: ::std::rc::Rc<dyn Fn(&T) -> SmeltFuture<bool>>",
        ),
        ("memoize", "f: ::std::rc::Rc<dyn Fn(&T) -> JsString>"),
    ] {
        let signature = source
            .lines()
            .find(|line| line.contains(&format!("fn {name}<")))
            .ok_or_else(|| format!("`{name}` did not keep its generics"))?;
        ensure(
            signature.contains(slot)
                && ![
                    "<SmeltUnknown",
                    "SmeltUnknown>",
                    "&SmeltUnknown",
                    ": SmeltUnknown",
                ]
                .iter()
                .any(|erased| signature.contains(erased)),
            format!("`{name}` erased its owned callback: {signature}"),
        )?;
    }
    Ok(())
}

/// Transpile node-parity fixture `name` alone and require its generated
/// program module to hold no erased value (`SmeltUnknown`), as the type
/// preservation half of a lowering rule's check.
fn ensure_fixture_program_typed(name: &str) -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join(format!("{name}.ts")),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"typed-fixture\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let program = fs::read_to_string(root.join("dist/src/source_main.rs"))?;
    for line in program.lines() {
        ensure(
            !line.contains("SmeltUnknown") && !line.contains("smelt_get_unknown_field"),
            format!("{name}: erased value in the generated program: {line}"),
        )?;
    }
    Ok(())
}

/// A call through a function value (an array element, a typed local, an
/// object or class field, a record entry, a map read, a call result, a tuple
/// element) may omit trailing optional or defaulted parameters, which read
/// `undefined` or take their default.
#[test]
fn optional_parameter_value_calls() -> TestResult {
    verify_node_parity("optional_parameter_value_calls")
}

/// `Object.is` is `SameValue` on erased values and through its value form
/// (`0` and `-0` differ, `NaN` equals `NaN`), and `a === b || Object.is(a, b)`
/// keeps `SameValueZero`.
#[test]
fn object_is_erased() -> TestResult {
    verify_node_parity("object_is_erased")
}

/// A write through an `any` view of a class instance (data or function
/// field) reaches the instance.
#[test]
fn erased_write_class_instance() -> TestResult {
    verify_node_parity("erased_write_class_instance")
}

/// `Array.from`/`of`, `Reflect.has`, `Object.freeze` and the `Promise`
/// statics read as values are callable and report Node's `name`/`length`.
#[test]
fn builtin_static_values() -> TestResult {
    verify_node_parity("builtin_static_values")
}

/// A field the union's arms declare at different types reads as the union of
/// those types, typed, in one block or in sibling blocks.
#[test]
fn union_field_read_arm_types() -> TestResult {
    verify_node_parity("union_field_read_arm_types")?;
    ensure_fixture_program_typed("union_field_read_arm_types")
}

/// Decision B1 (`docs/design/optional-field-presence.md`): an optional field
/// whose key presence the program observes keeps `{ f: undefined }` apart from
/// `{}` through `in`, `Object.keys`, `Object.hasOwn`, a spread, `for…in`, a
/// write, `delete` and a dynamic-key matcher over an erased view; a union with
/// an optional discriminant keeps typed arms and narrows by `===`, `!==` and
/// `=== undefined`.
#[test]
fn optional_discriminant_presence() -> TestResult {
    verify_node_parity("optional_discriminant_presence")?;
    // Type preservation, on the same source: the observed fields store their
    // presence, the unobserved `Plain.a` stays an `Option`, and the narrowing
    // functions read the union's typed arms (no erased value), where the
    // optional discriminant used to erase the whole union.
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("optional_discriminant_presence.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"presence\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let program = fs::read_to_string(root.join("dist/src/source_main.rs"))?;
    let types = fs::read_to_string(root.join("dist/src/main.rs"))?;
    let all = format!("{types}\n{program}");
    ensure(
        all.contains("mode: SmeltPresence<") && all.contains("label: SmeltPresence<"),
        "the observed `Opts` fields store their presence",
    )?;
    ensure(
        all.contains("a: Option<f64>") && !all.contains("a: SmeltPresence<"),
        "the unobserved `Plain.a` stays an `Option`",
    )?;
    for function in ["kind", "not_one", "absent", "has_key"] {
        let start = program
            .find(&format!("fn {function}("))
            .ok_or_else(|| format!("no fn {function} in the generated program"))?;
        let rest = program.get(start..).unwrap_or_default();
        let end = rest.find("\n}").unwrap_or(rest.len());
        let body = rest.get(..end).unwrap_or_default();
        ensure(
            !body.contains("SmeltUnknown") && !body.contains("smelt_get_unknown_field"),
            format!("`{function}` reads an erased value: {body}"),
        )?;
    }
    Ok(())
}

/// A typed function value keeps its creation name through a reassigned class
/// field, a parameter, a list element, a record entry and a reassigned local.
#[test]
fn typed_function_names() -> TestResult {
    verify_node_parity("typed_function_names")
}

/// An unannotated callback handed to an `any` parameter, whose body
/// inference leaves the return erased, takes the checker's inferred return;
/// one Smelt already types keeps the body's own answer.
#[test]
fn callback_return_from_the_checker() -> TestResult {
    verify_node_parity("callback_return_from_the_checker")?;
    // Type preservation, on the same source: each async callback's binding
    // carries its awaited value. Before, all three were
    // `Rc<dyn Fn(..) -> SmeltFuture<SmeltUnknown>>`.
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::copy(
        fixtures.join("callback_return_from_the_checker.ts"),
        root.join("src/main.ts"),
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"callback-return-from-the-checker\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let mut source = String::new();
    for entry in fs::read_dir(root.join("dist/src"))? {
        source.push_str(&fs::read_to_string(entry?.path())?);
    }
    for slot in [
        "Rc<dyn Fn(JsString) -> SmeltFuture<SmeltList<f64>>>",
        "Rc<dyn Fn(f64) -> SmeltFuture<JsString>>",
        "Rc<dyn Fn(f64) -> SmeltFuture<f64>>",
    ] {
        ensure(source.contains(slot), format!("no callback typed `{slot}`"))?;
    }
    Ok(())
}

/// `continue` inside a `switch` lowered as a `===` chain (fallthrough, or
/// labels that are not literals), at the case's top level or nested in an
/// `if`, a block or a `try`/`finally`, in `for`, `while`, `do`/`while` and
/// `for...of` loops, beside labelled `continue`/`break`, an inner loop's own
/// `break`/`continue` and a nested chain. The chain was a single-iteration
/// loop, so a nested `continue` re-ran the chain instead of continuing the
/// enclosing loop; it now sits in a labelled region only its `break` leaves.
#[test]
fn switch_chain_continue() -> TestResult {
    verify_node_parity("switch_chain_continue")
}

/// The effects of a comma expression, of `void x`, and of a `void` call
/// interpolated in a template run where the expression is evaluated, among its
/// sibling operands in source order. They were pushed into the enclosing
/// statement's block, so `[box.items.size, (s.add(9), s.size)]` read the size
/// after the add; an interpolated `None`-typed operand was replaced by its
/// word and never ran (`${void list.push(4)}`, `${log()}`).
#[test]
fn in_place_effects() -> TestResult {
    verify_node_parity("in_place_effects")
}

/// A generic body whose only carrier uses erase a type parameter through its
/// `IntoSmeltUnknown` bound keeps its generics (the callback sees the caller's
/// own array); one whose erased elements would copy a list both sides keep
/// stays erased, so a push through the kept list reaches the result.
#[test]
fn generic_bound_erasure() -> TestResult {
    verify_node_parity("generic_bound_erasure")
}

/// `Symbol.for` with a run-time key interns by key (the literal-key symbol and
/// property included), `Symbol.keyFor` reads the key back, both work as
/// values, and `Symbol(description)` keeps a run-time description.
#[test]
fn symbol_registry() -> TestResult {
    verify_node_parity("symbol_registry")
}

/// `Promise.resolve`/`reject`/`all` called through a copy without a receiver
/// throw Node's `TypeError: … called on non-object`; with `Promise` as `this`
/// (`.call`, `.bind`) they work.
#[test]
fn promise_static_receiver() -> TestResult {
    verify_node_parity("promise_static_receiver")
}

/// Local-time `Date` getters, setters, constructor parts, string and locale
/// methods follow the process time zone like Node, across DST changes and in
/// a southern-hemisphere zone; the UTC methods stay UTC.
#[test]
fn date_local_tz() -> TestResult {
    verify_node_parity_in_zones(
        "date_local_tz",
        &[],
        &["America/New_York", "Asia/Kolkata", "Australia/Sydney"],
    )
}

/// The parts of a `Date` outside their calendar range, across the hours a zone skips
/// and repeats.
#[test]
fn date_parts_as_numbers() -> TestResult {
    verify_node_parity_in_zones(
        "date_parts_as_numbers",
        &[],
        &["Europe/Rome", "America/New_York"],
    )
}

/// The texts `new Date(text)` and `Date.parse(text)` read, in a zone with summer time
/// and in one without.
#[test]
fn date_texts() -> TestResult {
    verify_node_parity_in_zones("date_texts", &[], &["Europe/Rome", "Asia/Kolkata"])
}

/// Zoned dates retain their instant and use the explicit zone for local
/// fields, mutation and formatting in both erased and typed Date paths.
#[test]
fn date_timezone_context() -> TestResult {
    verify_node_parity_in_zones(
        "date_timezone_context",
        &["package.json"],
        &["America/New_York", "Asia/Kolkata"],
    )
}

/// An enum read as a value (`Object.values(Status)`, `const s = Status`) is the
/// object TypeScript emits: string members, numeric members and their reverse
/// entries, array-index keys first. It was an unresolved identifier.
#[test]
fn enum_object_values() -> TestResult {
    verify_node_parity("enum_object_values")
}

/// `Class.staticMethod` read as a value (`xs.map(Version.parse)`, a map of
/// handlers) is the associated function wrapped as a closure. It read as
/// `null` and threw "value is not a function" when called.
#[test]
fn static_method_values() -> TestResult {
    verify_node_parity("static_method_values")
}

/// `String.prototype.concat` appends each argument's string form (it was
/// refused as an array `concat` without an array receiver), and `[...map]`
/// spreads a Map's entries (it was refused as a non-array spread operand).
#[test]
fn string_concat_map_spread() -> TestResult {
    verify_node_parity("string_concat_map_spread")
}

/// `String(err)`, `${err}`, `"" + err` and `err.toString()` on a source
/// `Error` subclass without its own `toString` follow
/// `Error.prototype.toString`. They printed `[object Object]`.
#[test]
fn error_subclass_to_string() -> TestResult {
    verify_node_parity("error_subclass_to_string")
}

/// A class method implementing an interface method with fewer parameters
/// (`visit()` for `visit(n, label)`) is accepted, and called through the
/// interface its extra arguments are dropped. It was refused as a mismatched
/// signature.
#[test]
fn fewer_parameter_implementations() -> TestResult {
    verify_node_parity("fewer_parameter_implementations")
}

/// `JSON.parse` into an interface whose records are shared cells decodes into
/// fresh cells; the decoder built a plain struct literal for the cell newtype
/// and the crate did not compile.
#[test]
fn json_parse_shared_records() -> TestResult {
    verify_node_parity("json_parse_shared_records")
}

/// `splice` on an array held in a field (`this.stock.splice(i, 1)`) edits the
/// field's array in place and returns the removed items. The emitter refused
/// any receiver that was not a local.
#[test]
fn field_receiver_splice() -> TestResult {
    verify_node_parity("field_receiver_splice")
}

/// An async function that can throw, passed as a callback
/// (`ids.map(fetchUser)`), is a callback returning a promise: calling it never
/// throws, its error rejects the promise. The callback was typed as throwing,
/// and the crate unwrapped a `Result` off the returned future (E0599).
#[test]
fn async_function_callbacks() -> TestResult {
    verify_node_parity("async_function_callbacks")
}

/// A computed read or write of a record with a `keyof` key
/// (`function get<K extends keyof S>(s: S, k: K): S[K] { return s[k] }`)
/// reads and writes the property the key names, typed as the union of the
/// record's property types. The read answered `undefined` for every key and
/// the write was dropped.
#[test]
fn keyof_indexed_access() -> TestResult {
    verify_node_parity("keyof_indexed_access")
}

/// `structuredClone` of a typed value is a deep copy at the value's own type:
/// lists, records, maps, sets, dates and regular expressions are fresh
/// objects, a reference shared inside the graph (or a cycle) stays shared in
/// the copy, and a value holding a function throws `DataCloneError`. The
/// typed value was passed through, so writes to the copy reached the source.
#[test]
fn structured_clone_typed() -> TestResult {
    verify_node_parity("structured_clone_typed")
}

/// `structuredClone` in a program that has no string.
#[test]
fn structured_clone_without_strings() -> TestResult {
    verified_program("structured_clone_without_strings", &[]).map(drop)
}

/// A `static get`/`static set` pair runs on `Class.name` reads and on
/// `Class.name = v`, `+=` and `++` writes. Static accessors were refused.
#[test]
fn static_accessors() -> TestResult {
    verify_node_parity("static_accessors")
}

/// `const x: never = value` in an exhaustive `switch` default or after an
/// exhaustive `if` chain is accepted: the binding is unreachable and diverges.
/// It was refused for every initializer.
#[test]
fn never_exhaustiveness() -> TestResult {
    verify_node_parity("never_exhaustiveness")
}

/// A tuple literal may leave off an optional trailing element
/// (`[r: number, g: number, b: number, a?: number]`), which is absent, and
/// the tuple's `length` counts up to its last present element. The literal
/// was refused.
#[test]
fn optional_tuple_elements() -> TestResult {
    verify_node_parity("optional_tuple_elements")
}

/// A position of a tuple that takes any value (`[key?: unknown | string]`) may
/// be missing: `args[0]` of a call without arguments is `undefined`. Where the
/// tuple is a list because its length is read, the read threw a `TypeError`.
#[test]
fn missing_erased_tuple_elements() -> TestResult {
    verify_node_parity("missing_erased_tuple_elements")
}

/// `Promise.any` fulfils with the first entry that fulfils and rejects with
/// an `AggregateError` holding every reason when all reject. It panicked at
/// run time ("value is not a function").
#[test]
fn promise_any() -> TestResult {
    verify_node_parity("promise_any")
}

/// `Number.prototype.toLocaleString(locale?)` groups digits and rounds to
/// three fraction digits in the separators of common locales. It was refused.
#[test]
fn number_to_locale_string() -> TestResult {
    verify_node_parity("number_to_locale_string")
}

/// The keys, values and entries of a `Map<K, V>` held by a generic class are
/// read at `K`/`V` (`[...this.#map.keys()]`). They went through the erased-key
/// marker filter and did not compile.
#[test]
fn generic_map_keys() -> TestResult {
    verify_node_parity("generic_map_keys")
}

/// `flat(depth)` over nested typed arrays (lists, tuples, unions with array
/// arms) flattens by the static shape to `FlatArray<T, D>`, for a literal,
/// `Infinity` or runtime depth. An explicit depth was refused unless the
/// list was erased.
#[test]
fn flat_depth_typed() -> TestResult {
    verify_node_parity("flat_depth_typed")
}

/// `flat` of a `T[]`: an item is an array only when `T` is one at the call. The
/// list came back as it was.
#[test]
fn flat_of_a_type_parameter() -> TestResult {
    verify_node_parity("flat_of_a_type_parameter")
}

/// Methods of an object literal reading their own `this` are bound to the
/// record the literal builds (decision A1): through an unannotated binding, an
/// interface factory and parameter, array elements, a nested literal and an
/// alias, `this` is that record (`docs/design/record-identity.md` section 8).
#[test]
fn object_literal_bound_methods() -> TestResult {
    verify_node_parity("object_literal_bound_methods")
}

/// `a || b` over an erased operand that may be nullish tests truthiness, not
/// presence: a present `''`, `0`, `false` or `NaN` selects `b`. It was lowered
/// as `??`, so Hono's pretty-json kept the `''` of `?pretty` and never
/// pretty-printed.
#[test]
fn erased_logical_or_truthiness() -> TestResult {
    verify_node_parity("erased_logical_or_truthiness")
}

/// An erased value recovered into a union of record arms (or of tuples that
/// differ only in a record element) lands in the arm its values belong to.
/// The first record arm took every object and retyped its values (Hono's
/// `RegExpRouter` `[string, ParamIndexMap] | [string, Params]` result).
#[test]
fn union_record_arms_recovery() -> TestResult {
    verify_node_parity("union_record_arms_recovery")
}

/// A statement-body callback returning `null` and `undefined`, and an array
/// literal holding both, keep the two apart (es-toolkit's `mergeWith`
/// customizer and `uniq([null, undefined])`).
#[test]
fn null_undefined_inferred_joins() -> TestResult {
    verify_node_parity("null_undefined_inferred_joins")
}

/// A subscript on an erased (`any`) array or string reads an element only for
/// a canonical array index: a fractional, `NaN`, infinite, negative or
/// out-of-range key is a property the value does not have, so `undefined` (an
/// erased negative key used to count back from the end). The typed reads of
/// the same keys are example 206. A key of any other type is the property key
/// `ToPropertyKey` makes (`a[true]`, `a[null]`, `a["01"]` are `undefined` on an
/// array, `o[null]` reads `"null"`), on records, named array properties and
/// `?.[key]` too; `.at(i)` still counts back from the end.
#[test]
fn erased_subscript_keys() -> TestResult {
    verify_node_parity("erased_subscript_keys")
}

/// Iterator object literals with state members and `next`/`return` reading
/// `this` are records with bound methods, driven by the protocol adapter:
/// an unannotated `[Symbol.iterator]()`, a binding returned at an
/// `Iterator<T>` slot, `for...of` with an early `break` (which calls
/// `return()`), spread and destructuring (`docs/design/iterator-protocol.md`).
#[test]
fn iterator_literal_state() -> TestResult {
    verify_node_parity("iterator_literal_state")
}

/// Every `Date` setter (`setTime` and each local/UTC field setter) writes the
/// date object in place through any place the receiver comes from (a local,
/// a field, an element, a parameter, an alias) and answers the new time
/// value. `d.setTime(t)` did not compile and `obj.at.setTime(t)` was dropped.
#[test]
fn date_setters_in_place() -> TestResult {
    verify_node_parity("date_setters_in_place")
}

/// `reduce<U>(cb, initial)` folds the explicit `U`: `reduce<T | undefined>(..,
/// undefined)` answered `undefined` for every list.
#[test]
fn reduce_explicit_accumulator() -> TestResult {
    verify_node_parity("reduce_explicit_accumulator")
}

/// An abstract generic `accept<R>` dispatches to each subclass's override
/// with the visitor itself; the forward lost the visitor's methods through
/// the erased boundary and panicked.
#[test]
fn generic_visitor_dispatch() -> TestResult {
    verify_node_parity("generic_visitor_dispatch")
}

/// A class's own `static #private` fields and methods, read, written,
/// updated and called through the class name and through `this` in a
/// static method. `C.#count` was refused.
#[test]
fn static_private_members() -> TestResult {
    verify_node_parity("static_private_members")
}

/// `static { .. }` blocks run once at class definition, in source order with
/// the static field initializers, with `this` bound to the class. They were
/// refused.
#[test]
fn static_blocks() -> TestResult {
    verify_node_parity("static_blocks")
}

/// `WeakMap`/`WeakSet` methods by object identity, and neither is a `Map` or
/// `Set`. Every method threw "value is not a function".
#[test]
fn weak_collections() -> TestResult {
    verify_node_parity("weak_collections")
}

/// `Object.freeze`/`seal`/`preventExtensions` set the object's own integrity
/// level (seen through every alias and erased view), the `is*` tests answer
/// `TestIntegrityLevel`, and a refused change throws a catchable `TypeError`.
/// The tests panicked and nothing was refused.
#[test]
fn object_integrity() -> TestResult {
    verify_node_parity("object_integrity")
}

/// `typeof record[key]` answers `"undefined"` for a missing key, in a value
/// and in a guard; it answered the value type's spelling for every key.
#[test]
fn record_absent_typeof() -> TestResult {
    verify_node_parity("record_absent_typeof")
}

/// A generic function whose callback returns an iterator (`() => Generator<T>`,
/// `() => Iterable<T>`, `() => Iterator<T>`) keeps `T`: the callback lifts to
/// `F0: Fn() -> SmeltGenerator<T, ..>` like `() => T[]` does, and the call
/// site binds `T` from a generator argument. Covers an infinite generator cut
/// short by `break` (its `finally` runs), an array behind an `Iterable<T>`, and
/// stepping an `Iterator<T>` by hand over a `Generator<T>` (seen through
/// `SmeltGenerator::adapt`, its resume type differing). The generator forms
/// were erased, and the `Iterator<T>` call did not compile. An inline
/// `function*` argument binds `T` from its yields, and `() => nat()` at the
/// `Iterator<T>` slot binds `T` too, the adapter converting only the resume
/// channel (#616; their emitted types are pinned by
/// `generic_lifting_cli_tests::generator_callbacks_bind_at_their_call_sites`).
#[test]
fn generic_callback_returning_an_iterator() -> TestResult {
    verify_node_parity("generic_callback_returning_an_iterator")
}

/// A record whose `[Symbol.iterator]` member is declared `() => Iterator<T>`
/// built from a function returning a `Generator<T>`, directly and through an
/// arrow: the literal is the record, every member call starts a fresh
/// generator viewed at the declared type (`SmeltGenerator::adapt`), and
/// `for...of`, spread, `Array.from`, hand stepping and a generic
/// `Iterable<T>` consumer all match Node, `finally` included. Refused with a
/// diagnostic before #616.
#[test]
fn symbol_iterator_member_generator() -> TestResult {
    verify_node_parity("symbol_iterator_member_generator")
}

/// A class instance at a method-bearing interface slot (a parameter, an
/// optional field of an object literal, a variable) is the same object: the
/// interface's methods run on the instance's own state, a property the class
/// answers with a getter is read live, a method returning a value at a `void`
/// slot is called for its effect, and the interface value `===` the
/// instance. The adapter declined on the getter (E0308) and on the return
/// type, and the record had its own identity.
#[test]
fn class_instance_method_interface() -> TestResult {
    verify_node_parity("class_instance_method_interface")
}

/// A type parameter that types a callback rest (`A extends unknown[]` in
/// `(...args: A) => R`) is the whole argument list: `once(add)` takes and
/// returns `Rc<dyn Fn((f64, f64)) -> f64>`, bound per call to the caller's
/// tuple, and calls behave as in Node. The list was the erased
/// `SmeltList<SmeltUnknown>` (`docs/design/variadic-callable-generics.md`, Rule A).
#[test]
fn argument_list_generics() -> TestResult {
    verify_node_parity("argument_list_generics")
}

/// The seams of an argument list: a typed list function called through an
/// erased reference with extra or missing arguments, an erased function behind
/// a three-element list, a list spread into the slot, a callback whose own rest
/// is the list (`A = number[]`), and an overload whose list no callback fixes.
#[test]
fn argument_list_seams() -> TestResult {
    verify_node_parity("argument_list_seams")
}

/// Argument lists that do not lift read as the erased rest list, as before
/// Rule A: a key callback read from an options record takes the list's one
/// element (from a module that imports the list function), `...args: any` is
/// spread whole into the typed callbacks, a generic function's own `T`
/// callback is adapted at `T`, and a generic arrow that stays a local closure
/// passes every argument through its value.
#[test]
fn argument_list_unlifted() -> TestResult {
    verify_node_parity_with("argument_list_unlifted", &["lib.ts"])
}

/// A type parameter bounded by a callable that admits every argument list
/// (`F extends (...args: any[]) => R`) is read as `(...args: FArgs) => FRet`
/// and lifts as that function: `negate(isEven)` takes and returns
/// `Rc<dyn Fn((f64,)) -> bool>`, `before(3, greet)` crosses into the
/// caller's erased slot, a void bound discards the callback's return, an
/// overload sharing `F` with the implementation reads the implementation's
/// return, and an erased callback reaches the lifted function through the
/// erased instantiation (`docs/design/variadic-callable-generics.md`, Rule B).
#[test]
fn callable_views() -> TestResult {
    verify_node_parity("callable_views")
}

/// An object literal with no declared type whose `[Symbol.iterator]` member
/// returns a `Generator<number>` is its own record (`symbol_member_own_record`
/// in `smelt-frontend-ts`), the member a field typed as its value: `for...of`
/// with an early `break` (closing the generator), spread, `Array.from` and a
/// hand-stepped `[Symbol.iterator]()` match Node. Before, the literal was a
/// `Dict` whose entries `for...of` iterated (E0369), or whose generator read
/// found no default (an emitter blocker).
#[test]
fn symbol_member_literal_own_record() -> TestResult {
    verify_node_parity("symbol_member_literal_own_record")
}

/// One body per overload (`docs/design/variadic-callable-generics.md`,
/// "Overload bodies"): a purry-style library whose implementations take
/// `...args: unknown[]` and pick data-first or data-last from the argument
/// count. Data-first calls, data-last calls (direct and through a pipe), a
/// generic function, an implementation branching on `args.length` itself, one
/// whose value is genuinely dynamic, and the function used as a value all
/// behave as in Node.
///
/// Type preservation, on the same source: each overload the implementation
/// settles at is its own typed Rust function, the dispatcher folded away
/// (Rule 2: `fn.length - args.length` is constant once the overload fixes the
/// arguments). Before, every call reached `add(args: SmeltList<SmeltUnknown>)
/// -> Result<SmeltUnknown, ..>`. `prop` (a dynamic value) and `size` (typed
/// overloads over an `unknown` implementation, reached only through the
/// erased dispatcher) keep their implementation: a second copy of a body that
/// holds an erased value would type nothing.
#[test]
fn overload_bodies() -> TestResult {
    let name = "overload_bodies";
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &["purry.ts", "math.ts", "lists.ts"])?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &expected, name)?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    let program = fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    for signature in [
        "fn add_overload_0(value: f64, addend: f64) -> f64 {",
        "fn add_overload_1(addend: f64) -> ::std::rc::Rc<dyn Fn(f64) -> f64> {",
        "fn repeat_overload_0(text: &JsString, times: f64) -> JsString {",
        "fn repeat_overload_1(times: f64) -> ::std::rc::Rc<dyn Fn(JsString) -> JsString> {",
        "fn scale_overload_0(value: f64, factor: f64) -> f64 {",
        "(data: SmeltList<T>, predicate: &F0) -> SmeltList<T> {",
    ] {
        ensure(
            program.contains(signature),
            format!("missing typed overload body `{signature}`"),
        )?;
    }
    // The settled bodies hold no erased value and no dispatcher call.
    for settled in ["add_overload_0", "add_overload_1", "repeat_overload_1"] {
        let start = program
            .find(&format!("fn {settled}("))
            .ok_or_else(|| format!("missing `{settled}`"))?;
        let end = program[start..]
            .find("\n}\n")
            .map_or(program.len(), |end| start.saturating_add(end));
        let body = &program[start..end];
        ensure(
            !body.contains("SmeltUnknown") && !body.contains("purry"),
            format!("`{settled}` is not settled:\n{body}"),
        )?;
    }
    for erased in ["prop", "size"] {
        ensure(
            !program.contains(&format!("fn {erased}_overload_")),
            format!("the erased `{erased}` must keep its implementation"),
        )?;
    }
    Ok(())
}

/// The overload bodies of the `overload_generics` fixture, each with how its
/// signature ends.
const OVERLOAD_GENERICS: [(&str, &str); 10] = [
    (
        "drop_while_overload_1",
        "-> ::std::rc::Rc<dyn Fn(&SmeltList<T>) -> SmeltList<T>> {",
    ),
    (
        "map_to_overload_0",
        "(data: &SmeltList<T>, mapper: &F0) -> SmeltList<U> {",
    ),
    (
        "map_to_overload_1",
        "(mapper: ::std::rc::Rc<dyn Fn(&T) -> U>) -> ::std::rc::Rc<dyn Fn(&SmeltList<T>) -> SmeltList<U>> {",
    ),
    (
        "split_when_overload_1",
        "-> (SmeltList<T>, SmeltList<T>)> {",
    ),
    (
        "inspect_overload_1",
        "(fn_: ::std::rc::Rc<dyn Fn(&T) -> ()>) -> ::std::rc::Rc<dyn Fn(&T) -> T> {",
    ),
    (
        "slot_of_overload_1",
        "(item: T) -> ::std::rc::Rc<dyn Fn(&SmeltList<T>) -> f64> {",
    ),
    (
        "is_same_overload_1",
        "(other: T) -> ::std::rc::Rc<dyn Fn(&T) -> bool> {",
    ),
    (
        "fold_overload_1",
        ", initial: U) -> ::std::rc::Rc<dyn Fn(&SmeltList<T>) -> U> {",
    ),
    ("steps_overload_0", "-> SmeltList<f64> {"),
    ("shout_overload_0", "(text: &JsString) -> JsString {"),
];

/// Check that `overload` is its own function typed `signature`, that its body
/// holds no erased value and no dispatcher call, and that no call reaches the
/// erased implementation it was lowered from.
fn ensure_settled_overload(program: &str, overload: &str, signature: &str) -> TestResult {
    let start = program
        .find(&format!("fn {overload}"))
        .ok_or_else(|| format!("missing typed overload body `{overload}`"))?;
    let end = program[start..]
        .find("\n}\n")
        .map_or(program.len(), |end| start.saturating_add(end));
    let (head, body) = program[start..end]
        .split_once('\n')
        .ok_or_else(|| format!("`{overload}` has no body"))?;
    ensure(
        head.ends_with(signature),
        format!("`{overload}` is not typed `{signature}`: {head}"),
    )?;
    ensure(
        !body.contains("SmeltUnknown") && !body.contains("purry"),
        format!("`{overload}` is not settled:\n{body}"),
    )?;
    let implementation = overload
        .split_once("_overload_")
        .map_or(overload, |(implementation, _)| implementation);
    ensure(
        !program.contains(&format!("= {implementation}(")),
        format!("a call still reaches the erased `{implementation}`"),
    )?;
    Ok(())
}

/// Overloaded calls typed as the checker instantiated them
/// (`docs/design/variadic-callable-generics.md`, "Overload bodies").
///
/// Behaviour, against Node: an overload that promises more than the body
/// returns (`sum` of an empty `bigint[]` is the NUMBER `0`); recursion through
/// the function's own overloads; generic calls nested in one another's
/// arguments, each at its own types; an item type only a callback's annotation
/// names; a `void` callback whose value is kept; an iterable object literal
/// where a list or an iterable is taken; two literals of one `T` whose shapes
/// differ; a returned function passing extra arguments on.
///
/// Type preservation, on the same source: the recursive body reaches itself
/// and holds no erased value, the generic ones keep their type parameters, and
/// the bodies of `sum` are typed as what it returns: no body claims a `bigint`
/// (or a number) for a value that may be the other.
#[test]
fn overload_instances() -> TestResult {
    let program = verified_program("overload_instances", &["purry.ts", "calls.ts"])?;
    let body_of = |name: &str| -> TestResult<&str> {
        let start = program
            .find(&format!("fn {name}"))
            .ok_or_else(|| format!("missing `{name}`"))?;
        Ok(program[start..].split("\n}\n").next().unwrap_or_default())
    };
    let total = body_of("total_overload_1(values: SmeltList<f64>, from: f64) -> f64")?;
    ensure(
        total.contains("= total_overload_1(") && !total.contains("SmeltUnknown"),
        format!("the recursive body is not its own typed function:\n{total}"),
    )?;
    for generic in [
        "pair_of_overload_0<A",
        "map_to_overload_0<T",
        "fold_overload_0<T",
        "fold_overload_1<T",
    ] {
        ensure(
            !body_of(generic)?.contains("SmeltUnknown::"),
            format!("`{generic}` holds an erased value"),
        )?;
    }
    for line in program.lines().filter(|line| line.contains("fn sum_at_")) {
        ensure(
            line.contains("-> SmeltUnion"),
            format!("a body of `sum` claims what it may not return: {line}"),
        )?;
    }
    Ok(())
}

/// An overload returning a generic function (`take(n): <T>(array: readonly T[])
/// => T[]`) is instantiated where its value is used: the checker fixes `T`
/// there (`TsTypeFacts::consumed_instance_type_id_at`), and the returned
/// signature's type parameters are the overload's own
/// (`push_hoisted_return_type_params`).
///
/// Behaviour, against Node: the value passed to a generic consumer over
/// numbers, strings and booleans, called at once, empty and longer than the
/// list.
///
/// Type preservation, on the same source: each call reaches a body returning a
/// closure over its own element type, and every caller reads a typed list.
#[test]
fn generic_function_value_instances() -> TestResult {
    let program = verified_program("generic_function_value_instances", &[])?;
    for instance in [
        "-> ::std::rc::Rc<dyn Fn(&SmeltList<f64>) -> SmeltList<f64>>",
        "-> ::std::rc::Rc<dyn Fn(&SmeltList<JsString>) -> SmeltList<JsString>>",
        "-> ::std::rc::Rc<dyn Fn(&SmeltList<bool>) -> SmeltList<bool>>",
    ] {
        ensure(
            program
                .lines()
                .any(|line| line.contains("fn take_at_") && line.contains(instance)),
            format!("no body of `take` returns `{instance}`"),
        )?;
    }
    for local in [
        "let first_two: SmeltList<f64>",
        "let words: SmeltList<JsString>",
        "let none: SmeltList<JsString>",
    ] {
        ensure(program.contains(local), format!("missing `{local}`"))?;
    }
    Ok(())
}

/// A type parameter only a plain function's return names: one hoisted from a
/// returned generic function type (`take(n): <T>(items: T[]) => T[]`), also
/// reached through an alias (`wrapper(): Wrap`), and one of a plain value
/// (`emptyOf<T>(): T[]`). Rust cannot infer it from an argument, so the
/// function lifts it only when every call's destination binds it
/// (`return_only_type_params`), and each call names it in a turbofish. A
/// generic arrow returned there is instantiated at the declaration's own
/// parameter (`instantiate_closure_type_params_at`).
///
/// Behaviour, against Node: each value passed to a generic consumer and
/// called at once, over numbers, strings and booleans, a count past the end
/// and zero, the empty list grown afterwards and left empty; and a function
/// returning a generic constant through an alias (`probe`), which stays
/// erased, its value bound to a name keeping its whole rest list.
///
/// Type preservation, on the same source: every function is generic over its
/// return-only parameter, every call names its instance, and every caller
/// reads a typed value.
#[test]
fn return_only_generics() -> TestResult {
    let program = verified_program("return_only_generics", &[])?;
    // The bound list after `T:` is the crate-wide one, so only the name, the
    // generic and what follows the bounds are pinned.
    for (generic, signature) in [
        (
            "fn take<T: ",
            "(n: f64) -> ::std::rc::Rc<dyn Fn(&SmeltList<T>) -> SmeltList<T>>",
        ),
        (
            "fn drop_<T: ",
            "(n: f64) -> ::std::rc::Rc<dyn Fn(&SmeltList<T>) -> SmeltList<T>>",
        ),
        ("fn empty_of<T: ", "() -> SmeltList<T>"),
        (
            "fn wrapper<T: ",
            "() -> ::std::rc::Rc<dyn Fn(&T) -> SmeltList<T>>",
        ),
    ] {
        let tail = format!("'static>{signature}");
        ensure(
            program
                .lines()
                .any(|line| line.contains(generic) && line.contains(&tail)),
            format!("missing `{generic}..{tail}`"),
        )?;
    }
    for call in [
        "take::<f64>(",
        "take::<JsString>(",
        "take::<bool>(",
        "drop_::<JsString>(",
        "drop_::<f64>(",
        "empty_of::<f64>(",
        "empty_of::<JsString>(",
        "wrapper::<f64>(",
        "wrapper::<JsString>(",
    ] {
        ensure(program.contains(call), format!("missing the call `{call}`"))?;
    }
    for local in [
        "let first_two: SmeltList<f64>",
        "let words: SmeltList<JsString>",
        "let rest: SmeltList<JsString>",
        "let wrapped: SmeltList<f64>",
    ] {
        ensure(program.contains(local), format!("missing `{local}`"))?;
    }
    Ok(())
}

/// Overload bodies whose type parameters Rust infers from a callback or from a
/// value the body hands on (`docs/design/variadic-callable-generics.md`,
/// "Overload bodies").
///
/// Behaviour, against Node: data-last calls whose `T` only the callback, or
/// only an annotation inside it, names; `U` from what a callback returns; a
/// returned callable held as a value, called on the spot and kept in a module
/// constant, over a list, a bare value and a pair; a bare `T` forwarded to the
/// generic implementation, `NaN` and `-0` included; an object literal as the
/// options interface one overload declares; an empty list and a predicate
/// that never fails.
///
/// Type preservation, on the same source: every overload below is its own
/// function over its real type parameters and settles without the dispatcher,
/// and every call reaches one: no call of an erased implementation is left
/// but `labelOf`'s. Its declared return (`Label<T>`) is a type-level
/// computation with no Rust type, so its bodies would hold an erased value.
#[test]
fn overload_generics() -> TestResult {
    let program = verified_program("overload_generics", &["purry.ts", "generics.ts"])?;
    for (overload, signature) in OVERLOAD_GENERICS {
        ensure_settled_overload(&program, overload, signature)?;
    }
    ensure(
        !program.contains("fn label_of_overload_"),
        "a type-level return has no typed body".to_owned(),
    )?;
    Ok(())
}

/// What a generic's `T` may be, and what a value keeps when it crosses the
/// erased seam inside one.
///
/// Behaviour, against Node: a class instance and an interface record copied by
/// erased code and recovered as `T` keep their callbacks (by identity),
/// `Error`, `Date`, `RegExp`, `bigint` and symbol fields, their nested
/// instances (the same objects, so a write through the copy shows in the
/// original), lists and maps of them, and their absent optional fields; a
/// function passes through a generic as the same function; an inner function
/// returning `any` answers the `V` of the signature it is returned at.
///
/// Type preservation, on the same source: a body that only hands its `T` on is
/// generic, its callers forwarding their own `T` included; one that takes a
/// `T` apart as a function or a list, calls it (inside a `try` too), or fills
/// a `T` slot with a concrete list keeps the carrier.
#[test]
fn generic_record_recovery() -> TestResult {
    let program = verified_program("generic_record_recovery", &[])?;
    for generic in ["copy_of", "forward", "wrap_with", "value_of", "same"] {
        ensure(
            program.contains(&format!("fn {generic}<T: ")),
            format!("`{generic}` should stay generic over T"),
        )?;
    }
    for erased in [
        "detach(value: SmeltUnknown)",
        "outcome(input: SmeltUnknown",
        "name_of(value: SmeltUnknown)",
        "call_it(value: SmeltUnknown)",
        "apply_it(value: SmeltUnknown)",
        "map_it(value: SmeltUnknown)",
        "try_it(value: SmeltUnknown)",
    ] {
        ensure(
            program.contains(&format!("fn {erased}")),
            format!("`{erased}` inspects its T and must not lift"),
        )?;
    }
    Ok(())
}

/// JavaScript `==`/`!=` between typed primitive operands (`bigint` against
/// `number | bigint`, `number | string` against `bigint | boolean`, ..) and
/// `flat()` with no depth over a union element (`(number | number[])[]`)
/// behave as in Node: every pair of kinds `IsLooselyEqual` compares, `NaN`,
/// infinities, hexadecimal and padded strings included.
///
/// Type preservation, on the same source: neither lowering reaches the erased
/// carrier. The comparison is a `match` over both operands' arms
/// (`crate::loose_equality` in `smelt-codegen-rust`), not `smelt_js_loose_eq`
/// over two `SmeltUnknown`s, and the flat walks the union's arms
/// (`typed_nested_flat_expr`), not `smelt_flat_erased` over erased values.
#[test]
fn typed_loose_equality_and_flat() -> TestResult {
    let name = "typed_loose_equality_and_flat";
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &[])?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &expected, name)?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    // The program text only: the runtime prelude above the end marker keeps
    // `smelt_js_loose_eq` for the erased comparisons other code may make.
    let program = fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(
            |text| match text.split_once(smelt_stdlib::PRELUDE_END_MARKER) {
                Some((_, program)) => program.to_owned(),
                None => text,
            },
        )
        .collect::<Vec<_>>()
        .join("\n");
    for erased in ["smelt_js_loose_eq(&", "smelt_flat_erased("] {
        ensure(
            !program.contains(erased),
            format!("a typed operand reached the erased `{erased}`"),
        )?;
    }
    ensure(
        program.contains("match (&smelt_loose_left, &smelt_loose_right)"),
        "the loose comparison is not matched arm by arm",
    )?;
    Ok(())
}

/// `flat` over erased arrays (`unknown[]`, `any`) behaves as in Node for
/// every depth (0, 1, 2, `Infinity`, negative, fractional), keeps a nested
/// array it does not descend into as the same array (a later write to it
/// shows through the result), reads a typed list inside an erased array as
/// it is now, and answers a new array the source's later writes do not reach.
///
/// The program takes the runtime's erased walk (`smelt_flat_erased`, over
/// borrowed buffers), so this checks that walk, not a typed lowering of the
/// same calls.
#[test]
fn erased_flat_walk() -> TestResult {
    let name = "erased_flat_walk";
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &[])?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &expected, name)?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    // The program text only: the prelude above the end marker defines the walk.
    let program = fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(
            |text| match text.split_once(smelt_stdlib::PRELUDE_END_MARKER) {
                Some((_, program)) => program.to_owned(),
                None => text,
            },
        )
        .collect::<Vec<_>>()
        .join("\n");
    ensure(
        program.matches("smelt_flat_erased(").count() >= 6,
        "the erased flat calls did not take the runtime's erased walk",
    )?;
    Ok(())
}

/// A JavaScript dictionary handed to an `any`, `unknown` or
/// `Record<PropertyKey, unknown>` parameter is the caller's object
/// (`docs/design/record-identity.md`, "Typed dictionaries at erased slots"):
/// writes through the parameter, a held handle reading later writes and
/// deletions, `===` between two erasures, narrowing back, dictionaries of
/// strings, booleans and records, a generic `Record<K, V>` filled through an
/// `any` helper (es-toolkit's compat `zipObject`), and a literal and a class
/// instance at the same slot. Before, the dictionary was copied at the slot
/// and every write through it was lost (`zipObject` returned `{}`).
///
/// Type preservation, on the same source: the dictionaries keep their value
/// types (`SmeltRecord<JsString, f64>`), and the slot holds a live view of
/// them, not a rebuilt copy. Only a literal built for its one erasure is
/// copied (nothing else reaches it, and the copy stays visible to the cycle
/// collector, which a live view is not).
#[test]
fn erased_dict_identity() -> TestResult {
    let name = "erased_dict_identity";
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &[])?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &expected, name)?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    let program = fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    for typed in [
        "static SMELT_GLOBAL_SCORES_0: ::std::cell::RefCell<SmeltRecord<JsString, f64>>",
        "names: SmeltRecord<JsString, JsString>",
        "flags: SmeltRecord<JsString, bool>",
        ".into_live_smelt_unknown_with(",
        "SmeltPropKeyRecord::smelt_live_from(",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}` in the generated program"),
        )?;
    }
    // A copy is left only for a dictionary built fresh for its one erasure
    // (the literal `{ x: 0, y: 0 }`, held in a compiler temporary): nothing
    // else reaches it, so the copy is the one object. A named dictionary is
    // never copied.
    let copy = "; SmeltUnknown::Object(SmeltObject::with_id(smelt_record.id, smelt_record.iter()";
    for (at, _) in program.match_indices(copy) {
        let copied = program[..at]
            .rsplit("let smelt_record = ")
            .next()
            .unwrap_or_default();
        ensure(
            copied.starts_with("_smelt_tmp_"),
            format!("the named dictionary `{copied}` is copied at an erased slot"),
        )?;
    }
    Ok(())
}

/// `?.` calls on typed and erased receivers: a record's
/// `Object.prototype.toString` through `?.`/`?.()` (a record is never
/// nullish), a `T | undefined` record, erased objects, arrays, functions,
/// numbers, strings, booleans, `null` and `undefined` receivers, erased
/// methods and erased callees (`f?.(..)`, `o?.f?.(..)`), and typed optional
/// callables. A nullish receiver or callee makes the call `undefined` without
/// evaluating its arguments. Before, `({ a: 1 })?.toString()` read an own
/// property `toString` off the record (E0308) and a `null` erased callee was
/// called (`value is not a function`).
#[test]
fn optional_call_receivers() -> TestResult {
    verify_node_parity("optional_call_receivers")
}

/// A typed list or string-keyed record handed to a genuinely dynamic `any`
/// parameter erases through its explicit adapter (`IntoSmeltUnknown`, or
/// `SmeltIntoUnknownWith` handed the element erasure the emitter chose): the
/// erased value keeps the container's identity, every element's kind (a
/// `null`-absent optional stays `null`, a class record stays an object) and a
/// `number[]` hole reads back as `undefined`.
#[test]
fn typed_container_erasure_adapter() -> TestResult {
    verify_node_parity("typed_container_erasure_adapter")
}

/// A typed value handed to an `any` slot (a parameter, a variable, a field,
/// an element of `any[]`) is the caller's object, as in Node: writes of
/// existing keys, added and deleted keys (and `in` after them), pushes,
/// holes, `length` and element replacement through the slot reach the
/// caller, a record list's element read back is the same object (`===`), and
/// an optional property filled in through the slot comes last in key order.
///
/// Before, a list or dictionary of reference records (`Point[]`, `Pt[]`,
/// `Record<string, Point>`, `Record<string, Point[]>`) was copied at the
/// slot (only its own id kept): `xs[0] = {..}` and `xs.push(p)` through it
/// were lost, and a held dictionary of records panicked reading a key added
/// through it. `"label" in k` folded to the declaration after a delete
/// through `any`, and a class instance pushed into a live `Pt[]` view
/// detached it (each erasure mints the class's method hooks afresh).
///
/// Type preservation, on the same source: the lists keep their element type
/// (the slot holds the live view `into_live_smelt_unknown`, not a rebuilt
/// copy), and `in` on a live record asks its cell (`smelt_live_has`).
#[test]
fn any_slot_identity() -> TestResult {
    let name = "any_slot_identity";
    verify_node_parity(name)?;
    let (_, project) = build_fixture(name, &[])?;
    let program = fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    for typed in [
        "replace_first(SmeltList::clone(&pts).into_live_smelt_unknown())",
        "erased = SmeltList::clone(&classes).into_live_smelt_unknown()",
        "smelt_live_has(::std::rc::Rc::as_ptr(&k.0) as *const () as usize, \"label\", true)",
        "smelt_live_has(::std::rc::Rc::as_ptr(&k.0) as *const () as usize, \"extra\", false)",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}` in the generated program"),
        )?;
    }
    ensure(
        !program.contains(".clone().into_smelt_unknown_with("),
        "a typed container is copied at an erased slot",
    )
}

/// A value's last read moves it instead of copying it, and no read that only
/// looks final moves: a loop back-edge, a closure capture read by later calls,
/// a `finally` block, a `catch` reached when a call that redefines its own
/// argument throws (`xs = grow(xs)`), a generator resumed by `throw()` into a
/// `catch`, reads around `await`, short-circuit operands, switch fallthrough,
/// aliases through a field and an element, `this`, and narrowed optionals.
/// A wrong move is a use-after-move compile error or a changed line here.
#[test]
fn move_on_last_use() -> TestResult {
    verify_node_parity("move_on_last_use")
}

/// A list the function's own frame owns is a plain `Vec<T>`, built into the
/// shared array only where a move hands it out; every list another name, a
/// closure, a container, a callee or a kept handle can observe stays a
/// `SmeltList<T>`. Behaviour matches Node on each of those observers: a second
/// live name, a capturing closure, `===` identity, a store before a push, a
/// mutating callee, a callee that keeps the list it returns, a fresh call
/// result, a slice, a returned list the caller grows, a hand-off on one path
/// only, rows handed off into index slots, and a write past the end.
///
/// Types, on the same source: the owned accumulators are declared `Vec<f64>` /
/// `Vec<SmeltList<f64>>` and handed off as `SmeltList::from(..)`; the observed
/// lists keep `SmeltList<f64>`.
///
/// Planted defects (recorded in the commit): treating a copied operand as a
/// hand-off, and a summary answering "returns a fresh list" for a callee that
/// keeps its result, each make this test fail on Node parity.
#[test]
fn list_vec_lowering() -> TestResult {
    let name = "list_vec_lowering";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for (function, owned) in [
        ("partition_even", "let mut yes: Vec<f64> = Vec::new();"),
        (
            "partition_even",
            "(SmeltList::from(yes), SmeltList::from(no))",
        ),
        ("chunk_by", "let mut out: Vec<SmeltList<f64>> = Vec::new();"),
        ("chunk_by", "let mut cur: Vec<f64> = Vec::new();"),
        ("chunk_by", "SmeltList::from(cur)"),
        ("sum_squares", "let mut sq: Vec<f64> = Vec::new();"),
        ("make_fresh", "return SmeltList::from(xs);"),
        ("use_fresh", "let mut f: Vec<f64>;"),
        ("sliced", "let mut head: Vec<f64> ="),
        ("maybe_early", "let mut a: Vec<f64> = vec![1.0];"),
        ("rows_by_index", "out: Vec<SmeltList<f64>>"),
        ("grown_by_write", "let mut g: Vec<f64> = Vec::new();"),
    ] {
        ensure(
            generated_fn(&program, function)?.contains(owned),
            format!("`{function}` does not contain `{owned}`"),
        )?;
    }
    for (function, binding) in [
        ("two_names", "a"),
        ("captured", "a"),
        ("identity", "a"),
        ("stored_then_mutated", "a"),
        ("lent_to_mutator", "a"),
        ("make_tracked", "xs"),
        ("use_tracked", "t"),
    ] {
        let body = generated_fn(&program, function)?;
        ensure(
            body.contains("SmeltList<f64>") && !body.contains(&format!("{binding}: Vec<f64>")),
            format!("`{function}` should keep `{binding}` a `SmeltList<f64>`"),
        )?;
    }
    Ok(())
}

/// Reads every generated Rust source of a built fixture as one string.
fn generated_program(name: &str) -> TestResult<String> {
    let (_, project) = build_fixture(name, &[])?;
    Ok(fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n"))
}

/// An arrow-valued class field that nothing in the program writes lowers as a
/// method (decision F, `docs/design/decisions-2026-12.md`): calls, value
/// reads that keep `this` (free, `.bind`, stored, passed), identity that is
/// stable per instance and distinct across instances, and the erased view
/// (`Object.keys`/`entries`, `JSON.stringify`, `in`, `hasOwnProperty`,
/// spread, `any`) all match Node, inherited fields included.
///
/// Type preservation, on the same source: the generic arrow becomes a generic
/// method (`json<T>`), a contextually typed one keeps its parameter types
/// (`header`), and a value read takes the instance's identity token.
#[test]
fn arrow_fields_as_own_methods() -> TestResult {
    let name = "arrow_fields_as_own_methods";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for typed in [
        "fn json<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(&self, value: T, code: Option<f64>) -> JsString",
        "fn header(&self, name: JsString, value: Option<JsString>) -> ()",
        "fn shout(&self, s: JsString) -> JsString",
        "smelt_own_method_identity(",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}` in the generated program"),
        )?;
    }
    ensure(
        !program.contains("json: ::std::rc::Rc<dyn Fn"),
        "an unwritten arrow field stayed a stored closure",
    )
}

/// An arrow-valued field that something writes, or might write through a
/// view the analysis cannot follow (a typed alias, `any`, a `keyof` key, an
/// instance laundered through `unknown`, a callback whose parameter is `any`,
/// a call through `Function`), and one typed by a generic contextual
/// signature, stays a field (decision F). The output matches Node; the
/// generated program keeps each as a stored closure.
#[test]
fn arrow_fields_written_stay_fields() -> TestResult {
    let name = "arrow_fields_written_stay_fields";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for field in ["greet", "run", "go", "respond", "emit", "act", "fire"] {
        let stored = format!("    {field}: ::std::rc::Rc<dyn Fn(");
        ensure(
            program.contains(&stored),
            format!("`{field}` is no longer a stored closure field"),
        )?;
    }
    Ok(())
}

/// A generic method or function whose body erases a value that is not its
/// type parameter (`as any` on a reply it builds, a metadata literal) keeps
/// the parameter generic, and `JSON.stringify(object: T)` writes `T` through
/// its own typed writer: `JSON.stringify` of a `T` is the `IntoSmeltUnknown`
/// boundary every lifted parameter carries, not an inspection, and a return
/// type that mentions `T` only inside a type Rust renders as the carrier (an
/// intersection alias the program does not define) rebuilds no `T`.
///
/// Behaviour: every reply, the open-shape records (a property added,
/// deleted, or retyped through an `any` view) included, matches Node.
/// Types: `json` and `describe` are generic, each `c.json(..)` call passes
/// its argument typed (the receiver's class arguments default to `any`,
/// which the method's signature never spells), and a live record writes its
/// fields from its cell unless a view opened its shape.
#[test]
fn generic_method_unrelated_erasure() -> TestResult {
    let name = "generic_method_unrelated_erasure";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for typed in [
        "fn json<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(&self, object: T, status: Option<f64>)",
        "fn describe<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T, note: JsString)",
        "if smelt_live_is_open(&self.0) { return smelt_json_write_erased(",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}` in the generated program"),
        )?;
    }
    let erasing_calls: Vec<&str> = program
        .lines()
        .filter(|line| line.contains(".json(") && line.contains("smelt_unknown()"))
        .collect();
    ensure(
        erasing_calls.is_empty(),
        format!("a `c.json(..)` call erases its argument: {erasing_calls:#?}"),
    )
}

/// The negative side of [`generic_method_unrelated_erasure`]: an erased
/// value that flows into a `T` slot (recovered as the caller's `T`, returned
/// at a type that structures `T`, or at `T | null`, where `null` must stay
/// `null`), and a class parameter the method's own signature spells on an
/// `any`-typed receiver, all still print what Node prints.
#[test]
fn generic_erased_flows_into_type_param() -> TestResult {
    verify_node_parity("generic_erased_flows_into_type_param")
}

/// A generic function whose return is a union holding its type parameter
/// (`pick<T>(..): T | string`), called with typed and with erased (`any`,
/// `unknown`, JSON) arguments, and filled from an erased value in its body.
///
/// Behaviour: every call prints what Node prints. A call whose callee
/// renders its `T` arm as the carrier (a demoted callee, or `T` bound to the
/// carrier) used to `unreachable!("union guard selected an excluded
/// member")`: the result conversion read that arm as one the program
/// narrowed away. It now routes the arm's value by its run-time tag
/// (`project_union_value`, `call_arm_erased_ty`).
/// Types: an `any`/`unknown` argument instantiates `T = SmeltUnknown` at its
/// own call instead of demoting the definition, so each typed caller keeps
/// `T` typed (`pick(5.0, ..)`), and a body that recovers an erased value at
/// `T | string` keeps `T` too (`whole_erased_slot`).
#[test]
fn generic_union_return_erased_arg() -> TestResult {
    let name = "generic_union_return_erased_arg";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for typed in [
        "fn pick<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(x: T, d: JsString) -> SmeltUnion",
        "fn or_text<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: &T, raw: &JsString)",
        "fn id<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(x: T) -> T",
        "pick(5.0, smelt_text!(\"dflt\").clone())",
        "or_text(&5.0, smelt_text!(\"0\"))",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}` in the generated program"),
        )?;
    }
    Ok(())
}

/// A sync-or-async function (`Promise<T> | T`, either arm order) lowers to
/// the generated generic enum over `T` (`SmeltUnionN<T> { M0(T),
/// M1(SmeltFuture<T>) }`), the north star's generated-enum rung: no single
/// concrete type holds both arms, and the enum keeps `T` typed.
///
/// Behaviour: awaited and inspected-without-awaiting callers (`instanceof
/// Promise`), typed and erased (`any`, `unknown`) arguments, all print what
/// Node prints. Recovering the enum from the carrier asks its tagged arm
/// (`Promise`) first and leaves the untagged `T` arm as the fallback
/// (`union_recovery_order`), and the promise arm recovers through
/// `SmeltFromUnknown for SmeltFuture<T>` (the runtime's `from_erased`).
/// Types: both functions stay generic.
#[test]
fn sync_or_async_union() -> TestResult {
    let name = "sync_or_async_union";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for typed in [
        "fn maybe_async<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T, delay: bool) -> SmeltUnion",
        "fn value_first<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T, delay: bool) -> SmeltUnion",
        "M1(SmeltFuture<T>)",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}` in the generated program"),
        )?;
    }
    Ok(())
}

/// The permissive direction of `type_param_reaches_rust` (#645 could not
/// check it while a union return crashed its call sites): a union return that
/// structures `T` (`T[] | string`) is one Rust reads `T` in, so a body that
/// erases an unrelated value still returns its own list typed, and the
/// caller's push shows through the list it passed.
#[test]
fn union_return_reaches_rust() -> TestResult {
    let name = "union_return_reaches_rust";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let typed = "fn list_or_note<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(items: SmeltList<T>, raw: &JsString)";
    ensure(
        program.contains(typed),
        format!("missing `{typed}` in the generated program"),
    )
}

/// The return type the generated program gives function `name`: the text
/// after the last `->` of its `fn name(..)`/`fn name<..>(..)` header line.
fn generated_return_type<'p>(program: &'p str, name: &str) -> TestResult<&'p str> {
    let header = program
        .lines()
        .find(|line| {
            let trimmed = line.trim_start();
            trimmed
                .strip_prefix("pub(crate) ")
                .unwrap_or(trimmed)
                .strip_prefix("fn ")
                .and_then(|rest| rest.strip_prefix(name))
                .is_some_and(|rest| rest.starts_with('(') || rest.starts_with('<'))
        })
        .ok_or_else(|| format!("no `fn {name}` in the generated program"))?;
    let (_, returned) = header
        .rsplit_once("->")
        .ok_or_else(|| format!("`fn {name}` declares no return type: {header}"))?;
    Ok(returned.trim().trim_end_matches('{').trim())
}

/// A class intersected with a type-only brand that the program never reads
/// lowers to the class (decision G, `docs/design/decisions-2026-12.md`):
/// a program class (`Reply & Branded<T>`) and a modeled host class behind an
/// alias (`JsonResponse<T> = Response & Typed<T>`, hono's shape, which was
/// the erased carrier). Behaviour: method calls, field reads and
/// writes, `instanceof`, `Object.keys`, `JSON.stringify` and a flow into a
/// `Reply[]` slot match Node. Types: each function returns the class itself,
/// not the erased carrier or a record.
#[test]
fn type_only_brand_never_read() -> TestResult {
    let name = "type_only_brand_never_read";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for (function, class) in [("reply", "Reply"), ("respond", "SmeltResponse")] {
        let returned = generated_return_type(&program, function)?;
        ensure(
            returned == class,
            format!("`{function}` returns `{returned}`, expected the class `{class}`"),
        )?;
    }
    Ok(())
}

/// The negative side of [`type_only_brand_never_read`]: once some code reads
/// a brand member (`branded.__payload`, `"__code" in r`), the program-class
/// intersection keeps its fallback lowering, and every read answers what
/// Node answers (`undefined`, `false`): no value carries a brand member.
#[test]
fn type_only_brand_member_read() -> TestResult {
    let name = "type_only_brand_member_read";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let returned = generated_return_type(&program, "reply")?;
    ensure(
        returned != "Reply",
        "`reply` lowered to `Reply` although a brand member is read",
    )
}

/// Decision G through generics and aliases: a brand alias over a type
/// parameter reached through an alias of an alias (`ApiReply<T>` =
/// `JsonReply<T>` = `Reply & Brand<T>`), an interface brand extending
/// another (`Box<T> & Checked<T>`) on a generic class, and the branded value
/// passed to generic and annotated parameters. Behaviour matches Node; each
/// intersection is its class, with the class's own type arguments.
#[test]
fn type_only_brand_generic_alias() -> TestResult {
    let name = "type_only_brand_generic_alias";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for (function, class) in [
        ("json", "Reply"),
        ("boxed", "Box_<T>"),
        ("status_of", "f64"),
    ] {
        let returned = generated_return_type(&program, function)?;
        ensure(
            returned == class,
            format!("`{function}` returns `{returned}`, expected `{class}`"),
        )?;
    }
    ensure(
        program.contains("fn status_of(reply: &Reply)"),
        "`JsonReply<T>` as a parameter type is not the class `Reply`",
    )
}

/// Module-level constants the source builds once (a `Set` and an array of
/// literals, `RegExp` literals) are one object per program: a push through a
/// callee is seen by the next read, and a `/g` pattern's `lastIndex` carries
/// across calls (`test` answers true, false, true; an `exec` loop ends). A
/// regex literal consumed by `test` without `g`/`y` is built once too.
/// Behaviour matches Node. Types: the array and the patterns are typed
/// thread-local slots (`SmeltList<JsString>`, `SmeltRegExp`), the set is a
/// constant table, and no function rebuilds the set or a pattern per call.
#[test]
fn module_const_slots() -> TestResult {
    let name = "module_const_slots";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for slot_ty in [
        // A set that is only asked for a member is a `match`.
        "struct SmeltTable_SMELT_IDENTITY__SEPARATORS_1",
        "RefCell<SmeltList<JsString>>",
        "RefCell<SmeltRegExp>",
    ] {
        ensure(
            program.contains(slot_ty),
            format!("no module slot of type `{slot_ty}`"),
        )?;
    }
    let split_words = program
        .split("fn split_words")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .ok_or("no `split_words` in the generated program")?;
    for rebuilt in ["SmeltPrimSet::from(", "SmeltRegExp::new(", "smelt_regex!("] {
        ensure(
            !split_words.contains(rebuilt),
            format!("`split_words` still builds `{rebuilt}..)` per call"),
        )?;
    }
    Ok(())
}

/// A call whose callee is settled by its arguments reads a module constant as
/// it reads a `const` local. Behaviour matches Node for a constant pushed to
/// before the call, a binding reassigned directly or by a destructuring inside
/// a closure, and one whose initializer prints.
/// Types: since overload bodies are instantiated at the checker's resolved
/// signature (#684), every reader calls the overload's own body, generic since
/// a list of callbacks keeps `T` (#710), which reads its arguments when it
/// runs; none calls the erased dispatcher, and none copies the list to adapt
/// its callbacks.
#[test]
fn static_call_constant_slots() -> TestResult {
    let name = "static_call_constant_slots";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for reader in [
        "read_constant",
        "read_pushed",
        "read_assigned",
        "read_destructured",
        "read_computed",
    ] {
        let body = generated_fn_body(&program, reader)?;
        ensure(
            body.matches("any_pass_overload_0(").count() == 2
                && !body.contains("smelt_slot_adapted")
                && !body.contains("any_pass(")
                && !body.contains("SmeltList<SmeltUnknown>"),
            format!("`{reader}` should call the typed instance twice\n{body}"),
        )?;
    }
    Ok(())
}

/// A callback that changes the list it walks through its last argument, also
/// when the list has no other name (`[1, 2].map((x, i, all) => all.pop())`).
#[test]
fn walked_list_changes() -> TestResult {
    verified_program("walked_list_changes", &[]).map(drop)
}

/// A getter, a conversion or a callback writes the place the value it runs for
/// was read from: no borrow of that place may still be held.
#[test]
fn looked_at_while_written() -> TestResult {
    verified_program("looked_at_while_written", &[]).map(drop)
}

/// A generic function lends a callback its elements. One that only reads them
/// takes the reference; one that assigns, keeps, returns or hands on what it was
/// given has its own copy.
#[test]
fn callback_lent_values() -> TestResult {
    verified_program("callback_lent_values", &[]).map(drop)
}

/// A function that only looks at what it is given, once and for the last time,
/// under every operation that reads a text, a list, a set, a record or an
/// erased value; its callers go on using the same value.
#[test]
fn values_looked_at_last() -> TestResult {
    verified_program("values_looked_at_last", &[]).map(drop)
}

/// The last use of a value whose contents make the result takes the value: a
/// conditional's chosen arm, `concat`, `slice`, `[...xs]`, `a + b` and the values
/// of a set. Its caller copies when it goes on using the value. An operation that
/// only reads what it is given borrows it. Defect it stands for: a temporary was
/// declared a reference, which the emitter does not write, so the last use
/// copied.
#[test]
fn last_uses_take_the_value() -> TestResult {
    let program = verified_program("last_uses_take_the_value", &[])?;
    for (name, given) in [
        ("chosen", "data"),
        ("joined", "left"),
        ("joined", "right"),
        ("tail", "items"),
        ("copied", "items"),
        ("longer", "text"),
        ("members", "found"),
    ] {
        let body = generated_fn_body(&program, name)?;
        ensure(
            body.contains(&format!("{given}: "))
                && !body.contains(&format!("{given}: &"))
                && !body.contains(&format!("{given}.clone()")),
            format!("`{name}` does not take `{given}`:\n{body}"),
        )?;
    }
    ensure(
        generated_fn_body(&program, "held")?.contains("found: &"),
        "the values of a map of texts are read where they are",
    )
}

/// A function value handed on for the last time leaves its variable, whichever
/// way it goes, and stays the same function; texts are compared where they are.
#[test]
fn functions_at_their_last_use() -> TestResult {
    let program = verified_program("functions_at_their_last_use", &[])?;
    for name in ["returned", "listed", "kept", "find", "same"] {
        let body = generated_fn_body(&program, name)?;
        ensure(
            !body.contains("step.clone()")
                && !body.contains("add.clone()")
                && !body.contains("country.clone() =="),
            format!("`{name}` copies what it could take:\n{body}"),
        )?;
    }
    Ok(())
}

/// A value of a type parameter answers whether it is `null` or `undefined` where it
/// is, whichever way the test is written. Defect it stands for: the test by tag
/// converted a copy, so a function that only asks made one for each question.
#[test]
fn absence_asked_by_tag() -> TestResult {
    let program = verified_program("absence_asked_by_tag", &[])?;
    let body = generated_fn_body(&program, "rank_any")?;
    ensure(
        !body.contains("value.clone()"),
        format!("`rank_any` copies what it asks:\n{body}"),
    )
}

/// A typed list is a reference value: `===`, `Object.is` and Map/Set/WeakMap
/// keys compare which array, so an alias, a value read back from a container
/// and one round-tripped through `unknown`/`any`/a generic is the same array,
/// while a copy (`slice`, spread, `map`) or an equal-content chunk is not.
#[test]
fn typed_list_identity() -> TestResult {
    verify_node_parity("typed_list_identity")
}

/// A new array built from an array read for the last time (`[...a, x]`,
/// `a.concat(b)`, `a.slice(i)`, `a.with(i, v)`) matches Node whether the
/// source is still reachable through another name (a binding, an object
/// field, a closure, a `Map` value, an outer array, an `unknown[]` view) or
/// not, and is a new identity either way.
///
/// The generated program takes the source's buffer over at those last reads
/// (`into_owned_vec`, which moves the elements only when no other handle holds
/// them): `appendAll`'s accumulator and `shiftLeft`'s two slices are built in
/// place. Planted defect (Dec 11): `into_owned_vec` taking the elements
/// without the uniqueness check printed the aliased lines wrong
/// (`alias`, `holder.list`, the `Map` value, `outer[0]` emptied or grown).
#[test]
fn list_reuse_last_use() -> TestResult {
    let name = "list_reuse_last_use";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for function in ["fn append_all", "fn shift_left"] {
        let body = program
            .split(function)
            .nth(1)
            .and_then(|rest| rest.split("\n}\n").next())
            .ok_or_else(|| format!("no `{function}` in the generated program"))?;
        ensure(
            body.contains(".into_owned_vec()"),
            format!("`{function}` copies an array read for the last time:\n{body}"),
        )?;
    }
    Ok(())
}

/// `list_ascending_fill`: a length allocation (`Array(n)`, `new Array(n)`)
/// whose every slot a counting loop writes in order before any read is built
/// by reserving and pushing, and agrees with Node; an allocation read in the
/// loop (directly, through a closure, or by a `catch` after a throw), or one
/// whose loop skips (`continue`) or leaves (`break`) a slot, keeps its holes,
/// which Node prints as `undefined`. Also covers list stores that overwrite,
/// append at the end and leave a gap.
#[test]
fn list_ascending_fill() -> TestResult {
    let name = "list_ascending_fill";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let body_of = |function: &str| -> TestResult<String> {
        program
            .split(&format!("fn {function}"))
            .nth(1)
            .and_then(|rest| rest.split("\n}\n").next())
            .map(str::to_owned)
            .ok_or_else(|| format!("no `{function}` in the generated program").into())
    };
    for filled in ["chunk", "squares", "grid"] {
        let body = body_of(filled)?;
        ensure(
            body.contains("Vec::with_capacity(") && !body.contains("smelt_array_from_length"),
            format!("`{filled}` still materialises the holes it overwrites:\n{body}"),
        )?;
    }
    for observed in [
        "peeks_ahead",
        "skips_odd",
        "stops_early",
        "read_by_closure",
        "caught_midway",
    ] {
        let body = body_of(observed)?;
        ensure(
            body.contains("smelt_array_from_length") && !body.contains("Vec::with_capacity("),
            format!("`{observed}` lost holes a read can see:\n{body}"),
        )?;
    }
    Ok(())
}

/// Fails unless the struct the local `name` is declared at stores just `fields`.
fn ensure_local_stores(program: &str, name: &str, fields: &str) -> TestResult {
    let declared = [format!("let {name}: "), format!("let mut {name}: ")];
    let ty = program
        .lines()
        .find_map(|line| {
            declared
                .iter()
                .find_map(|prefix| line.trim_start().strip_prefix(prefix))
        })
        .and_then(|rest| rest.split([';', ' ']).next())
        .ok_or_else(|| format!("no local `{name}` in the generated program"))?;
    ensure_stores(program, ty, fields)
}

/// The body of the generated function `name`, up to its closing brace.
fn generated_fn_body<'a>(program: &'a str, name: &str) -> Result<&'a str, String> {
    program
        .split(&format!("fn {name}"))
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .ok_or_else(|| format!("no `{name}` in the generated program"))
}

/// A list element handed by reference to a callback that writes the list it
/// is reading (push, overwrite, pop through the array it is handed, a push
/// through a caller's captured alias) prints what Node prints: the callback
/// sees the element JavaScript read, and the loop sees every write. On main
/// this panicked "already borrowed": the read held the list's `RefCell` borrow
/// across the callback.
///
/// Types and forms: a loop some caller hands a writing callback copies its
/// element in a block that ends the borrow first (`let smelt_element`); a loop
/// every caller hands a non-writing callback looks at the element in place
/// (`&items.borrow()[i]`), the `&T` its generic callback takes, with no copy.
#[test]
fn list_element_callback_mutation() -> TestResult {
    let name = "list_element_callback_mutation";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for released in ["sum_by", "count_where", "sum_through_alias"] {
        let body = generated_fn_body(&program, released)?;
        ensure(
            body.contains("let smelt_element") && !body.contains(".element_ref("),
            format!("`{released}` holds the list's borrow across its callback:\n{body}"),
        )?;
    }
    let pure = generated_fn_body(&program, "sum_pure")?;
    ensure(
        pure.contains("(&items.borrow()[i]") && !pure.contains(".clone"),
        format!("`sum_pure` copies its element instead of borrowing it:\n{pure}"),
    )?;
    Ok(())
}

/// A frame clears the receiver its call was given only when such a call can
/// enter it and a call it makes without supplying one may reach a reader of
/// `this` (`smelt_mir::this_channel`). A frame whose calls all reach frames
/// that clear for themselves (`viaRelay`), and a leaf, start with no prologue,
/// and every reader still sees `undefined` from a plain call.
#[test]
fn receiver_channel_elision() -> TestResult {
    let name = "receiver_channel_elision";
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &[])?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &expected, name)?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    let mut program = String::new();
    for entry in fs::read_dir(project.path().join("dist/src"))? {
        program.push_str(&fs::read_to_string(entry?.path())?);
    }
    for discarding in ["relay", "via_callback", "via_map", "via_generic"] {
        ensure(
            generated_fn_body(&program, &format!("{discarding}("))?.contains("smelt_reset_this();"),
            format!("`{discarding}` may reach a reader and must discard the receiver"),
        )?;
    }
    for plain in ["via_relay", "double"] {
        ensure(
            !generated_fn_body(&program, &format!("{plain}("))?.contains("smelt_reset_this();"),
            format!("`{plain}` reaches no reader and needs no prologue"),
        )?;
    }
    Ok(())
}

/// A local bound to a list element (`const item = items[i]`) prints what Node
/// prints whether or not the list is written while the local lives: the
/// local keeps naming the element it read.
///
/// Types and forms: a local every use of which only looks at the value, over
/// a list nothing writes while it lives, is a `Ref<'_, T>` view of
/// the slot (`countBy`, `weightedTotal`: no element copy); a local whose list a
/// callback pushes to (`labelAll`) or whose own slot is overwritten
/// (`rotateNames`) while it lives keeps its copy; one that is kept on some paths
/// only (`keepPositive`) is copied where it is kept.
#[test]
fn list_element_local_view() -> TestResult {
    let name = "list_element_local_view";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for (viewed, list) in [("count_by", "arr"), ("weighted_total", "items")] {
        let body = generated_fn_body(&program, viewed)?;
        ensure(
            body.contains(&format!(
                "for (i, item) in {list}.borrow().iter().enumerate()"
            )) && !body.contains(".cloned()")
                && !body.contains("item.clone()"),
            format!("canonical traversal must borrow its slots:\n{body}"),
        )?;
    }
    for viewed in ["count_suffix", "weighted_suffix"] {
        let body = generated_fn_body(&program, viewed)?;
        ensure(
            body.contains("item: ::std::cell::Ref<'_,")
                && body.contains("::std::cell::Ref::map(")
                && !body.contains(".cloned()"),
            format!("`{viewed}` copies its element local instead of viewing it:\n{body}"),
        )?;
    }
    let kept = generated_fn_body(&program, "keep_positive")?;
    ensure(
        kept.contains("in items.borrow().iter().enumerate()")
            && kept.matches(".clone()").count() == 1
            && kept
                .lines()
                .any(|line| line.contains("push") && line.contains(".clone()")),
        format!("only the push should copy an item:\n{kept}"),
    )?;
    for copied in ["label_all", "rotate_names"] {
        let body = generated_fn_body(&program, copied)?;
        ensure(
            !body.contains("SmeltElementRef")
                && !body.contains("item: ::std::cell::Ref<")
                && !body.contains(".iter().enumerate()"),
            format!("`{copied}` views an element its list may lose meanwhile:\n{body}"),
        )?;
    }
    Ok(())
}

/// Set construction keeps the caller's element type and observes first
/// occurrences, `SameValueZero`, and mutations through any handle.
#[test]
fn list_to_set_index() -> TestResult {
    let name = "list_to_set_index";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let collect = generated_fn_body(&program, "collect<")?;
    let snapshot = generated_fn_body(&program, "snapshot<")?;
    ensure(
        snapshot.contains("set.into_iter()")
            && collect.contains("SmeltJsSet::from_slice(")
            && program.contains("SmeltJsSet<f64>")
            && collect.contains("SmeltJsSet<T>"),
        "list-to-set construction lost the concrete or generic element type".to_owned(),
    )
}

/// Callback order, indices, the original array, repeated NaN keys and insertion
/// order must agree with Node. The shorter callback forwards a different key
/// parameter through a second generic function without rebuilding the rows.
#[test]
fn map_callback_pipeline() -> TestResult {
    let name = "map_callback_pipeline";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let first = generated_fn_body(&program, "first_by<")?;
    let forward = generated_fn_body(&program, "by_group<")?;
    ensure(
        first.contains("for (i, row) in rows.borrow().iter().enumerate()")
            && first.contains("seen.into_values()")
            && first.matches(".clone()").count() == 1
            && first
                .lines()
                .any(|line| line.contains(".insert(") && line.contains(".clone()"))
            && program.contains("&|closure_arg_0: &Row|"),
        format!("only map insertion should own a row:\n{first}"),
    )?;
    ensure(
        first.contains("SmeltJsMap<K, T>")
            && first.contains("Fn(&T, f64, &SmeltList<T>) -> K")
            && forward.contains("G: SmeltKey")
            && forward.contains("Fn(&T) -> G")
            && forward.contains("first_by(rows,")
            && program.contains("SmeltList<Row>")
            && program.contains("smelt_arg0: &Row")
            && !first.contains("SmeltList<SmeltUnknown>")
            && !forward.contains("into_smelt_unknown"),
        "map callback pipeline lost its record or callback result type".to_owned(),
    )
}

/// Snapshot the original element before a callback replaces it, and keep
/// Map aliases alive across a last-use projection through another handle.
#[test]
fn map_row_ownership() -> TestResult {
    let name = "map_row_ownership";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let remember = generated_fn_body(&program, "remember<")?;
    let snapshot = generated_fn_body(&program, "snapshot(")?;
    ensure(
        remember.contains("SmeltJsMap<f64, T>")
            && !remember.contains(".element_ref(")
            && !remember.contains(".iter().enumerate()")
            && snapshot.contains("SmeltJsMap<f64, Entry>")
            && snapshot.contains("values.into_values()"),
        "a writing callback needs an owned row and the map snapshot must stay typed".to_owned(),
    )
}

/// Fresh map values inherit the declared record shape. Chaining preserves
/// key/value evaluation order and a later read observes the same mutable seat.
#[test]
fn map_value_context() -> TestResult {
    let name = "map_value_context";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let fill = generated_fn_body(&program, "fill(")?;
    ensure(
        fill.contains("SmeltJsMap<f64, Seat>")
            && fill.matches("SeatInner {").count() == 2
            && !fill.contains("SmeltUnknown")
            && !fill.contains("SmeltRecord"),
        format!("inline map values should be built as Seat directly:\n{fill}"),
    )
}

/// Array decoding can construct the tagged records directly. Duplicate and
/// extra keys still observe the ordinary JSON semantics. Narrowing to read
/// the measurement or the remaining tags borrows the concrete enum.
#[test]
fn telemetry_batch() -> TestResult {
    let name = "telemetry_batch";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let tally = generated_fn_body(&program, "tally(")?;
    let changing = generated_fn_body(&program, "changing(")?;
    ensure(
        changing.contains("drop(reading);\n    _smelt_tmp_8 = replace();")
            && changing.contains("_smelt_tmp_9 = match reading_1 {")
            && !changing.contains("readings.borrow().iter()"),
        format!("the subscriber can replace a slot through an alias:\n{changing}"),
    )?;
    ensure(
        program.contains("SmeltJsonReader::try_records(")
            && tally.contains("SmeltList<SmeltUnion")
            && tally.contains("readings.borrow().iter().enumerate()")
            && tally.contains("match &(*reading)")
            && !tally.contains(".cloned()")
            && !tally.contains("(*reading)).clone()")
            && tally.contains("=> smelt_union_arm.value,")
            && !tally.contains("reading.clone()")
            && !tally.contains("SmeltUnknown"),
        format!("read primitive fields through the tagged record:\n{tally}"),
    )
}

/// Reading a record by a key nothing proves present gives `undefined` when the
/// key is missing, whatever the checker's type says. Every form of the read
/// prints what Node prints, for a record that is typed in Rust and for one a
/// library-shaped overload erases, with the key present and missing.
///
/// Type preservation, on the same source: the binding is `Option<Product>` in
/// both, never the erased value, and its test is a presence test, not a
/// constant.
///
/// Planted defect (Dec 17): casting the erased read to the checker's `Product`
/// again in `checker_typed_erased_binding` makes `erased constGuard missing`
/// throw instead of printing `-1`; `missing_record_key_text` fails with it too.
#[test]
fn missing_record_key() -> TestResult {
    let name = "missing_record_key";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for record in ["typed", "erased"] {
        for form in [
            "const_guard",
            "const_loose",
            "plain",
            "destr",
            "destr_plain",
            "param",
            "let",
            "reassign",
            "reassign_b",
            "chain_bound",
            "truthy",
            "not_truthy",
            "bang_guard",
            "typeof",
            "pass_bound",
            "dotted_bound",
            "closure",
        ] {
            let body = generated_fn_body(&program, &format!("{record}_{form}("))?;
            ensure(
                body.contains("p: Option<Product>"),
                format!("`{record}_{form}` must bind `Option<Product>`:\n{body}"),
            )?;
        }
        let guard = generated_fn_body(&program, &format!("{record}_const_guard("))?;
        ensure(
            guard.contains("= p.is_none();"),
            format!("the comparison with `undefined` must test presence:\n{guard}"),
        )?;
        let plain = generated_fn_body(&program, &format!("{record}_plain("))?;
        ensure(
            plain.contains("smelt_throw_absent(\"Cannot read properties of undefined"),
            format!("a member of an absent value throws JavaScript's error:\n{plain}"),
        )?;
    }
    Ok(())
}

/// Writes, arithmetic, calls, iteration, spreads, class fields and `try` over
/// record reads whose key may be missing match Node.
///
/// Reads that are not such lookups keep their type: an element of an array or
/// a string (in range here; an out-of-range one is an open decision) and a key
/// the record's type lists.
#[test]
fn missing_record_key_uses() -> TestResult {
    let name = "missing_record_key_uses";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let element = generated_fn_body(&program, "arr(")?;
    ensure(
        element.contains("let x: f64 = xs.get("),
        format!("an array element keeps its type:\n{element}"),
    )?;
    let listed = generated_fn_body(&program, "fixed_key(")?;
    ensure(
        listed.contains("let v: f64"),
        format!("a key the record's type lists keeps its type:\n{listed}"),
    )
}

/// The text of a record read whose key may be missing matches Node for every
/// kind of value, and so do the same reads made by nested, defaulted and
/// parameter patterns. A field a type declares as required keeps its type when
/// a pattern takes it.
#[test]
fn missing_record_key_text() -> TestResult {
    let name = "missing_record_key_text";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let declared = generated_fn_body(&program, "declared(")?;
    ensure(
        !declared.contains("Option<") && !declared.contains("smelt_throw_absent"),
        format!("a declared field is always present:\n{declared}"),
    )
}

/// The value of a record read whose key may be missing keeps its absence
/// through `||`, `??`, a ternary and a callback's result, and a missing
/// function or object throws JavaScript's `TypeError` where it is used.
#[test]
fn missing_record_key_flow() -> TestResult {
    let name = "missing_record_key_flow";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for function in ["or_p(", "or_pt(", "nc_p(", "tern("] {
        let body = generated_fn_body(&program, function)?;
        ensure(
            body.contains("p: Option<P>"),
            format!("`{function}..)` must bind `Option<P>`:\n{body}"),
        )?;
    }
    Ok(())
}

/// A record read whose key may be missing, where the value itself may be
/// `null`: the missing key is `undefined` and not `null`, and a loose
/// comparison with either holds for both.
///
/// Planted defect (Dec 17): a loose comparison of an object with `null` made
/// strict again in `loose_equality_op` prints `zz false` for `p == null`.
#[test]
fn missing_record_key_nullable() -> TestResult {
    let name = "missing_record_key_nullable";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    let loose = generated_fn_body(&program, "loose(")?;
    ensure(
        loose.contains("p: Option<Option<P>>"),
        format!("a missing key and a `null` value are two absences:\n{loose}"),
    )
}

/// A record read whose key may be missing, where the value is a union: a
/// `typeof` test picks an arm of the typed union, and its truth is the arm's.
#[test]
fn missing_record_key_unions() -> TestResult {
    let name = "missing_record_key_unions";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for function in ["f1(", "f2(", "f3(", "f4(", "kinds("] {
        let body = generated_fn_body(&program, function)?;
        ensure(
            body.contains("v: Option<SmeltUnion") || body.contains("v: Option<Option<SmeltUnion"),
            format!("`{function}..)` must bind an optional union:\n{body}"),
        )?;
    }
    Ok(())
}

/// `value.constructor` on a statically typed value (a host `Blob`, `File` or
/// `Date`, a program class) reads the class that built it, as on an erased
/// value; it once answered `null` whenever the value had a static type.
#[test]
fn constructor_of_typed_values() -> TestResult {
    let name = "constructor_of_typed_values";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    ensure(
        program.contains("let blob: SmeltBlob") && program.contains("let date: SmeltDate"),
        format!("the receivers keep their static types:\n{program}"),
    )
}

/// An overloaded `partition` reached through a barrel re-export: a boolean
/// callback takes the boolean overload the checker resolves (two typed lists),
/// a type predicate the predicate one, never the predicate overload for a
/// boolean callback (whose first list would be erased).
#[test]
fn overload_through_barrel() -> TestResult {
    let program = verified_program("overload_through_barrel", &["partition.ts", "index.ts"])?;
    for line in [
        "fn split_active(list: &SmeltList<Account>) -> (SmeltList<Account>, SmeltList<Account>)",
        ": (SmeltList<Account>, SmeltList<Account>) = partition(",
        ": (SmeltList<f64>, ",
    ] {
        ensure(
            program.contains(line),
            format!("missing `{line}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// An overload claiming a callable whose returned function produces more than
/// the claimed return (`counter()` answers the number `0` for an empty
/// `bigint[]`): the callable's return widens to the union, as a plain return
/// does, through a tuple literal's elements and through a function returning a
/// function, and each value keeps its own type (`typeof` agrees with Node).
#[test]
fn overload_returned_callable() -> TestResult {
    let program = verified_program("overload_returned_callable", &[])?;
    for line in [
        "fn counter_overload_0() -> ::std::rc::Rc<dyn Fn(&SmeltList<::num_bigint::BigInt>) -> SmeltUnion",
        "fn pairer_overload_0() -> ::std::rc::Rc<dyn Fn(::num_bigint::BigInt) -> SmeltUnion",
        "fn scaler_overload_0() -> ::std::rc::Rc<dyn Fn(f64) -> ::std::rc::Rc<dyn Fn(f64) -> SmeltUnion",
    ] {
        ensure(
            program.contains(line),
            format!("missing `{line}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// A `catch` block is written once per `try`, whatever reaches it: calls,
/// awaits, `throw` statements and panics, in functions, closures, loops
/// (`break`, `continue`, labelled jumps), nested `try`s and `finally`, with a
/// handler that falls through, returns or rethrows. Every failing path still
/// runs the handler with the thrown value, and the code after the `try` runs
/// exactly when Node runs it.
///
/// Planted defects (2026-12-17, each restored after): leaving a failing arm
/// through the outer label (`break 'smelt_catch_N`, which skips the handler)
/// fails on the output; dropping the assignment of the caught value fails the
/// build of the generated crate (E0381).
///
/// The `jumpNames*` functions end each `try` body by assigning a local named
/// `returned`, `breaker`, `continued` or `return_value`, in a function, a
/// closure, a loop body and an async function. Planted defect (2026-12-18,
/// restored after): deciding whether the body steps over its handler from the
/// emitted text (a last line starting with `return`, `break` or `continue`)
/// runs the handler after a successful body in all four, and the output
/// differs from Node.
#[test]
fn catch_written_once() -> TestResult {
    let name = "catch_written_once";
    verify_node_parity(name)?;
    let program = generated_program(name)?;
    for (function, handler) in [
        ("falls_through(", "fallsThrough handler"),
        ("results_escape(", "escape handler"),
        ("retries(", "\"retry\""),
        ("with_finally(", "\"handler\""),
        ("single(", "single handler"),
    ] {
        let body = generated_fn_body(&program, function)?;
        ensure(
            body.matches(handler).count() == 1,
            format!("the handler of `{function}` must be written once:\n{body}"),
        )?;
    }
    Ok(())
}

/// An overload whose parameter is an open bound (`unknown`, an object of
/// methods only) instantiates the implementation at each argument's own type
/// (`docs/design/variadic-callable-generics.md`, "Overload bodies").
///
/// Behaviour, against Node: the bound's methods, `typeof`, `Array.isArray`
/// and a template over numbers, strings, booleans, a list, a bigint and
/// `null`, which keeps the erased implementation (Rust has one absence where
/// `typeof` tells `null` from `undefined`).
///
/// Type preservation, on the same source: each call reaches a body whose
/// parameter is the argument's concrete type.
#[test]
fn overload_open_bounds() -> TestResult {
    let program = verified_program("overload_open_bounds", &[])?;
    for signature in [
        "fn shout_at_0(value: f64, times: f64) -> JsString",
        "fn shout_at_1(value: JsString, times: f64) -> JsString",
        "fn kind_at_0(value: f64, loud: bool) -> JsString",
        "fn kind_at_3(value: &::num_bigint::BigInt, loud: bool) -> JsString",
        "fn twice_at_2(value: bool, join: &JsString) -> JsString",
        "fn twice_at_3(value: &SmeltList<f64>, join: &JsString) -> JsString",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// A record nested four deep (`Tree` -> `Trunk` -> `Branch` -> `Leaf`),
/// converted from an erased value (`JSON.parse` held as `unknown`, and an
/// object literal held as `unknown`) at one `as Tree`, prints what Node
/// prints, and each level converts through its own record's hoisted helper:
/// the `Tree` helper calls the `Trunk` helper, which calls the `Branch`
/// helper, which calls the `Leaf` helper, and none builds the inner record
/// inline. Planted defect (2026-12-18, restored after): hoisting only the
/// outermost conversion (`record_conversion_stack` empty) inlines `Trunk`,
/// `Branch` and `Leaf` into the `Tree` helper, and the helper check fails.
#[test]
fn nested_record_helpers() -> TestResult {
    let program = verified_program("nested_record_helpers", &[])?;
    let helper = |record: &str| -> TestResult<(String, String)> {
        let line = program
            .lines()
            .find(|line| {
                line.starts_with("fn __smelt_from_unknown_record_")
                    && line.ends_with(&format!("(smelt_value: SmeltUnknown) -> {record} {{"))
            })
            .ok_or_else(|| format!("no conversion helper for `{record}`"))?;
        let name = line
            .trim_start_matches("fn ")
            .split('(')
            .next()
            .unwrap_or_default()
            .to_owned();
        Ok((
            name.clone(),
            generated_fn_body(&program, &format!("{name}("))?.to_owned(),
        ))
    };
    let (_, tree) = helper("Tree")?;
    let (trunk_call, trunk) = helper("Trunk")?;
    let (branch_call, branch) = helper("Branch")?;
    let (leaf_call, _) = helper("Leaf")?;
    for (outer, body, inner_call, inner) in [
        ("Tree", tree, trunk_call, "Trunk"),
        ("Trunk", trunk, branch_call, "Branch"),
        ("Branch", branch, leaf_call, "Leaf"),
    ] {
        ensure(
            body.contains(&format!("{inner_call}(")),
            format!("`{outer}`'s conversion must call `{inner}`'s helper `{inner_call}`:\n{body}"),
        )?;
        ensure(
            !body.contains(&format!("{inner} {{")),
            format!("`{outer}`'s conversion must not build `{inner}` inline:\n{body}"),
        )?;
    }
    Ok(())
}

/// A generic function Rust cannot infer a type parameter of from the
/// arguments (`S`, named only by the predicate's claim and the return) is
/// instantiated at the types the checker resolves each call to, written as a
/// declaration, a `const` arrow or a `const` function expression alike; and a
/// parameter of a predicate function type narrows its argument where a call of
/// it answers `true`, as a named predicate does.
///
/// Behaviour, against Node: the kept and rest lists, the first and last
/// matches, `undefined` where nothing matches. Type preservation, on the same
/// source: each call reaches a body at its own types (`S` is `string` for a
/// `string | number` list), and an inferable generic constant stays generic.
#[test]
fn generic_function_instances() -> TestResult {
    let program = verified_program("generic_function_instances", &[])?;
    for signature in [
        "fn partition_by_at_0(data: &SmeltList<SmeltUnion2>, predicate: &dyn Fn(SmeltUnion2, f64) -> bool) -> (SmeltList<JsString>, SmeltList<SmeltUnion2>)",
        "fn partition_by_at_1(data: &SmeltList<f64>, predicate: &dyn Fn(f64, f64) -> bool) -> (SmeltList<f64>, SmeltList<f64>)",
        "fn first_of_at_0(data: &SmeltList<SmeltUnion2>, predicate: &dyn Fn(SmeltUnion2) -> bool) -> Option<JsString>",
        "fn last_of_at_0(data: &SmeltList<SmeltUnion2>, predicate: &dyn Fn(SmeltUnion2) -> bool) -> Option<JsString>",
        "fn last_of_at_1(data: &SmeltList<JsString>, predicate: &dyn Fn(JsString) -> bool) -> Option<JsString>",
        "fn doubled<T: ",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    for instance in [
        "partition_by_at_0(",
        "partition_by_at_1(",
        "first_of_at_0(",
        "first_of_at_1(",
        "last_of_at_0(",
        "last_of_at_1(",
    ] {
        ensure(
            program.matches(instance).count() >= 2,
            format!("no call reaches `{instance}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// An overload body returning `purry(implementation, args)` folds to a direct
/// call of the generic implementation, and a type parameter its arguments
/// leave unbound (`S`, named only by the predicate's claim and the return)
/// takes what the body's own return asks for, as the checker infers it from
/// the call's expected type: the implementation is lowered at that binding and
/// the body calls it there, for each remeda-shaped function alike.
///
/// Behaviour, against Node: the kept and rest lists, the found element or
/// `undefined`. Type preservation, on the same source: each call reaches a
/// body at its own types (`S` is `string` for a `string | number` list), and
/// each of those calls an implementation instance, not the erased one.
#[test]
fn purry_folding() -> TestResult {
    let program = verified_program("purry_folding", &["list.ts", "purry.ts"])?;
    for signature in [
        "-> (SmeltList<JsString>, SmeltList<SmeltUnion",
        "fn partition_at_1(data: &SmeltList<f64>, predicate: &dyn Fn(f64, f64, &SmeltList<f64>) -> bool) -> (SmeltList<f64>, SmeltList<f64>)",
        "fn find_at_1(data: &SmeltList<f64>, predicate: &dyn Fn(f64, f64) -> bool) -> Option<f64>",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    ensure(
        program.contains("fn find_at_0(") && program.contains(") -> Option<JsString> {"),
        format!("`find` on the mixed list does not return a string:\n{program}"),
    )?;
    // The number in an implementation instance's name is not part of the rule.
    let bound = |function: &str, signature: &str| -> Option<String> {
        program.lines().find_map(|line| {
            let (_, name) = line.split_once(&format!("fn {function}_implementation_bound_"))?;
            let (number, rest) = name.split_once('(')?;
            rest.starts_with(signature)
                .then(|| format!("{function}_implementation_bound_{number}("))
        })
    };
    let mut instances = [
        "partition_at_0(",
        "partition_at_1(",
        "find_at_0(",
        "find_at_1(",
    ]
    .map(str::to_owned)
    .to_vec();
    for (function, signature) in [
        ("partition", "data: &SmeltList<SmeltUnion"),
        ("find", "data: &SmeltList<SmeltUnion"),
        (
            "partition",
            "data: &SmeltList<f64>, predicate: &dyn Fn(f64, f64, &SmeltList<f64>) -> bool) -> (SmeltList<f64>, SmeltList<f64>)",
        ),
        (
            "find",
            "data: &SmeltList<f64>, predicate: &dyn Fn(f64, f64) -> bool) -> Option<f64>",
        ),
    ] {
        instances.push(
            bound(function, signature)
                .ok_or_else(|| format!("no instance of `{function}` takes `{signature}`"))?,
        );
    }
    for instance in instances {
        ensure(
            program.matches(&instance).count() >= 2,
            format!("no call reaches `{instance}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// An unannotated empty object literal takes its own record with no field
/// wherever every use keeps it typed, and `Object.assign` writes into its
/// target.
///
/// Behaviour, against Node: identity across an alias and a generic call,
/// printing and JSON of the empty object and of one nested in a property, a
/// key-set observation (`Object.keys`, `in`, a spread) on a literal that keeps
/// the dictionary, and `Object.assign` onto an empty literal, a record literal
/// and a dictionary, each of which gains the keys.
///
/// Type preservation, on the same source: `plain` is the empty record struct,
/// `holder` is a struct whose `inner` field is that record, the literals
/// `Object.assign` grows are record structs too (open records,
/// `open_record_growth`), and the spread keeps the dictionary.
#[test]
fn empty_object_literal() -> TestResult {
    let program = verified_program("empty_object_literal", &[])?;
    let declared = |name: &str| -> Option<String> {
        let prefix = format!("let {name}: ");
        program.lines().find_map(|line| {
            let rest = line.trim_start().strip_prefix(&prefix)?;
            Some(rest.split([';', ' ']).next()?.to_owned())
        })
    };
    let empty = declared("plain").ok_or("missing `plain`")?;
    ensure(
        empty.starts_with("SmeltRecord") && !empty.contains('<'),
        format!("`plain` is no record struct: `{empty}`"),
    )?;
    ensure_stores(&program, &empty, "")?;
    let holder = declared("holder").ok_or("missing `holder`")?;
    ensure_stores_among(&program, &holder, &[&format!("inner: {empty},")])?;
    ensure(
        declared("spread").is_some_and(|ty| ty.starts_with("SmeltRecord<JsString")),
        "`spread` does not keep the dictionary",
    )?;
    // The literals `Object.assign` grows are open records: their own structs,
    // whose open shape holds the added keys.
    ensure(
        declared("grown").as_deref() == Some(empty.as_str()),
        "`grown` is not the empty record",
    )?;
    let g = declared("g").ok_or("missing `g`")?;
    ensure(
        g.starts_with("SmeltRecord") && !g.contains('<') && g != empty,
        format!("`g` is no record struct of its own: `{g}`"),
    )?;
    Ok(())
}

/// `f.length` is a property of the function value, fixed when the function
/// is created (ECMA-262 `FunctionLength`): passing or storing it under any
/// static type never changes it. Behaviour, against Node: the length read
/// through an erased-rest parameter, a typed parameter, a closure over one, a
/// typed variable, an interface field, a record value, a list element, a
/// returned value, a bound method and a callback argument (the parameter read
/// answered `0`, the field held a default function). Type preservation, on the
/// same source: the parameters keep their callable types, owned instead of
/// borrowed, never `SmeltUnknown`.
#[test]
fn function_length_through_handles() -> TestResult {
    let program = verified_program("function_length_through_handles", &[])?;
    for signature in [
        "fn len(f: SmeltErasedFunction) -> f64",
        "fn len_typed(f: ::std::rc::Rc<dyn Fn(f64, Option<f64>) -> f64>) -> f64",
        "fn later_len(f: ::std::rc::Rc<dyn Fn(f64, Option<f64>) -> f64>)",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// A remeda `purry`-style dispatcher (`if (args.length === fn.length)`) whose
/// call is not folded to a typed instance reads the implementation's own
/// `length` through its erased parameter (it read `0` and threw "bad arity"),
/// then spreads the arguments into it. The dispatcher's parameter stays the
/// typed erased-call handle.
#[test]
fn arity_dispatch_unfolded() -> TestResult {
    let program = verified_program("arity_dispatch_unfolded", &["run.ts", "lib.ts"])?;
    ensure(
        program.contains("fn dispatch(impl_: SmeltErasedFunction, given: SmeltList<SmeltUnknown>)"),
        format!("`dispatch` does not take the erased-call handle:\n{program}"),
    )?;
    Ok(())
}

/// `Function.length` (ECMA-262 `FunctionLength`) is fixed when the function is
/// created, so it holds through every handle: a class method read as a value
/// (`k.m`, `k.withDefault`; it read `0`), a callable parameter a closure
/// captures (`() => f.length` did not compile: the capture of an enclosing
/// closure's owned parameter was read as a borrowed `&dyn Fn`), and a function
/// stored through an erased-rest record slot keeps its identity (`box.f ===
/// plain` answered `false`). Type preservation, on the same source: the
/// captured parameters stay the typed erased-call handle, never `SmeltUnknown`.
#[test]
fn function_length_residuals() -> TestResult {
    let program = verified_program("function_length_residuals", &[])?;
    for signature in [
        "fn len(f: SmeltErasedFunction) -> f64",
        "fn counter(f: SmeltErasedFunction) -> ::std::rc::Rc<dyn Fn() -> f64>",
        "|closure_arg_0: SmeltErasedFunction| -> ::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// A record literal a callee grows is an open record: its own struct, typed for
/// the keys it declares, whose open shape (`SmeltOpenShape::extras`) holds the
/// keys the callee adds, whatever their value type.
///
/// Behaviour, against Node: `Object.assign` onto a literal whose values share
/// one type and onto a mixed one, each gaining keys of other value types
/// (printing, `Object.keys`, JSON, typed reads of the declared keys, the call's
/// value being the target); a literal kept as a dictionary by `in` gaining a
/// key; a generic `T & S` callee writing keys into its target (of the target's
/// one value type, then of another) and into a nested object; a later write to
/// a declared field seen through the grown object.
///
/// Type preservation, on the same source: `counts`, `point`, `scores`, `slot`
/// and `outer` are record structs (never `SmeltRecord<JsString, _>` or
/// `SmeltUnknown`; `slot` and `outer`, a declared key merged with a value of
/// another type, are typed for both: `merged_record_widening`), `grown` is
/// `counts`' own struct or a reference to it; `bag` and `target` (grown only with numbers, which
/// its dictionary holds) keep their dictionaries.
#[test]
fn open_record_growth() -> TestResult {
    let program = verified_program("open_record_growth", &[])?;
    // The bindings are `run`'s locals; the runtime modules declare locals of
    // the same names, and `dist/src` is read in directory order.
    let start = program
        .find("fn run()")
        .ok_or("missing the emitted `run`")?;
    let run = program.get(start..).unwrap_or_default();
    let body = run
        .get(..run.find("\n}\n").unwrap_or(run.len()))
        .unwrap_or_default();
    let declared = |name: &str| -> Option<String> {
        let prefix = format!("let {name}: ");
        body.lines().find_map(|line| {
            let trimmed = line.trim_start();
            let rest = trimmed
                .strip_prefix(&prefix)
                .or_else(|| trimmed.strip_prefix("let mut ")?.strip_prefix(&prefix[4..]))?;
            Some(rest.split([';', ' ']).next()?.to_owned())
        })
    };
    for record in ["counts", "point", "scores", "slot", "outer"] {
        let ty = declared(record).ok_or_else(|| format!("missing `{record}`"))?;
        ensure(
            ty.starts_with("SmeltRecord") && !ty.contains('<'),
            format!("`{record}` is no record struct: `{ty}`"),
        )?;
    }
    ensure(
        declared("grown")
            .as_deref()
            .map(|ty| ty.trim_start_matches('&'))
            == declared("counts").as_deref(),
        "`grown` is not `counts`' record",
    )?;
    for dictionary in ["bag", "target"] {
        let ty = declared(dictionary);
        ensure(
            ty.as_ref()
                .is_some_and(|spelled| spelled.starts_with("SmeltRecord<JsString")),
            format!("`{dictionary}` does not keep the dictionary: `{ty:?}`"),
        )?;
    }
    Ok(())
}

/// `Function.length` (ECMA-262 `FunctionLength`) counts the formal parameters
/// before the first initializer or rest parameter; an optional `b?` counts
/// (Smelt stopped at it, reusing the call's required arity: `1 1 1`). Behaviour,
/// against Node: function declarations, defaults, rest, arrows, function
/// expressions, methods, constructors (`C.length`), a class without one,
/// overloads (the implementation's parameters), `bind`, and every handle — an
/// erased-rest parameter, a typed parameter, a record, a list, a map — including
/// a closure declaring `(a, b)` held where the signature says `(a, b?)`; calls
/// still omit the optional arguments. Type preservation, on the same source:
/// the optional parameters stay `Option<f64>` and the typed handles stay
/// typed `Rc<dyn Fn>`, never `SmeltUnknown`.
#[test]
fn function_length_optional_params() -> TestResult {
    let program = verified_program("function_length_optional_params", &[])?;
    for signature in [
        "fn f(a: f64, b: Option<f64>) -> f64",
        "fn g(a: f64, b: Option<f64>, c: Option<f64>) -> f64",
        "fn apply(fn_: ::std::rc::Rc<dyn Fn(f64, Option<f64>) -> f64>) -> f64",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    ensure_local_stores(
        &program,
        "obj",
        "meth: ::std::rc::Rc<dyn Fn(f64, Option<f64>) -> f64>,",
    )
}

/// An `async` method read as a value (`api.load.bind(api)`, `{ run:
/// api.load.bind(api) }`, `api.load.length`, an async arrow field stored in a
/// record) crosses its erased adapter as a promise of what the method settles
/// with: the adapter erased the method's `SmeltFuture<f64>` at the awaited
/// `f64` (rustc E0605). Behaviour, against Node: the values settle, a static
/// async method maps as a callback, a rejecting method value rejects, and
/// synchronous method values (throwing and not) are unchanged. Type
/// preservation, on the same source: the bound handles stay typed
/// `Rc<dyn Fn(..) -> SmeltFuture<f64>>`, never `SmeltUnknown`.
#[test]
fn async_method_value() -> TestResult {
    let program = verified_program("async_method_value", &[])?;
    for signature in [
        "let failing: ::std::rc::Rc<dyn Fn(JsString) -> SmeltFuture<f64>>",
        "let smelt_fn: ::std::rc::Rc<dyn Fn(f64) -> SmeltFuture<f64>>",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Each evaluation of a class declaration creates a new class with fresh
/// statics (ECMA-262 `ClassDefinitionEvaluation`): a class declared in a
/// function body with any static field or static block keeps its statics in a
/// frame built where the declaration runs, not in one program-wide global
/// (`make(3), make(2)` printed `3 5`; two `tagger()` closures shared `T.seen`).
/// Behaviour, against Node: the issue's two programs, a static block run per
/// evaluation reading the function's parameter, a static initialized from an
/// enclosing local, `instanceof` and a static counter across two
/// evaluations, a class expression and a class declaration in a loop body, a
/// module-level class (one set of statics) and a local class with no static
/// state. Type preservation, on the same source: each local class with
/// statics has its typed frame (`Counter__smelt_statics`, ...), the
/// module-level `Top` has none, and the functions keep typed signatures.
#[test]
fn function_local_class_statics() -> TestResult {
    let program = verified_program("function_local_class_statics", &[])?;
    for expected in [
        "Counter__smelt_statics",
        "T__smelt_statics",
        "B__smelt_statics",
        "Base__smelt_statics",
        "C__smelt_statics",
        "D__smelt_statics",
        "fn make(n: f64) -> f64",
        "fn tagger() -> ::std::rc::Rc<dyn Fn() -> f64>",
    ] {
        ensure(
            program.contains(expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    for absent in [
        "Top__smelt_statics",
        "P__smelt_statics",
        "SmeltUnknown = smelt_unmodeled_import()",
    ] {
        ensure(
            !program.contains(absent),
            format!("unexpected `{absent}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Callables at a rest signature (`type AnyFn = (...args: number[]) => number`).
/// (a) An unannotated arrow parameter takes the signature's rest ELEMENT at its
/// position, as TypeScript assigns it (`(a) => a + 1` bound `a` to the whole
/// list: E0369 "cannot add `{float}` to `SmeltList<f64>`"); an unannotated
/// rest parameter takes the checker's type (it was rejected), and the adapter
/// to the rest signature hands it the list's tail. (b) A possibly-missing
/// element of a `Record<string, AnyFn>` or `Map.get` compares with a function
/// by reference (E0369 on `Option<..> == Option<..>`). Behaviour, against
/// Node: `(a)`, `(a, b)`, `(a, ...rest)`, a tuple rest `(s, n)`, called
/// directly and through a record and a list; `===`/`!==` against a function,
/// `undefined` and another possibly-missing element, for record, list and map
/// elements, arrows and rest-parameter declarations. Type preservation, on the
/// same source: the arrows keep their element-typed parameters and the
/// containers their typed callables, never `SmeltUnknown`.
#[test]
fn rest_signature_callables() -> TestResult {
    let program = verified_program("rest_signature_callables", &[])?;
    for signature in [
        "fn other__module_main(a: f64) -> f64",
        "fn two__module_main(a: f64, b: f64) -> f64",
        "fn more__module_main(a: f64, rest: SmeltList<f64>) -> f64",
        "fn tup__module_main(s: &JsString, n: f64) -> JsString",
        "let decls: SmeltRecord<JsString, ::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>>",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Mapped types over a type parameter (`Partial<T>`, `Readonly<T>`,
/// `Required<T>`, `Pick<T, K>` with `K` free) lower to `Type::Mapped`, and a
/// value of one is stored, written, bound and returned as `T`'s: a keyed write
/// into a `Partial<Pick<T, K>>` local lands (it was dropped), a rest parameter
/// bounded by `Partial<T>` over an array is an array, arms that differ only by
/// the mapped type collapse, and a predicate union with a `Partial<T>` arm
/// answers every `typeof` branch. Type preservation, on the same source: the
/// call that fixes `T` through `Pick<T, K>` returns the picked fields.
#[test]
fn mapped_type_params() -> TestResult {
    let program = verified_program("mapped_type_params", &[])?;
    ensure_local_stores(&program, "picked", "y: f64,")
}

/// Reads of a module binding that is `undefined` for a while and that Smelt
/// does not refuse (`SmeltError::absent_read`): a `let` assigned before any
/// read runs, a function called only after the assignment, and early reads at
/// a type admitting `undefined` (`number | undefined`, `console.log`,
/// `typeof`, `=== undefined`), which print `undefined` as Node does.
#[test]
fn absent_read_near_misses() -> TestResult {
    verify_node_parity("absent_read_near_misses")
}

/// Unproven reads in every context JavaScript defines on `undefined` that Smelt
/// lowers as Node does (`AssignmentProofs::defined_on_undefined`, the numeric
/// and string conversions of `+`, `-`, `*`, `/`, `%`, the relational and
/// bitwise operators, `++` and `+=`): none is refused, and a read used as an
/// object throws Node's `TypeError`.
#[test]
fn absent_read_defined_on_undefined() -> TestResult {
    verify_node_parity("absent_read_defined_on_undefined")
}

/// A module `let` declared without an initializer and read through a function
/// called before the declaration's line has assigned it, where Smelt proves the
/// assignment (`absent_reads`): written by an initializer function called
/// first, in both branches of an `if` and every arm of a `switch` with a
/// `default`, in a `try` and its `catch`, in a `finally`, as a destructuring
/// target, lazily by the reader itself, or by a setter called first in the same
/// module. Each prints what Node prints.
#[test]
fn absent_read_written_in_a_function() -> TestResult {
    verify_node_parity("absent_read_written_in_a_function")
}

#[test]
fn absent_read_written_in_both_branches() -> TestResult {
    verify_node_parity("absent_read_written_in_both_branches")
}

#[test]
fn absent_read_written_by_try_and_destructuring() -> TestResult {
    verify_node_parity("absent_read_written_by_try_and_destructuring")
}

#[test]
fn absent_read_written_lazily() -> TestResult {
    verify_node_parity("absent_read_written_lazily")
}

#[test]
fn absent_read_same_module_setter() -> TestResult {
    verify_node_parity("absent_read_same_module_setter")
}

/// Reads proven by the flow of the reading function: an early `return` on the
/// path that runs before the assignment, `??=`, and a guard that throws or
/// returns when the binding is `undefined`.
#[test]
fn absent_read_proven_by_flow() -> TestResult {
    verify_node_parity("absent_read_proven_by_flow")
}

/// A reader stored only after the assignment: it can run from where it is
/// named, and the binding is assigned there.
#[test]
fn absent_read_named_after_assignment() -> TestResult {
    verify_node_parity("absent_read_named_after_assignment")
}

/// A parameter named like a module function is not that function: calling it
/// does not run the function's read.
#[test]
fn absent_read_resolved_by_binding() -> TestResult {
    verify_node_parity("absent_read_resolved_by_binding")
}

/// An exported reader called only from another module, after the declaring
/// module assigned the binding.
#[test]
fn absent_read_exported_reader() -> TestResult {
    verify_node_parity_with("absent_read_exported_reader", &["state.ts"])
}

/// A module `let` only an exported setter assigns, read after another module
/// calls the setter: the walk follows the call across modules, through a named
/// and a namespace import.
#[test]
fn absent_read_setter_in_another_module() -> TestResult {
    verify_node_parity_with("absent_read_setter_in_another_module", &["state.ts"])
}

/// A `function` expression's parameter list means what it means on a function
/// declaration (`function_expression_param_abi`): `a?: T` admits `undefined`,
/// and a defaulted `c = d` is optional for callers and runs `d` in the callee
/// whenever the argument is `undefined`. Main ignored both on a function
/// expression, so `opt()` read `NaN` (`a ?? 0` folded away, `c` erased with no
/// default) and a named recursive one with a default was refused. Behaviour,
/// against Node: a function expression called directly and through a stored
/// handle, the same list on arrows, methods, static methods, a bound method
/// and a constructor, object-table entries, a contextual signature (also a
/// zero default and a list element), a default reading a capture or an
/// earlier parameter, `string`/`T | null` defaults, async and generator
/// function expressions, a callback whose slot always passes the argument,
/// and an explicit `undefined` argument. Type preservation: the parameters
/// stay `Option<f64>` (`Option<Option<f64>>` for `number | null = 4`) and
/// the default's type is not erased.
#[test]
fn function_expression_param_defaults() -> TestResult {
    let program = verified_program("function_expression_param_defaults", &[])?;
    for signature in [
        "|closure_arg_0: Option<f64>, closure_arg_1: Option<f64>, closure_arg_2: Option<f64>, closure_arg_3: Option<f64>|",
        "|closure_arg_0: Option<JsString>, closure_arg_1: Option<f64>|",
        "|closure_arg_0: Option<Option<f64>>|",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("closure_arg_2: &SmeltUnknown"),
        "a defaulted function-expression parameter was erased",
    )?;
    Ok(())
}

/// `Promise.all` and `Promise.allSettled` react to every input when they are
/// called (`SmeltFuture::from_combinator`, `smelt_observed`), so an input
/// that rejects before the combinator's body reaches it is handled, never an
/// unhandled rejection. Main awaited the inputs one at a time from a lazily
/// started body, so `Promise.allSettled([ok(1), bad(2)])` aborted the program
/// with `Uncaught Error: boom2` (the call through a typed element or a `map`
/// callback was not involved). A bound async method (`api.fail.bind(api)`)
/// also crosses its promise as a promise, where main cast the method's
/// `SmeltFuture` to the payload type (rustc E0605). Behaviour, against Node:
/// `allSettled` over a mapped list of typed handles (two of them bound async
/// methods) with each `reason`, over a tuple with two rejections and over a
/// list variable; `Promise.all` rejecting into `.then(_, onRejected)`,
/// `.catch` and `try`; a fulfilled `Promise.all` over bound methods;
/// `Promise.race` and `Promise.any` (also all-rejected); a reaction queued
/// before the combinator still runs after the synchronous code; an input
/// still pending on a timer ahead of one that rejects at once (the case the
/// observation alone covers). Type
/// preservation: the handles stay `Rc<dyn Fn(f64) -> SmeltFuture<f64>>` and
/// the input list `SmeltList<SmeltFuture<f64>>`.
#[test]
fn combinator_input_rejections() -> TestResult {
    let program = verified_program("combinator_input_rejections", &[])?;
    for spelling in [
        "fns: SmeltList<::std::rc::Rc<dyn Fn(f64) -> SmeltFuture<f64>>>",
        "let listed: SmeltList<SmeltFuture<f64>>;",
    ] {
        ensure(
            program.contains(spelling),
            format!("missing `{spelling}`:\n{program}"),
        )?;
    }
    Ok(())
}
/// A class declared or created in a loop body is evaluated once per iteration
/// at any level, the module's own loops included (`class_reevaluated`,
/// `SourceFacts::repeats`): each iteration gets a fresh statics frame whose
/// initializers read that iteration's bindings. Main treated a class in a
/// module-level loop as evaluated once, so its static initializer could not
/// see the loop variable ("unresolved identifier `i`"). Behaviour, against
/// Node: a class expression in `for…of`, class declarations in `for`,
/// `while`, `do…while` and `for…in`, instance methods reading the iteration's
/// binding (also through a closure called after the loop), static state kept
/// per iteration across later calls, a class without statics whose method
/// reads the loop binding, and a top-level class outside every loop mutated
/// from a loop (its single storage unchanged). Also covers a static
/// initializer reading a captured binding of its own frame, which panicked
/// "already borrowed" (the store into a reference-class field now finishes
/// its value first). Type preservation: each class gets its own typed frame
/// struct and the captured bindings keep their types (`f64`, `JsString`).
#[test]
fn module_loop_class_evaluation() -> TestResult {
    let program = verified_program("module_loop_class_evaluation", &[])?;
    for spelling in [
        "struct K__smelt_statics",
        "struct Counter__smelt_statics",
        "struct Tag__smelt_statics",
        "__smelt_capture_key: JsString",
    ] {
        ensure(
            program.contains(spelling),
            format!("missing `{spelling}`:\n{program}"),
        )?;
    }
    ensure(
        some_record_stores(&program, "__smelt_capture_k: f64,"),
        format!("the frame keeps the loop's `k` at its type:\n{program}"),
    )?;
    ensure(
        !program.contains("struct Once__smelt_statics"),
        "a top-level class outside every loop got a per-evaluation frame",
    )?;
    Ok(())
}

/// A `var` at any block depth of a module is one module binding, and an
/// unannotated non-literal `let`/`var` takes the type TypeScript gives it
/// (`lowering::module_vars`, `register_class_value_global_decl`). Main
/// reported `unresolved identifier` for a function reading a top-level `var
/// x = 5`, a `let pick = cond ? 5 : 6`, or a `var` declared in an `if`, a
/// loop head or body, `try`, `switch` or a labeled block. Behaviour, against
/// Node: each of those read from a function and from a class method, a nested
/// `var` re-declaring a top-level one, several declarators and an annotated
/// array, a function writing the binding; near misses that keep working: a
/// block `var` read by the module body and an arrow, and a function's own
/// block `var`. The assignment proofs (`absent_reads`) count a nested
/// module `var` as the module binding it is, and credit a `for` head's
/// initializer after the loop, so these reads are proven; a `var` assigned
/// on one branch only is refused as a `let` is. Type preservation: each slot is its checker type
/// (`Option<f64>`, `Option<JsString>`, `Option<SmeltList<f64>>` for a slot
/// declared without a value), never `SmeltUnknown`.
#[test]
fn module_var_hoisting() -> TestResult {
    let program = verified_program("module_var_hoisting", &[])?;
    for spelling in [
        "static SMELT_GLOBAL_FROM_IF_0: ::std::cell::RefCell<Option<f64>>",
        "static SMELT_GLOBAL_TRIED_3: ::std::cell::RefCell<Option<JsString>>",
        "static SMELT_GLOBAL_LIST_8: ::std::cell::RefCell<Option<SmeltList<f64>>>",
        "static SMELT_GLOBAL_PICK_12: ::std::cell::Cell<f64>",
        "static SMELT_GLOBAL_PICK_VAR_13: ::std::cell::RefCell<JsString>",
    ] {
        ensure(
            program.contains(spelling),
            format!("missing `{spelling}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("SMELT_GLOBAL_FROM_ELSE") && !program.contains("SMELT_GLOBAL_CAUGHT"),
        format!("a nested `var` no item reads keeps its module-body local:\n{program}"),
    )?;
    Ok(())
}

/// A fixed-parameter arrow held at a rest signature (`const plain: AnyFn =
/// (a) => a`, `type AnyFn = (...args: number[]) => number`) is, as a value,
/// one function of that signature (`item_value_at_rest_signature`): every
/// slot of the declared type, optional, a union arm, a record field, a `Map`
/// or array element, holds the same `Rc`, so `===` holds and a call binds the
/// arguments by position. And a function value is assignable to a rest
/// signature by position (`type_assignable_to`), which `new Map<K, V>([..])`
/// checks its entries against. Main failed rustc E0308 at `maybe = cond ?
/// plain : undefined`, at the optional field, and refused the `Map`. Type
/// preservation: every slot is `Rc<dyn Fn(SmeltList<f64>) -> f64>`, and no
/// module slot takes an adapter (identity holds without the erased runtime's
/// registry); a function's own arrow local is adapted into its `Map`.
#[test]
fn rest_signature_slots() -> TestResult {
    let program = verified_program("rest_signature_slots", &[])?;
    for spelling in [
        "let mut maybe: Option<::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>>;",
        "let table: SmeltJsMap<JsString, ::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>>;",
    ] {
        ensure(
            program.contains(spelling),
            format!("missing `{spelling}`:\n{program}"),
        )?;
    }
    ensure_local_stores(
        &program,
        "opt",
        "fn_: Option<::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>>,",
    )?;
    // The module's slots hold the value as it is; the one adapter left is
    // `localTable`'s, whose arrow is a local of its own signature.
    ensure(
        program.matches("_smelt_adapted_callback = ").count() == 1,
        format!("a slot of the declared signature holds the value as it is:\n{program}"),
    )?;
    Ok(())
}

/// An object literal at an alias whose body erased (`type Options<A, R> = {
/// reducer?: (acc: R | undefined, ...params: A) => R } & Gate`, `Gate` a
/// union of records) keeps its own record type (`alias_body_erased`): the
/// alias still records its object arm's fields, but building the literal
/// "as" it builds a `SmeltUnknown` object. Main typed every such literal
/// `SmeltUnknown` once all its entries were assignable to the arm's fields;
/// with function values assignable to a rest signature by position, the
/// `reducer` entries qualified too. Type preservation: each literal is a
/// `SmeltRecord<JsString, SmeltUnknown>` converted at the call, as any value
/// reaching an erased parameter; none is typed `SmeltUnknown` itself.
#[test]
fn erased_alias_record_literal() -> TestResult {
    let program = verified_program("erased_alias_record_literal", &[])?;
    ensure(
        program
            .matches("= collect(&SmeltUnknown::Object(SmeltObject::from_unknown_record(")
            .count()
            == 4,
        format!("every options literal is built as its record:\n{program}"),
    )?;
    ensure(
        !program.contains(": SmeltUnknown = SmeltUnknown::Object(SmeltObject::new("),
        format!("no options literal is typed `SmeltUnknown`:\n{program}"),
    )?;
    Ok(())
}

/// Assigning an always-present value (`list = [1, 2]`, `words = s.split(..)`)
/// to a `T | undefined` local narrows later reads to `T`, as `tsc` types them:
/// `join`, `slice`, `map`, `push` and a string method run on the value, at
/// module level and in a function. A value that may be absent (`maybe(0)`)
/// keeps the optional (near-miss). Type preservation, on the same source: the
/// locals keep their declared `Option<SmeltList<..>>` storage.
#[test]
fn assignment_narrows_optional() -> TestResult {
    let program = verified_program("assignment_narrows_optional", &[])?;
    for expected in [
        "let words: Option<SmeltList<JsString>>",
        "let list: Option<SmeltList<f64>>",
        "fn local() -> JsString",
    ] {
        ensure(
            program.contains(expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// `p.catch(h)` settles with `p`'s value or the handler's, so its value is
/// their union when they differ: `Promise.all([..3..]).catch(e => [-1, n])`
/// keeps the handler's two elements instead of padding them into the
/// receiver's three-element tuple, a string recovery of a number promise
/// stays a string, and `p.then(f, h)` joins the same way. A handler of the
/// receiver's own type keeps that type (near-miss). Type preservation, on the
/// same source: the joins are typed unions, never `SmeltUnknown`.
#[test]
fn promise_continuation_join() -> TestResult {
    let program = verified_program("promise_continuation_join", &[])?;
    for expected in [
        "let failed: SmeltUnion",
        "let word: SmeltUnion",
        "let same: f64",
    ] {
        ensure(
            program.contains(expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("let failed: SmeltUnknown")
            && !program.contains("let word: SmeltUnknown"),
        "the continuation joins must stay typed",
    )
}

/// A class value stored where an object type is expected (`const ref:
/// { version: number } = Config`, a two-field type, an `unknown` cast to a
/// `Record`) reads the class's static fields, as the same value passed to an
/// interface-typed parameter already did; a plain object of that type is the
/// near-miss. Type preservation, on the same source: the locals are structs
/// whose fields have the declared types.
#[test]
fn class_value_as_object_type() -> TestResult {
    let program = verified_program("class_value_as_object_type", &[])?;
    ensure_local_stores(&program, "ref_", "version: f64,")?;
    ensure_local_stores(&program, "sides", "left: f64, right: f64,")
}

/// A class seen through an interface keeps a record, or stores one in a static.
#[test]
fn records_a_class_holds() -> TestResult {
    verified_program("records_a_class_holds", &[]).map(drop)
}

/// A class evaluated once per loop iteration whose members read and write a
/// binding declared outside the loop and reassigned there (a `let`, a `var`,
/// a destructured `let`, a parameter, at module level and in functions) shares
/// that one binding with the enclosing code and every other evaluation, as
/// JavaScript's closures do: the binding lives in a cell. The near-miss, a
/// binding only a function shares, keeps its plain local. Type preservation,
/// on the same source: each cell holds the binding at its declared type.
#[test]
fn class_shares_outer_binding() -> TestResult {
    let program = verified_program("class_shares_outer_binding", &[])?;
    for (name, ty) in [
        ("prefix", "JsString"),
        ("tail", "f64"),
        ("w", "f64"),
        ("z", "JsString"),
        ("shared", "JsString"),
        ("total", "f64"),
    ] {
        let field = format!("__smelt_cell_{name}_");
        ensure(
            program.lines().any(|line| {
                line.trim_start().starts_with(&field)
                    && (line.ends_with(&format!(": {ty},"))
                        || line.ends_with(&format!(": ::std::cell::Cell<{ty}>,")))
            }),
            format!("the cell of `{name}` must hold `{ty}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("plain__smelt_cell"),
        "a binding no per-evaluation class shares keeps its local",
    )
}

/// An unannotated instance field whose initializer reads its own class's
/// static (`value = Counter.start`, in a template, through a class
/// expression's inner name, beside a base's static) is typed by the checker
/// while the class is not yet bound, and the constructor reads the static
/// when each instance is made, so a later `Counter.start = 20` shows in the
/// next instance. The annotated field is the near-miss. Type preservation, on
/// the same source: each field keeps its concrete type.
#[test]
fn field_initializer_reads_own_static() -> TestResult {
    let program = verified_program("field_initializer_reads_own_static", &[])?;
    for expected in [
        "    value: f64,",
        "    next: f64,",
        "    label: JsString,",
        "    corners: f64,",
        "    text: JsString,",
    ] {
        ensure(
            program.contains(expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Module bindings an `async` initializer assigns, read once its promise is
/// awaited, before its first `await` when it is not, and after
/// `await Promise.all([...])`.
#[test]
fn absent_read_async_initializer() -> TestResult {
    verify_node_parity("absent_read_async_initializer")
}

/// A call of a `const` arrow or function expression, here and through an
/// import, is followed like a call of a function declaration.
#[test]
fn absent_read_const_function() -> TestResult {
    verify_node_parity_with("absent_read_const_function", &["state.ts"])
}

/// Functions stored or registered before the assignment they read and called
/// after it: storing runs nothing, nor does a function that only stores.
#[test]
fn absent_read_stored_callbacks() -> TestResult {
    verify_node_parity("absent_read_stored_callbacks")
}

/// Loops known to run their body at least once assign what their first
/// iteration assigns.
#[test]
fn absent_read_loops() -> TestResult {
    verify_node_parity("absent_read_loops")
}

/// A closure local called directly with fewer or more arguments than its own
/// signature names keeps the arguments written (`local_callable.rs`): `tsc`
/// accepts `pair(1)` for `const pair: AnyFn = (a, b) => ..` because the call
/// goes through the declared `(...args: number[]) => number`. Each argument
/// binds its parameter by position, a surplus one goes, and an omitted one is
/// `undefined`, which a TypeScript `number` holds as the number hole
/// (`missing_argument_value`). Main passed NO argument at all and padded each
/// parameter with `0.0`: `pair(1)` printed `0` where Node prints `NaN`, and
/// `first(4, 5, 6)` printed `0` for `4`. And an arrow's own rest past the
/// signature's list rest is that list (`(a, ...more) =>` binds `more:
/// number[]`), where main erased it to `SmeltList<SmeltUnknown>`. Type
/// preservation: `own` is `Rc<dyn Fn(f64, SmeltList<f64>) -> f64>`.
#[test]
fn rest_signature_direct_calls() -> TestResult {
    let program = verified_program("rest_signature_direct_calls", &[])?;
    for spelling in [
        "let own: ::std::rc::Rc<dyn Fn(f64, SmeltList<f64>) -> f64>;",
        "(pair)(1.0, smelt_number_hole())",
    ] {
        ensure(
            program.contains(spelling),
            format!("missing `{spelling}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("SmeltList<SmeltUnknown>"),
        format!("no rest list is erased:\n{program}"),
    )?;
    Ok(())
}

/// `typeof` on a value whose static type is a mapped type over a type
/// parameter (`Partial<T>`, `Readonly<T>`) answers what JavaScript answers for
/// the value `T` was instantiated with: a function, a number, a string, an
/// array or an object, alone or as an arm of es-toolkit's `dropRightWhile`
/// predicate union, whose `switch (typeof ..)` cases narrow the mapped arm as
/// TypeScript does (an object) while its run-time value still takes the case
/// of its own kind.
#[test]
fn mapped_typeof_narrowing() -> TestResult {
    verified_program("mapped_typeof_narrowing", &[])?;
    Ok(())
}

/// Functions as `Set` members and `Map` keys compare by identity, the
/// identity typed `===` compares (`Rc::ptr_eq`), without erasing them: the
/// runtime's `SmeltKey` for `Rc<F>`. A
/// function-typed local is declared at its type (`control_flow.rs`), so
/// `has(&g)` and `SmeltJsSet::from([g.clone()])` see `Rc<dyn Fn(..)>`, not
/// the closure's own `Rc<{closure}>`. Main failed rustc (E0277 `Rc<dyn Fn>:
/// IntoSmeltUnknown`, E0599, E0308). Type preservation: the set and map are
/// `SmeltJsSet<Rc<dyn Fn(SmeltList<f64>) -> f64>>` and
/// `SmeltJsMap<Rc<dyn Fn(SmeltList<f64>) -> f64>, JsString>`.
#[test]
fn function_collection_members() -> TestResult {
    let program = verified_program("function_collection_members", &[])?;
    for spelling in [
        "SmeltJsSet<::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>>",
        "SmeltJsMap<::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>, JsString>",
    ] {
        ensure(
            program.contains(spelling),
            format!("missing `{spelling}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Calls of an overloaded callable interface pick their signature when a
/// signature's rest parameter is a fixed tuple, through three general rules:
/// `(...args: [string]) =>` takes exactly one argument, as TypeScript
/// requires a tuple rest's leading required elements
/// (`formal_parameters_required_count`); in a call signature that reads its
/// type parameters at their constraints, a constraint naming a sibling
/// (`M extends HandlerOf<In>`) reads the sibling at its constraint too
/// (`push_constraint_resolving_scope`); and `X & X` is `X`, so
/// `HandlerOf<In> & M` is `HandlerOf<string>` and the tuple signature
/// `[HandlerOf<In> & M, HandlerOf<In>]` no longer accepts a path string.
/// Main counted no tuple element as required and erased the intersection, so
/// `route("/a", upper)` and `tag("solo")` matched two signatures and their
/// results were erased.
///
/// Behaviour, against Node: each call reaches the implementation with its
/// arguments and prints the fields of the class it returns. Type
/// preservation: every result is a local of the class its signature returns.
/// Planted defects (2026-12-22, each restored after): dropping the tuple
/// elements from the required count types `one` and `single` as
/// `SmeltUnknown`; skipping the sibling substitution, or the idempotent
/// intersection, types `one` as `SmeltUnknown`. The declaration check fails
/// for each.
#[test]
fn tuple_rest_overload_calls() -> TestResult {
    let program = verified_program("tuple_rest_overload_calls", &[])?;
    for (local, class) in [
        ("one", "Routes"),
        ("pair", "Pair"),
        ("triple", "Triple"),
        ("single", "Single"),
        ("counted", "Counted"),
    ] {
        let declared = format!("let {local}: {class}");
        let typed = program
            .lines()
            .any(|line| line.trim_start().starts_with(&declared));
        ensure(typed, format!("missing `{declared}`:\n{program}"))?;
    }
    Ok(())
}

/// A literal a callee merges declared keys of other types into is typed for
/// both: its record struct's field holds what the literal declares and what
/// the merge writes (`{ a: null }` merged with `{ a: number[] }` is
/// `{ a: null | number[] }`), a nested object merged with nested objects is
/// such a record in turn, and keys only the merge adds live in the open shape.
///
/// Behaviour, against Node: es-toolkit `merge.spec`'s three cases (a null field
/// merged with an array, an empty object with an array and a new key, nested
/// objects of other shapes merged in place), a source holding `undefined`, a
/// shallow `Object.assign` replacing a string with a number, a mixed literal
/// whose number field becomes a string; each read after the merge sees it.
///
/// Type preservation, on the same source: every target is a record struct
/// (never `SmeltRecord<JsString, _>`) none of whose fields is erased, and
/// `target1`'s field is `Option<SmeltList<f64>>`.
#[test]
fn merged_record_widening() -> TestResult {
    let program = verified_program("merged_record_widening", &[])?;
    // The bindings are `run`'s locals; the runtime modules declare locals of
    // the same names, and `dist/src` is read in directory order.
    let start = program
        .find("fn run()")
        .ok_or("missing the emitted `run`")?;
    let run = program.get(start..).unwrap_or_default();
    let body = run
        .get(..run.find("\n}\n").unwrap_or(run.len()))
        .unwrap_or_default();
    for index in 1_u32..=6 {
        let prefix = format!("let target{index}: ");
        let ty = body
            .lines()
            .find_map(|line| {
                let trimmed = line.trim_start();
                let rest = trimmed
                    .strip_prefix(&prefix)
                    .or_else(|| trimmed.strip_prefix("let mut ")?.strip_prefix(&prefix[4..]))?;
                Some(rest.split([';', ' ']).next()?.to_owned())
            })
            .ok_or_else(|| format!("missing `target{index}`"))?;
        ensure(
            ty.starts_with("SmeltRecord") && !ty.contains('<'),
            format!("`target{index}` is no record struct: `{ty}`"),
        )?;
        let fields = stored_fields(&program, &ty)?.join(" ");
        ensure(
            !fields.contains("SmeltUnknown"),
            format!("`target{index}` has an erased field: {fields}"),
        )?;
        if index == 1 {
            ensure(
                fields.contains("a: Option<SmeltList<f64>>"),
                format!("`target1` is not typed for both: {fields}"),
            )?;
        }
    }
    Ok(())
}

/// A union value in an arm its target type excludes throws a catchable
/// `TypeError` instead of aborting the program.
///
/// Behaviour, against Node: a record field a callee merged a number into,
/// still declared `label: string`, read with `.length` answers `undefined`;
/// an arm with its own `length` (a record field, a list) answers it; a string
/// method on the number arm throws a `TypeError` that `catch` sees with
/// `instanceof TypeError`, from a plain function, a closure, a getter and an
/// async function (a rejected promise); `finally` runs; the record is written
/// and read again after the catch, so the throw left no borrow behind.
///
/// Type preservation, on the same source: the excluded arm is the runtime's
/// `smelt_throw_union_arm` naming both JavaScript types, never an
/// `unreachable!`, and the merged field stays a typed union.
#[test]
fn union_arm_type_error() -> TestResult {
    let program = verified_program("union_arm_type_error", &[])?;
    ensure(
        program.contains("smelt_throw_union_arm(\"string\", \"number\")"),
        format!("the number arm should throw a TypeError naming both types:\n{program}"),
    )?;
    ensure(
        !program.contains("union guard selected an excluded member"),
        format!("an excluded arm still aborts:\n{program}"),
    )?;
    Ok(())
}

/// A documented Smelt divergence, not Node parity: Node prints `5 5!`, keeping
/// the number in a binding TypeScript declares `string`. Smelt's binding holds
/// a string, so the conversion of the number arm throws the catchable
/// `TypeError` named after both types (accepted by Lorenzo on 2026-12-22). The
/// message is the one parity suites can grep for: `Smelt union cast:`.
#[test]
fn union_arm_typed_assignment_throws() -> TestResult {
    let (_, project) = build_fixture("union_arm_typed_assignment", &[])?;
    run_in_zone(
        &project,
        "union_arm_typed_assignment",
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        "threw true Smelt union cast: expected string, got number\n",
    )
}

/// Behaviour, against Node: a union arm no guard rules out statically (a free
/// type parameter, or one a call binds to an erased value) is read back by its
/// run-time value when a `typeof` or `Array.isArray` guard narrows past it, so
/// `describe(4)` holding the number in its `U` arm takes the `number` branch;
/// inside a `try`, that read never throws.
///
/// Type preservation, on the same source: `either` stays the typed union of
/// `U` and `number`, and the by-value arm is converted, never sent to the
/// union-cast `TypeError` ahead of its conversion.
#[test]
fn union_arm_by_value() -> TestResult {
    let program = verified_program("union_arm_by_value", &[])?;
    ensure(
        program.contains("SmeltUnion") && program.contains("smelt_into_shared_unknown"),
        format!("the `U | number` union should be read by value:\n{program}"),
    )?;
    ensure(
        !program.contains("smelt_throw_union_arm(\"number\", \"value\")"),
        format!("the by-value arm throws before its conversion:\n{program}"),
    )?;
    Ok(())
}

/// A local declared as an optional union (`number | string | undefined`),
/// narrowed to ONE arm by an assignment (`u = 5`, then `u = "x"`) or a guard
/// (`typeof v === "number"`, `Array.isArray(v)`), reads as that arm: a number,
/// string, boolean, interface or array method runs on the arm itself, as in
/// Node. A guard leaving two arms (`wide`) is the near-miss and keeps the
/// union. Type preservation, on the same source: the storage keeps its
/// declared `Option<SmeltUnion..>`, and the guarded function reads every arm
/// typed, with no `SmeltUnknown`.
#[test]
fn optional_union_arm_narrowing() -> TestResult {
    let program = verified_program("optional_union_arm_narrowing", &[])?;
    for expected in [
        "let mut u: Option<SmeltUnion",
        "fn describe(v: Option<SmeltUnion",
    ] {
        ensure(
            program.contains(expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    let describe = program
        .split("fn describe(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .ok_or("`describe` is emitted")?;
    ensure(
        !describe.contains("SmeltUnknown"),
        format!("`describe` reads its arms typed:\n{describe}"),
    )
}

/// A class value stored where an object type is expected
/// (`const o: { version: number } = Config`) is the class, as in JavaScript:
/// a later `Config.version = 9` reads back through `o`, `o.version = 11`
/// writes the class's static, and `Object.keys`, a spread and `for...in`
/// list the static fields only. A class evaluated per call shares the statics
/// of its own evaluation. A static method through an interface or a `Record`
/// cast keeps working; a plain object at the same type is the near-miss. Type
/// preservation, on the same source: the views are structs of `f64` fields.
#[test]
fn class_value_shares_statics() -> TestResult {
    let program = verified_program("class_value_shares_statics", &[])?;
    ensure_local_stores(&program, "o", "version: f64,")?;
    ensure_local_stores(&program, "s", "version: f64, extra: f64,")?;
    ensure(
        program.contains("ConfigSmeltStaticSide(::std::rc::Rc<ConfigSmeltStaticSide>)"),
        "`o` views the statics of `Config`",
    )
}

/// A class in a `for (let ..)` body that reads the head binding, in a body
/// (or a member) that writes it, reads that iteration's binding, and the
/// loop steps from what the body left, as ECMA-262's per-iteration
/// environments give: `1,3,5`, not every value. `continue` before the class
/// still steps the loop. The iteration's binding is a cell the class frames
/// share and the latch copies back; a body that never writes the binding is
/// the near-miss and keeps its plain copy. Type preservation, on the same
/// source: each cell holds its binding at the declared type.
#[test]
fn loop_class_per_iteration_binding() -> TestResult {
    let program = verified_program("loop_class_per_iteration_binding", &[])?;
    for (name, ty) in [("i", "f64"), ("k", "f64"), ("n", "f64")] {
        let field = format!("__smelt_cell_{name}_");
        ensure(
            program.lines().any(|line| {
                line.trim_start().starts_with(&field)
                    && (line.ends_with(&format!(": {ty},"))
                        || line.ends_with(&format!(": ::std::cell::Cell<{ty}>,")))
            }),
            format!("the cell of `{name}` must hold `{ty}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("__smelt_cell_p_"),
        "a binding the body never writes keeps its plain copy",
    )
}

/// An element past the end of a list, a key that is not there and what is taken
/// from an empty list are `undefined` in a generic function, whatever it does
/// with them: tests them, returns them where any value goes, puts them in a list
/// or hands them to another function. One whose elements are always there keeps
/// its type parameter.
#[test]
fn missing_elements_generic() -> TestResult {
    let program = verified_program("missing_elements_generic", &[])?;
    ensure(
        program.contains("fn guarded<"),
        format!("`guarded` is not generic:\n{program}"),
    )
}

/// The same whatever way it goes before it is asked about: through a property, a
/// `Map`, a list, a variable a closure assigns, a function another one returned.
#[test]
fn missing_elements_flows() -> TestResult {
    verified_program("missing_elements_flows", &[])?;
    Ok(())
}

/// The same in a body made for the types of one call.
#[test]
fn missing_elements_instance() -> TestResult {
    verified_program("missing_elements_instance", &[])?;
    Ok(())
}

/// A statement whose values all mention none of the function's type
/// parameters renders the same generic or erased, so its use of the erased
/// carrier (a callback's `unknown` answer tested or serialized, an `any`
/// walked by key) leaves `T` generic. Type preservation: those functions keep
/// their generic signatures. A body that hands a list of `T` to the carrier,
/// and writes through that alias, stays erased: the list sees the write.
#[test]
fn trial_type_param_free_carrier() -> TestResult {
    let program = verified_program("trial_type_param_free_carrier", &[])?;
    for name in ["count_truthy", "describe_all", "lookup"] {
        ensure(
            program.contains(&format!("fn {name}<")),
            format!("`{name}` is not generic:\n{program}"),
        )?;
    }
    ensure(
        program.contains("fn push_marker(items: &SmeltList<SmeltUnknown>)"),
        format!("`push_marker` lifted its `T`:\n{program}"),
    )?;
    Ok(())
}

/// `value instanceof C` on a view asks the object behind it: a subclass, a literal, a
/// class read as an object, an absent value and a generic record's view. The branch
/// then holds the instance itself, so a write through it reaches the object. The class
/// is a case of the view's enum, or a name its trait answers, never an erased value.
#[test]
fn instance_of_a_view() -> TestResult {
    let program = verified_program("instance_of_a_view", &[])?;
    ensure(
        program.contains("NamedSmeltView::Cat(_)"),
        format!("the test of a closed view names its cases:\n{program}"),
    )?;
    ensure(
        program.contains(".smelt_viewed_class(), \"Sub\")"),
        format!("the test of an open view asks for the class:\n{program}"),
    )
}

/// `structuredClone` of an instance seen as its base class or as an interface copies
/// the fields of the class it was built as; one object seen twice is copied once.
///
/// In Node the copy has no class, so no output can show its methods. A typed copy
/// keeps the class here, and then its method slots have to be its own.
#[test]
fn structured_clone_of_a_hierarchy() -> TestResult {
    let program = verified_program("structured_clone_of_a_hierarchy", &[])?;
    ensure(
        program.contains("downgrade(&smelt_copy.0)"),
        format!("the copy binds its own method slots:\n{program}"),
    )
}

/// A function above the class it tests for, in the same module or in one of an import
/// cycle, narrows to it as a function below the class does.
#[test]
fn instance_of_a_later_class() -> TestResult {
    verified_program("instance_of_a_later_class", &["cat.ts"])?;
    Ok(())
}

/// `structuredClone` of an untyped value answers plain objects: no class, method or
/// symbol key stays, a getter's answer is stored, an error keeps its standard name, a
/// shared object and a cycle stay one, a function or a symbol throws.
#[test]
fn structured_clone_of_untyped_values() -> TestResult {
    verified_program("structured_clone_of_untyped_values", &[]).map(drop)
}

/// `String(value)` answers the tag of a host object and of an own
/// `Symbol.toStringTag`; `Object.assign` onto an untyped value stores what the
/// source's getters answer and runs the target's setters.
#[test]
fn tags_and_copies_of_untyped_values() -> TestResult {
    verified_program("tags_and_copies_of_untyped_values", &[]).map(drop)
}

/// A setter that throws behind a record or an untyped value reaches the `catch`, as
/// the refusal of a property with only a getter does.
#[test]
fn accessor_writes_in_a_try() -> TestResult {
    verified_program("accessor_writes_in_a_try", &[]).map(drop)
}

/// The same through a prototype, a class's own statics and a set-only property.
#[test]
fn inherited_accessor_writes_in_a_try() -> TestResult {
    verified_program("inherited_accessor_writes_in_a_try", &[]).map(drop)
}

/// A refused change of a frozen, sealed or non-extensible object names the key and the
/// object as Node does, and refuses no setter and no private field.
#[test]
fn frozen_writes_name_the_object() -> TestResult {
    verified_program("frozen_writes_name_the_object", &[]).map(drop)
}

/// A class seen as `any` reads and writes its static accessors, which are no keys of
/// it, and an inherited one runs with the class as `this`.
#[test]
fn static_accessors_through_any() -> TestResult {
    verified_program("static_accessors_through_any", &[]).map(drop)
}

/// A type parameter answers `typeof` as its constraint does, and `null` stays where
/// `"undefined"` is excluded.
#[test]
fn typeof_of_a_bounded_type_parameter() -> TestResult {
    verified_program("typeof_of_a_bounded_type_parameter", &[]).map(drop)
}

/// `in` and `Object.hasOwn` of a class value see its static fields.
#[test]
fn class_statics_answer_in() -> TestResult {
    verified_program("class_statics_answer_in", &[]).map(drop)
}

/// `typeof` of a class seen through an interface is `"function"`, also inside an
/// optional and a union, and neither branch of the test loses the interface.
#[test]
fn typeof_of_a_class_seen_through_an_interface() -> TestResult {
    let program = verified_program("typeof_of_a_class_seen_through_an_interface", &[])?;
    ensure(
        program.contains("LabeledSmeltView::HolderSmeltStaticSide(_)"),
        format!("`typeof` asks which case the view holds:\n{program}"),
    )
}

/// A refused list method names the element Node's algorithm stops at, for every method,
/// level and length.
#[test]
fn refused_list_changes() -> TestResult {
    verified_program("refused_list_changes", &[]).map(drop)
}

/// A frozen object refuses a write through a union, a type parameter, a computed key, a
/// setter's field, a destructuring, `Object.assign` and an alias in another object.
#[test]
fn frozen_writes_everywhere() -> TestResult {
    verified_program("frozen_writes_everywhere", &[]).map(drop)
}

/// A refused write, new property or `delete` of a record, an instance, a list, a
/// dictionary, a map, a function, a date and an untyped value.
#[test]
fn frozen_objects_of_every_kind() -> TestResult {
    verified_program("frozen_objects_of_every_kind", &[]).map(drop)
}

/// The level of maps, sets, dates, functions and buffers, and of an object whose
/// properties or prototype `Object` redefines.
#[test]
fn frozen_host_objects() -> TestResult {
    verified_program("frozen_host_objects", &[]).map(drop)
}

/// `Object.freeze` and the like passed on as functions; `defineProperty` of a property
/// that is there, and of one a number names.
#[test]
fn integrity_functions_as_values() -> TestResult {
    verified_program("integrity_functions_as_values", &[]).map(drop)
}

/// Guards of an object the module holds, of an operation inside a `try`, and none of a
/// typed array.
#[test]
fn frozen_writes_out_of_the_way() -> TestResult {
    verified_program("frozen_writes_out_of_the_way", &[]).map(drop)
}

/// Changes of a frozen dictionary, object, list, instance and union that a closure
/// captured.
#[test]
fn frozen_captured_objects() -> TestResult {
    verified_program("frozen_captured_objects", &[]).map(drop)
}

/// A field a class defines on an instance its base froze: defined, not written.
#[test]
fn fields_on_a_frozen_instance() -> TestResult {
    verified_program("fields_on_a_frozen_instance", &[]).map(drop)
}

/// A class held by a value without a type reaches an interface as the class itself.
#[test]
fn classes_through_untyped_values() -> TestResult {
    verified_program("classes_through_untyped_values", &[]).map(drop)
}

/// A record or an instance reaches a second interface through a value without a type.
#[test]
fn second_views_through_untyped_values() -> TestResult {
    verified_program("second_views_through_untyped_values", &[]).map(drop)
}

/// `const { parse } = JSON` reads the members of the global.
#[test]
fn destructured_globals() -> TestResult {
    verified_program("destructured_globals", &[]).map(drop)
}

/// A `sort` comparator that takes one item, or none.
#[test]
fn short_comparators() -> TestResult {
    verified_program("short_comparators", &[]).map(drop)
}

/// `Object.hasOwn`, `hasOwnProperty` and `in` of the elements of a typed array.
#[test]
fn typed_array_own_elements() -> TestResult {
    verified_program("typed_array_own_elements", &[]).map(drop)
}

/// `process.env` held, passed on, taken apart and written.
#[test]
fn process_env_values() -> TestResult {
    verified_program("process_env_values", &[]).map(drop)
}

/// `Math.pow`, `atan2`, `imul`, `hypot` and `clz32` as values.
#[test]
fn math_function_values() -> TestResult {
    verified_program("math_function_values", &[]).map(drop)
}

/// `Object.assign`, `create`, `getPrototypeOf` and `setPrototypeOf` as values.
#[test]
fn object_function_values() -> TestResult {
    verified_program("object_function_values", &[]).map(drop)
}

/// An untyped object read as a typed dictionary is that object.
#[test]
fn untyped_objects_as_dictionaries() -> TestResult {
    verified_program("untyped_objects_as_dictionaries", &[]).map(drop)
}

/// Objects with a getter, proxies, frozen objects, and dictionaries of lists and
/// maps; a conversion that throws half way changes nothing.
#[test]
fn untyped_objects_of_each_kind_as_dictionaries() -> TestResult {
    verified_program("untyped_objects_of_each_kind_as_dictionaries", &[]).map(drop)
}

/// A value of another type written into a typed dictionary through an untyped name: both
/// names have it.
#[test]
fn dictionary_write_of_another_type() -> TestResult {
    verified_program("dictionary_write_of_another_type", &[]).map(drop)
}

/// A value of another type converts at a typed read where that prints what Node prints.
#[test]
fn dictionary_reads_that_print_the_same() -> TestResult {
    verified_program("dictionary_reads_that_print_the_same", &[]).map(drop)
}

/// `undefined` under a key reads at the dictionary's type as a missing key does.
#[test]
fn undefined_under_a_dictionary_key() -> TestResult {
    verified_program("undefined_under_a_dictionary_key", &[]).map(drop)
}

/// A spread, an `Object.assign`, a rest and a `structuredClone` copy such a value too.
#[test]
fn copies_of_a_dictionary_with_another_type() -> TestResult {
    verified_program("copies_of_a_dictionary_with_another_type", &[]).map(drop)
}

/// Such a value read at the dictionary's type throws a `TypeError` that `catch` gets.
#[test]
fn typed_read_of_another_type_in_a_dictionary() -> TestResult {
    verify_decided_difference("typed_read_of_another_type_in_a_dictionary")
}

/// A class has no JSON text, nested or behind an interface, and is printed as a class.
#[test]
fn class_values_in_json_and_console() -> TestResult {
    verified_program("class_values_in_json_and_console", &[]).map(drop)
}

/// A class behind an interface, printed in a program that has no untyped value.
#[test]
fn typed_class_seen_as_an_object_printed() -> TestResult {
    verified_program("typed_class_seen_as_an_object_printed", &[]).map(drop)
}

/// A value a typed list cannot hold, written through an untyped name: the untyped
/// name keeps it, whatever the write.
#[test]
fn list_writes_of_another_type() -> TestResult {
    verified_program("list_writes_of_another_type", &[]).map(drop)
}

/// The same writes where the records are live.
#[test]
fn list_writes_of_another_type_with_live_records() -> TestResult {
    verified_program("list_writes_of_another_type_with_live_records", &[]).map(drop)
}

/// `Date.now()` and `Date.UTC()` divide and scale as numbers, and hold fractions.
#[test]
fn date_numbers() -> TestResult {
    verified_program("date_numbers", &[]).map(drop)
}

/// So does the index a callback or an iterator gives.
#[test]
fn index_numbers() -> TestResult {
    verified_program("index_numbers", &[]).map(drop)
}

/// The index of a callback is a position, whatever the callback does with it or
/// with the list, and whoever else calls it.
#[test]
fn callback_positions() -> TestResult {
    verified_program("callback_positions", &[]).map(drop)
}

/// Which text names an element, and what `for...in` over a typed array visits.
#[test]
fn canonical_element_keys() -> TestResult {
    verified_program("canonical_element_keys", &[]).map(drop)
}

/// A class named as a value inside its own bodies.
#[test]
fn own_class_name_as_value() -> TestResult {
    verified_program("own_class_name_as_value", &[]).map(drop)
}

/// The refusal comes after the value of the write is evaluated.
#[test]
fn frozen_write_order() -> TestResult {
    verified_program("frozen_write_order", &[]).map(drop)
}

/// The keys a value owns: the ones its kind hides, statics, prototypes, and one list
/// behind `getOwnPropertyNames`, `Reflect.ownKeys` and `hasOwn`.
#[test]
fn own_property_names() -> TestResult {
    verified_program("own_property_names", &[]).map(drop)
}

/// `Object.hasOwn`, `in` and `getOwnPropertyNames` agree on what a function owns:
/// only a `function` or a class has a `prototype`, not an arrow, a method or a builtin.
#[test]
fn function_own_names() -> TestResult {
    verified_program("function_own_names", &[]).map(drop)
}

/// The functions of `Object`, `Reflect`, `Promise` and the prototypes read as values.
#[test]
fn builtin_functions_as_values() -> TestResult {
    verified_program("builtin_functions_as_values", &[]).map(drop)
}

/// A class expression bound to a name in a function, and classes that share a name.
#[test]
fn class_expression_own_name() -> TestResult {
    verified_program("class_expression_own_name", &[]).map(drop)
}

/// An untyped call brings its arguments in one list, and each is taken out of it once.
#[test]
fn arguments_taken_once() -> TestResult {
    verified_program("arguments_taken_once", &[]).map(drop)
}

/// A pair that becomes a value of no known type is computed once, not once for
/// each of its items.
#[test]
fn pair_evaluated_once() -> TestResult {
    verify_node_parity("pair_evaluated_once")
}

/// A field several arms of a union have, each at its own type, is written where the
/// value is known to be one of them.
#[test]
fn union_field_written() -> TestResult {
    verified_program("union_field_written", &[]).map(drop)
}

/// What a test of a union said is known where it is kept in a `const`, and after a
/// branch that leaves.
#[test]
fn union_test_kept() -> TestResult {
    verified_program("union_test_kept", &[]).map(drop)
}

/// A conditional whose two sides are different arms of a union answers the union.
#[test]
fn union_in_conditional() -> TestResult {
    verified_program("union_in_conditional", &[]).map(drop)
}

/// An element that a variable refers to in its list is thrown.
#[test]
fn held_element_thrown() -> TestResult {
    verified_program("held_element_thrown", &[]).map(drop)
}

/// A list that a closure captures is replaced right after a write that may throw.
#[test]
fn list_replaced_after_checked_write() -> TestResult {
    verified_program("list_replaced_after_checked_write", &[]).map(drop)
}

/// A write by index through an `unknown` that is an array reaches the array.
#[test]
fn erased_list_written() -> TestResult {
    verified_program("erased_list_written", &[]).map(drop)
}

/// A variable that a closure sets to `undefined` after the checker narrowed it is
/// read as it is where a use takes the absence.
#[test]
fn variable_cleared_by_closure() -> TestResult {
    verified_program("variable_cleared_by_closure", &[]).map(drop)
}

/// An untyped value read as a number, a text, a truth value, a function, a list
/// and a dictionary, from each kind of value it may hold.
#[test]
fn untyped_reads() -> TestResult {
    verified_program("untyped_reads", &[]).map(drop)
}

/// `%` of every pair of awkward numbers: `-0`, fractions, `NaN`, the infinities
/// and whole numbers past 2^53 and 2^63.
#[test]
fn number_remainder() -> TestResult {
    verified_program("number_remainder", &[]).map(drop)
}

/// Lists of records marked `@columns`, stored as one array per field:
/// every kind of loop, a list that grows while it is walked, a second name of one, and
/// the same lists beside conversions, clones, classes and other types.
#[test]
fn record_columns() -> TestResult {
    for (name, record) in [
        ("record_columns", "Reading"),
        ("record_columns_conversions", "Sample"),
        ("record_columns_classes", "Hit"),
        ("record_columns_marks", "Step"),
        ("record_columns_strings", "Reading"),
        ("record_columns_ends", "Row"),
    ] {
        let source = verified_program(name, &[])?;
        ensure(
            source.contains(&format!("SmeltColumns<{record}>")),
            format!("{name}: the lists of `{record}` keep whole records"),
        )?;
    }
    Ok(())
}

/// Lists whose records are sorted, removed, copied, compared or given to a generic
/// function keep whole records, marked or not.
#[test]
fn record_columns_kept_whole() -> TestResult {
    let source = verified_program("record_columns_kept_whole", &[])?;
    ensure(
        !source.contains("SmeltColumns"),
        "a list whose records are used whole is stored by field",
    )
}

/// A call that answers its own receiver does the same with its answer unused.
#[test]
fn unused_receivers() -> TestResult {
    verified_program("unused_receivers", &[]).map(drop)
}

/// Every kind of value cast to a text (`value as T`), in each kind of use.
#[test]
fn cast_to_string() -> TestResult {
    verify_decided_difference("cast_to_string")
}

/// Every kind of value cast to a number (`value as T`), in each kind of use.
#[test]
fn cast_to_number() -> TestResult {
    verify_decided_difference("cast_to_number")
}

/// Every kind of value cast to a truth value (`value as T`), in each kind of use.
#[test]
fn cast_to_boolean() -> TestResult {
    verified_program("cast_to_boolean", &[]).map(drop)
}

/// A `const` that holds a cast throws for `null` at the first read that needs the type, not
/// where it is declared: a loop, a closure, a branch or a throw may come before it.
#[test]
fn cast_read_later() -> TestResult {
    verified_program("cast_read_later", &[]).map(drop)
}

/// A method that changes a list, called on a cast of an untyped name of it, changes the
/// list every name has, and a value without the method throws.
#[test]
fn cast_list_changed() -> TestResult {
    verified_program("cast_list_changed", &[]).map(drop)
}

/// Every kind of value cast to a list (`value as T`), in each kind of use.
#[test]
fn cast_to_list() -> TestResult {
    verify_decided_difference("cast_to_list")
}

/// Every kind of value cast to a object (`value as T`), in each kind of use.
#[test]
fn cast_to_object() -> TestResult {
    verify_decided_difference("cast_to_object")
}

/// The value a `Map` has for a key, with the `Map` written in each way and by each
/// name before and after its last use.
#[test]
fn map_value_in_place() -> TestResult {
    verified_program("map_value_in_place", &[]).map(drop)
}

/// A test for `undefined` or `null` with the absent value on the left.
#[test]
fn absence_on_the_left() -> TestResult {
    verified_program("absence_on_the_left", &[]).map(drop)
}

/// A list and a `Map` written right after a choice whose branches use a value in them
/// last.
#[test]
fn last_use_in_a_branch() -> TestResult {
    verified_program("last_use_in_a_branch", &[]).map(drop)
}

/// The names a function's body or a block declares are bound for all of it, also in a
/// closure above the declaration, and end with it.
#[test]
fn names_of_a_block() -> TestResult {
    let modules = [
        "arrows.ts",
        "captured.ts",
        "facts.ts",
        "read_ahead.ts",
        "read_ahead_of_two.ts",
        "wrong_value.ts",
    ];
    verified_program("names_of_a_block", &modules).map(drop)
}

/// The types a body or a block declares are its own ones for all of it, named above
/// their declaration or not, extended and implemented, and end with it.
#[test]
fn types_of_a_block() -> TestResult {
    let modules = [
        "block_ahead.ts",
        "ended.ts",
        "extended.ts",
        "merged.ts",
        "named_ahead.ts",
        "nested_ahead.ts",
        "used_around.ts",
    ];
    verified_program("types_of_a_block", &modules).map(drop)
}

/// An object or list literal passed to a method, a static, private or `super` one, a
/// function in a field or a local one, also as an item of a rest list, inside another
/// literal and as the branch of a choice.
#[test]
fn literal_arguments() -> TestResult {
    verified_program("literal_arguments", &[]).map(drop)
}

/// A literal passed to a method of a generic class, to an overloaded one, and through an
/// interface, a base class or a union of classes.
#[test]
fn literal_callees() -> TestResult {
    verified_program("literal_callees", &[]).map(drop)
}

/// A literal passed to a method with methods, getters and shared objects in it, kept and
/// written later, and one that spreads an object with more keys than the parameter declares.
#[test]
fn literal_objects() -> TestResult {
    verified_program("literal_objects", &[]).map(drop)
}

/// What tells the objects of a union apart is an enum where every text in it is known,
/// also in a union that holds itself, and a `switch` on a text compares the text.
#[test]
fn union_tags() -> TestResult {
    let program = verified_program("union_tags", &[])?;
    ensure(
        !program.contains("to_string_lossy().as_str()"),
        "a switch makes a Rust string of its text",
    )?;
    ensure(
        program.contains("CallOrNameOrNumberOrMore::Call => {"),
        format!("the tag of a union that holds itself is a text:\n{program}"),
    )
}

/// Functions without a written result type that return object literals: callbacks,
/// declarations, constants, methods, `async` functions and generators. Each answers a
/// struct, so no literal is built as a dictionary but the rows of `people`: a list
/// without a type is no function's answer.
#[test]
fn inferred_results() -> TestResult {
    let program = verified_program(
        "inferred_results",
        &[
            "blocks.ts",
            "lists.ts",
            "functions.ts",
            "promises.ts",
            "same.ts",
        ],
    )?;
    let untyped = program
        .lines()
        .filter(|line| line.contains("SmeltRecord<JsString, SmeltUnknown> = SmeltRecord::from([("))
        .filter(|line| !line.contains(r#"smelt_text!("age")"#))
        .count();
    ensure(
        untyped == 0,
        format!("{untyped} object literals are untyped"),
    )
}

/// The keys of an object a function without a written result type returns: their order,
/// whatever is spread into it, those written or deleted later, those that may be
/// `undefined`, and those its type does not know.
#[test]
fn inferred_result_keys() -> TestResult {
    verify_node_parity_with(
        "inferred_result_keys",
        &[
            "order.ts",
            "branches.ts",
            "reads.ts",
            "writes.ts",
            "absent.ts",
            "spreads.ts",
            "wider.ts",
            "intersections.ts",
            "parameters.ts",
            "numbers.ts",
            "inherited.ts",
            "signatures.ts",
        ],
    )
}

/// What a getter answers, and a function declared in a function.
#[test]
fn inferred_result_accessors() -> TestResult {
    let program = verified_program("inferred_result_accessors", &[])?;
    let row = generated_fn(&program, "outer")?;
    ensure(
        !row.contains("SmeltRecord<JsString, SmeltUnknown>"),
        format!("the functions in `outer` answer structs:\n{row}"),
    )
}

/// What an override answers through its base, with other keys or another order.
#[test]
fn inferred_result_overrides() -> TestResult {
    verify_node_parity("inferred_result_overrides")
}

/// A `forEach` callback that returns or throws early, and what it assigns.
#[test]
fn exits_in_for_each() -> TestResult {
    verify_node_parity("exits_in_for_each")
}

/// The keys of an object that the type of the place it is in does not declare.
#[test]
fn undeclared_keys() -> TestResult {
    verify_node_parity("undeclared_keys")
}

/// Such an object stays one object in a list, a `Set`, a `Map`, under a second name and
/// where a declared type takes it or the function that returns it.
#[test]
fn inferred_result_identity() -> TestResult {
    verify_node_parity_with(
        "inferred_result_identity",
        &[
            "lists_of_one.ts",
            "bound.ts",
            "placed.ts",
            "called.ts",
            "flows.ts",
            "declared.ts",
            "handed.ts",
        ],
    )
}

/// Such an object with a property of any type, with a method, a getter or a closure, and
/// one a generic function returns.
#[test]
fn inferred_result_members() -> TestResult {
    verify_node_parity_with(
        "inferred_result_members",
        &[
            "unknown.ts",
            "this.ts",
            "generic.ts",
            "copied.ts",
            "parameters_of.ts",
        ],
    )
}
