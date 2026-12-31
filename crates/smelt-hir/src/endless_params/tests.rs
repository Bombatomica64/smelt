//! Which parameters have no end of instances.

use serde_json::Value;

use super::EndlessParams;
use crate::{
    Crate, Field, FileId, Interface, Item, Language, Module, SourceFile, Span, Type, TypeId,
    TypeInterner, TypeParamDef, Visibility,
};

/// Adds `interface name<T..> { at0: field0; .. }` to `krate`, whose fields `held` makes of the
/// types of the parameters.
fn declare(
    krate: &mut Crate,
    name: &str,
    params: usize,
    held: impl FnOnce(&mut Crate, &[TypeId]) -> Vec<TypeId>,
) {
    let span = Span::new(FileId(0), 0, 0);
    let names: Vec<_> = (0..params)
        .map(|at| krate.symbols.intern(&format!("{name}T{at}")))
        .collect();
    let types: Vec<TypeId> = names
        .iter()
        .map(|own| krate.types.intern(Type::TypeParam { name: *own }))
        .collect();
    let fields = held(krate, &types)
        .into_iter()
        .enumerate()
        .map(|(at, ty)| Field {
            name: krate.symbols.intern(&format!("at{at}")),
            ty,
            span,
            visibility: Visibility::Public,
            optional: true,
        })
        .collect();
    let type_params = names.into_iter().map(|own| TypeParamDef {
        name: own,
        constraint: None,
        default: None,
        span,
        implicit_param: None,
        callable_view: None,
    });
    let interface = Interface {
        name: krate.symbols.intern(name),
        span,
        type_params: type_params.collect(),
        extends: Vec::new(),
        fields,
        methods: Vec::new(),
        index: None,
        decode_facts: Vec::new(),
    };
    krate.items.push(Item::Interface(interface));
}

/// `name<args>`.
fn instance(krate: &mut Crate, name: &str, args: Vec<TypeId>) -> TypeId {
    let name = krate.symbols.intern(name);
    krate.types.intern(Type::Class { name, args })
}

/// The parameters of `krate` without an end of instances, as `Interface.position`.
fn endless(krate: &Crate) -> Vec<String> {
    let mut found = EndlessParams::default();
    found.extend_from(krate);
    let each = found.0.iter();
    each.flat_map(|(name, own)| own.params.keys().map(move |at| format!("{name}.{at}")))
        .collect()
}

/// `AnTT` runs the same cases on the model that `proofs/src/Endless.antt` proves.
#[test]
fn the_endless_parameters_are_those_of_the_shared_cases() -> Result<(), String> {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/endless.json"
    ));
    let file: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let names = |list: &Value| -> Vec<String> {
        let list = list.as_array().into_iter().flatten();
        list.filter_map(Value::as_str).map(str::to_owned).collect()
    };
    let cases = file["cases"].as_array().map_or(&[][..], Vec::as_slice);
    let mut wrong = Vec::new();
    for case in cases {
        let edges = case["edges"].as_array().into_iter().flatten().map(names);
        let edges: Vec<Vec<String>> = edges.collect();
        let mut krate = Crate::default();
        // Each parameter is that of an interface of its name.
        for param in names(&case["params"]) {
            declare(&mut krate, &param, 1, |krate, own| {
                let own_edges = edges.iter().filter(|edge| edge.first() == Some(&param));
                let mut held = own.to_vec();
                for edge in own_edges {
                    if let ([_, step, to], [own]) = (edge.as_slice(), own) {
                        let argument = match step.as_str() {
                            "grows" => krate.types.intern(Type::List(*own)),
                            _ => *own,
                        };
                        held.push(instance(krate, to, vec![argument]));
                    }
                }
                held
            });
        }
        let mut expected = names(&case["endless"]);
        expected.sort();
        let expected: Vec<String> = expected.iter().map(|own| format!("{own}.0")).collect();
        let found = endless(&krate);
        if found != expected {
            wrong.push(format!("{}: {found:?}, not {expected:?}", case["name"]));
        }
    }
    if cases.is_empty() || !wrong.is_empty() {
        return Err(format!("{} cases, wrong: {wrong:?}", cases.len()));
    }
    Ok(())
}

/// What an argument does with a parameter: only one that is larger than it grows.
#[test]
fn an_argument_grows_when_the_parameter_is_a_part_of_it() {
    /// An argument by its spelling, how it is made, and whether it grows.
    type Argument = (&'static str, fn(&mut TypeInterner, TypeId) -> Type, bool);
    let cases: [Argument; 6] = [
        ("string", |_, _| Type::String, false),
        (
            "T[keyof T]",
            |_, own| Type::IndexedAccess {
                object: own,
                index: own,
            },
            false,
        ),
        ("Partial<T>", |_, own| Type::Mapped(own), false),
        ("T[]", |_, own| Type::List(own), true),
        ("[T, T]", |_, own| Type::Tuple(vec![own, own]), true),
        (
            "Partial<T[]>",
            |types, own| Type::Mapped(types.intern(Type::List(own))),
            true,
        ),
    ];
    for (name, make, grows) in cases {
        let mut krate = Crate::default();
        declare(&mut krate, "Nest", 1, |krate, own| {
            let given = own.iter().map(|own| {
                let made = make(&mut krate.types, *own);
                krate.types.intern(made)
            });
            let given = given.collect();
            // Wherever it is held: here in a list.
            let next = instance(krate, "Nest", given);
            vec![krate.types.intern(Type::List(next))]
        });
        assert_eq!(endless(&krate).is_empty(), !grows, "{name}");
    }
}

/// `interface Level<K, T> { below?: Level<K, T[]> }` keeps `K`, and `interface Swap<K, T>
/// { next?: Swap<T[], K> }` neither.
#[test]
fn a_parameter_is_asked_for_by_its_position() {
    let mut krate = Crate::default();
    for (name, is_swapped) in [("Level", false), ("Swap", true)] {
        declare(&mut krate, name, 2, |krate, own| {
            let [key, item] = own else {
                return Vec::new();
            };
            let larger = krate.types.intern(Type::List(*item));
            let args = if is_swapped {
                vec![larger, *key]
            } else {
                vec![*key, larger]
            };
            vec![instance(krate, name, args)]
        });
    }
    assert_eq!(endless(&krate), ["Level.1", "Swap.0", "Swap.1"]);
}

/// Every type of the name is the same one, and the other argument stays.
#[test]
fn an_erased_parameter_is_unknown_in_every_type() {
    let mut krate = Crate::default();
    declare(&mut krate, "Level", 2, |krate, own| {
        let [key, item] = own else {
            return Vec::new();
        };
        let larger = krate.types.intern(Type::List(*item));
        vec![instance(krate, "Level", vec![*key, larger])]
    });
    let mut found = EndlessParams::default();
    assert!(found.extend_from(&krate));
    assert!(!found.extend_from(&krate));
    let mut again = Crate::default();
    found.erase_in(&mut again);
    let [text, number, unknown] =
        [Type::String, Type::Float, Type::Unknown].map(|ty| again.types.intern(ty));
    let level = instance(&mut again, "Level", vec![text, number]);
    assert_eq!(level, instance(&mut again, "Level", vec![text, unknown]));
    assert_ne!(level, instance(&mut again, "Level", vec![number, unknown]));
}

/// In a Python module it is any value of Python.
#[test]
fn an_erased_parameter_is_any_value_of_its_language() {
    for (language, any) in [
        (Language::TypeScript, Type::Unknown),
        (Language::Python, Type::PyValue),
    ] {
        let mut krate = Crate::default();
        krate.push_module(Module::new(
            "main",
            SourceFile {
                file: FileId(0),
                path: "main".into(),
                language,
            },
        ));
        declare(&mut krate, "Nest", 1, |krate, own| {
            let given = own.iter().map(|own| krate.types.intern(Type::List(*own)));
            let given = given.collect();
            vec![instance(krate, "Nest", given)]
        });
        let mut found = EndlessParams::default();
        assert!(found.extend_from(&krate));
        let mut again = Crate::default();
        found.erase_in(&mut again);
        let [text, erased] = [Type::String, any].map(|ty| again.types.intern(ty));
        let nest = instance(&mut again, "Nest", vec![text]);
        let class = again.symbols.intern("Nest");
        assert_eq!(
            again.types.get(nest),
            Some(&Type::Class {
                name: class,
                args: vec![erased]
            }),
            "{language:?}"
        );
        assert_eq!(again.types.erased_positions(class), [0]);
    }
}
