//! Unit tests for the binding matcher (`match_types`), the substitution
//! check (`substitution_matches`) and the callback-shape rules of
//! [`super`].

use smelt_hir::{FileId, OriginalNameTable, Span, SymbolInterner, TypeInterner, TypeParamDef};
use smelt_mir::{BlockId, FuncId, HirOrigin, LocalDecl, LocalId, LocalKind};

use super::*;

/// A zero-width span for synthetic test MIR.
fn span() -> Span {
    Span::new(FileId(0), 0, 0)
}

/// Build a function named `Symbol(id)` declaring `type_params` and one local
/// per parameter type; its table id is assigned by `Mir::push_function`.
fn function_with_params(
    id: u32,
    type_params: &[Symbol],
    param_types: &[TypeId],
    return_ty: TypeId,
) -> MirFunction {
    MirFunction {
        id: FuncId::SYNTHETIC,
        name: Symbol(id),
        type_params: type_params
            .iter()
            .map(|name| TypeParamDef {
                name: *name,
                constraint: None,
                default: None,
                span: span(),
                implicit_param: None,
                callable_view: None,
            })
            .collect(),
        origin: HirOrigin::Body(smelt_hir::BodyId(id)),
        language: smelt_hir::Language::TypeScript,
        is_async: false,
        is_generator: false,
        is_test: false,
        can_throw: false,
        is_module_body: false,
        params: (0..param_types.len())
            .map(|index| LocalId(u32::try_from(index).expect("test parameter count")))
            .collect(),
        rest: None,
        required_params: None,
        length: None,
        return_ty,
        locals: param_types
            .iter()
            .map(|ty| LocalDecl {
                ty: *ty,
                kind: LocalKind::Param { symbol: None },
                span: span(),
                init: smelt_mir::LocalInit::Definite,
            })
            .collect(),
        blocks: Vec::new(),
        entry: BlockId(0),
    }
}

/// Read a local as a by-copy argument operand.
fn local_arg(index: u32) -> Operand {
    Operand::Copy(Place::Local(LocalId(index)))
}

/// Construct a MIR shell whose interners are sufficient for type matching.
fn mir_with_types(types: TypeInterner) -> Mir {
    Mir::new(
        types,
        SymbolInterner::default(),
        OriginalNameTable::default(),
    )
}

/// Construct ordered bindings for one type parameter.
fn one_binding(name: Symbol) -> CalleeTypeParamBindings {
    CalleeTypeParamBindings {
        bindings: IndexMap::from([(name, TypeParamBinding::Unbound)]),
    }
}

#[test]
fn concrete_direct_evidence_survives_erased_callback_evidence() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let unknown = types.intern(Type::Unknown);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, type_param, float, &own, &mut bindings);
    match_types(&mir, type_param, unknown, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(float))
    );
    assert!(bindings.all_concrete());
}

#[test]
fn conflicting_composite_arguments_are_distinct_from_erasure() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::List(type_param));
    let actual_float = types.intern(Type::List(float));
    let actual_string = types.intern(Type::List(string));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, declared, actual_float, &own, &mut bindings);
    match_types(&mir, declared, actual_string, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Conflict {
            first: float,
            second: string,
        })
    );
    assert!(!bindings.all_concrete());
}

#[test]
fn callback_return_can_bind_a_type_parameter() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::Function(FunctionType {
        params: Vec::new(),
        rest: None,
        required_params: Some(0),
        mutable_params: Vec::new(),
        return_ty: type_param,
        is_async: false,
        may_throw: false,
    }));
    let actual = types.intern(Type::Function(FunctionType {
        params: Vec::new(),
        rest: None,
        required_params: Some(0),
        mutable_params: Vec::new(),
        return_ty: float,
        is_async: false,
        may_throw: false,
    }));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, declared, actual, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(float))
    );
}

#[test]
fn dictionary_binds_key_and_value_parameters() {
    let mut types = TypeInterner::default();
    let string = types.intern(Type::String);
    let float = types.intern(Type::Float);
    let key_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let value_param = types.intern(Type::TypeParam { name: Symbol(1) });
    let declared = types.intern(Type::Dict(key_param, value_param));
    let actual = types.intern(Type::Dict(string, float));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0), Symbol(1)]);
    let mut bindings = CalleeTypeParamBindings {
        bindings: IndexMap::from([
            (Symbol(0), TypeParamBinding::Unbound),
            (Symbol(1), TypeParamBinding::Unbound),
        ]),
    };

    match_types(&mir, declared, actual, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(string))
    );
    assert_eq!(
        bindings.get(Symbol(1)),
        Some(TypeParamBinding::Concrete(float))
    );
}

#[test]
fn resolves_literal_types_without_emitter_state() {
    let mut types = TypeInterner::default();
    let bool_ty = types.intern(Type::Bool);
    let int_ty = types.intern(Type::Int);
    let float_ty = types.intern(Type::Float);
    let string_ty = types.intern(Type::String);
    let none_ty = types.intern(Type::UNDEFINED);
    let null_ty = types.intern(Type::NULL);
    let symbol_ty = types.intern(Type::Symbol);
    let mir = mir_with_types(types);

    assert_eq!(
        literal_type(&mir, smelt_hir::Language::TypeScript, &Constant::Bool(true)),
        Some(bool_ty)
    );
    assert_eq!(
        literal_type(&mir, smelt_hir::Language::TypeScript, &Constant::Int(1)),
        Some(int_ty)
    );
    assert_eq!(
        literal_type(&mir, smelt_hir::Language::TypeScript, &Constant::Float(1.0)),
        Some(float_ty)
    );
    assert_eq!(
        literal_type(
            &mir,
            smelt_hir::Language::TypeScript,
            &Constant::String("value".to_owned())
        ),
        Some(string_ty)
    );
    assert_eq!(
        literal_type(&mir, smelt_hir::Language::TypeScript, &Constant::None),
        Some(null_ty)
    );
    assert_eq!(
        literal_type(&mir, smelt_hir::Language::TypeScript, &Constant::Undefined),
        Some(none_ty)
    );
    assert_eq!(
        literal_type(
            &mir,
            smelt_hir::Language::TypeScript,
            &Constant::Symbol("key".to_owned())
        ),
        Some(symbol_ty)
    );
}

#[test]
fn union_evidence_is_unsupported_instead_of_positionally_zipped() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::Union(vec![type_param, string]));
    let actual = types.intern(Type::Union(vec![float, string]));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, declared, actual, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Unsupported(
            BindingUnsupportedReason::Union
        ))
    );
}

#[test]
fn function_arity_mismatch_is_unsupported() {
    // Requirement history: this used to pin that ANY arity mismatch is
    // `Unsupported`. A callback declaring FEWER parameters than its slot
    // is valid TypeScript (JavaScript drops the surplus arguments), so it
    // now contributes evidence for the positions it declares and leaves
    // the rest `Unbound` (see `shorter_callback_binds_declared_positions`),
    // which still demotes the call site unless another argument pins the
    // parameter. A callback declaring MORE parameters than its slot stays
    // unsupported, which is what this test pins.
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::Function(FunctionType {
        params: vec![type_param],
        rest: None,
        required_params: Some(1),
        mutable_params: Vec::new(),
        return_ty: float,
        is_async: false,
        may_throw: false,
    }));
    let actual = types.intern(Type::Function(FunctionType {
        params: vec![float, float],
        rest: None,
        required_params: Some(2),
        mutable_params: Vec::new(),
        return_ty: float,
        is_async: false,
        may_throw: false,
    }));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, declared, actual, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Unsupported(
            BindingUnsupportedReason::FunctionShape
        ))
    );
}

#[test]
fn shorter_callback_binds_declared_positions() {
    // `acc => acc + 'x'` against `(value: T, index: number) => T`.
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::Function(FunctionType {
        params: vec![type_param, float],
        rest: None,
        required_params: Some(2),
        mutable_params: Vec::new(),
        return_ty: type_param,
        is_async: false,
        may_throw: false,
    }));
    let actual = types.intern(Type::Function(FunctionType {
        params: vec![string],
        rest: None,
        required_params: Some(1),
        mutable_params: Vec::new(),
        return_ty: string,
        is_async: false,
        may_throw: false,
    }));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, declared, actual, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(string))
    );
    assert!(substitution_matches(&mir, declared, actual, &bindings));
}

/// A throwing callback at a non-throwing slot (`callIt<T>(mk: () => T)`
/// fed `() => boom(9)`), at full arity and as a shorter callback, is
/// evidence for `T` and exact where the slot spells it: the call-site
/// adapter converts the throw channel. It is never a pass-through
/// (`substitution_matches`), which would hand a `Result`-returning closure
/// to an `Fn() -> T` parameter.
///
/// Requirement history: the throw channel used to be compared like an
/// arity, so the callback was `Unsupported(FunctionShape)` evidence and
/// the call bound `T = SmeltUnknown` (#616's last leftover).
#[test]
fn a_throwing_callback_binds_a_non_throwing_slot() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let function = |params: Vec<TypeId>, return_ty, may_throw| {
        Type::Function(FunctionType {
            required_params: Some(params.len()),
            params,
            rest: None,
            mutable_params: Vec::new(),
            return_ty,
            is_async: false,
            may_throw,
        })
    };
    let full_slot = types.intern(function(vec![string], type_param, false));
    let full_callback = types.intern(function(vec![string], float, true));
    let wide_slot = types.intern(function(vec![float, string], type_param, false));
    let short_callback = types.intern(function(vec![float], float, true));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);

    for (slot, callback) in [(full_slot, full_callback), (wide_slot, short_callback)] {
        let mut bindings = one_binding(Symbol(0));
        match_types(&mir, slot, callback, &own, &mut bindings);

        assert_eq!(
            bindings.get(Symbol(0)),
            Some(TypeParamBinding::Concrete(float))
        );
        assert!(callback_matches_where_bound(
            &mir, slot, callback, &bindings
        ));
        assert!(!substitution_matches(&mir, slot, callback, &bindings));
    }
}

#[test]
fn erased_only_evidence_is_distinct_from_conflict_and_unsupported() {
    let mut types = TypeInterner::default();
    let unknown = types.intern(Type::Unknown);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::List(type_param));
    let actual = types.intern(Type::List(unknown));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, declared, actual, &own, &mut bindings);

    assert_eq!(bindings.get(Symbol(0)), Some(TypeParamBinding::Erased));
    assert!(!bindings.all_concrete());
}

#[test]
fn shape_mismatch_is_reported_separately_from_erasure() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::List(type_param));
    let actual = types.intern(Type::Set(float));
    let mir = mir_with_types(types);
    let own = HashSet::from([Symbol(0)]);
    let mut bindings = one_binding(Symbol(0));

    match_types(&mir, declared, actual, &own, &mut bindings);

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Unsupported(
            BindingUnsupportedReason::ShapeMismatch
        ))
    );
}

#[test]
fn erased_type_classification_matches_the_safety_scan_truth_table() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let unknown = types.intern(Type::Unknown);
    let never = types.intern(Type::Never);
    let py_int = types.intern(Type::PyInt);
    let union = types.intern(Type::Union(vec![float, string]));
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let numbers = types.intern(Type::Union(vec![py_int, float]));
    let erased_arm = types.intern(Type::Union(vec![float, unknown]));
    let generic_arm = types.intern(Type::Union(vec![float, type_param]));
    let list_of_erased = types.intern(Type::List(unknown));
    let nested_erased = types.intern(Type::Union(vec![float, list_of_erased]));
    let past_end = TypeId(u32::try_from(types.all().len()).expect("test type count"));
    let mir = mir_with_types(types);

    let no_generics = |ty| crate::union_storage::union_is_concrete(&mir, ty, &|_| false);
    let own_generic =
        |ty| crate::union_storage::union_is_concrete(&mir, ty, &|name| name == Symbol(0));

    assert!(actual_type_is_erased(&mir, unknown, &no_generics));
    assert!(actual_type_is_erased(&mir, never, &no_generics));
    // A union is erased exactly when it is not stored as its own enum.
    assert!(!actual_type_is_erased(&mir, union, &no_generics));
    assert!(!actual_type_is_erased(&mir, numbers, &no_generics));
    assert!(actual_type_is_erased(&mir, erased_arm, &no_generics));
    assert!(actual_type_is_erased(&mir, nested_erased, &no_generics));
    assert!(actual_type_is_erased(&mir, generic_arm, &no_generics));
    assert!(!actual_type_is_erased(&mir, generic_arm, &own_generic));
    assert!(actual_type_is_erased(&mir, type_param, &no_generics));
    assert!(!actual_type_is_erased(&mir, float, &no_generics));
    assert!(!actual_type_is_erased(&mir, string, &no_generics));
    // Fails closed; unreachable for an interned `LocalDecl::ty`.
    assert!(actual_type_is_erased(&mir, past_end, &no_generics));
}

#[test]
fn literal_argument_binds_a_bare_type_parameter() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let mut mir = mir_with_types(types);
    let callee = function_with_params(0, &[Symbol(0)], &[type_param], type_param);
    let call_site = function_with_params(1, &[], &[], float);
    mir.push_function(callee);

    let bindings = collect_bindings(
        &mir,
        &mir.functions[0],
        &call_site,
        &[Operand::Const(Constant::Float(1.0))],
    );

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(float))
    );
    assert!(bindings.all_concrete());
}

#[test]
fn omitted_arguments_contribute_no_evidence() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let callback = types.intern(Type::Function(FunctionType {
        params: vec![type_param],
        rest: None,
        required_params: Some(1),
        mutable_params: Vec::new(),
        return_ty: float,
        is_async: false,
        may_throw: false,
    }));
    let mut mir = mir_with_types(types);
    let callee = function_with_params(0, &[Symbol(0)], &[callback], float);
    let call_site = function_with_params(1, &[], &[], float);
    mir.push_function(callee);

    let bindings = collect_bindings(&mir, &mir.functions[0], &call_site, &[]);

    assert_eq!(bindings.get(Symbol(0)), Some(TypeParamBinding::Unbound));
    assert!(!bindings.all_concrete());
}

#[test]
fn concrete_direct_argument_outweighs_an_erased_callback_argument() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let unknown = types.intern(Type::Unknown);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared_list = types.intern(Type::List(type_param));
    let actual_list = types.intern(Type::List(float));
    let declared_callback = types.intern(Type::Function(FunctionType {
        params: vec![type_param],
        rest: None,
        required_params: Some(1),
        mutable_params: Vec::new(),
        return_ty: float,
        is_async: false,
        may_throw: false,
    }));
    let mut mir = mir_with_types(types);
    let callee = function_with_params(
        0,
        &[Symbol(0)],
        &[declared_list, declared_callback],
        type_param,
    );
    let call_site = function_with_params(1, &[], &[actual_list, unknown], float);
    mir.push_function(callee);

    let bindings = collect_bindings(
        &mir,
        &mir.functions[0],
        &call_site,
        &[local_arg(0), local_arg(1)],
    );

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(float))
    );
}

#[test]
fn a_rest_parameter_fails_the_whole_call_site_closed() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared_list = types.intern(Type::List(type_param));
    let mut mir = mir_with_types(types);
    let mut callee =
        function_with_params(0, &[Symbol(0)], &[type_param, declared_list], type_param);
    callee.rest = Some(1);
    let call_site = function_with_params(1, &[], &[float, float], float);
    mir.push_function(callee);

    let bindings = collect_bindings(
        &mir,
        &mir.functions[0],
        &call_site,
        &[local_arg(0), local_arg(1)],
    );

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Unsupported(
            BindingUnsupportedReason::FunctionShape
        ))
    );
    assert!(!bindings.all_concrete());
}

#[test]
fn a_projected_argument_is_unsupported_rather_than_guessed() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let type_param = types.intern(Type::TypeParam { name: Symbol(0) });
    let mut mir = mir_with_types(types);
    let callee = function_with_params(0, &[Symbol(0)], &[type_param], type_param);
    let call_site = function_with_params(1, &[], &[float], float);
    mir.push_function(callee);

    let bindings = collect_bindings(
        &mir,
        &mir.functions[0],
        &call_site,
        &[Operand::Copy(Place::Field {
            base: LocalId(0),
            field: Symbol(7),
        })],
    );

    assert_eq!(
        bindings.get(Symbol(0)),
        Some(TypeParamBinding::Unsupported(
            BindingUnsupportedReason::ProjectedOperand
        ))
    );
}
/// Bind one type parameter to a concrete type for substitution tests.
fn concrete_binding(name: Symbol, ty: TypeId) -> CalleeTypeParamBindings {
    CalleeTypeParamBindings {
        bindings: IndexMap::from([(name, TypeParamBinding::Concrete(ty))]),
    }
}

#[test]
/// Every supported constructor substitutes recursively, at any depth.
fn substitution_walks_every_supported_constructor() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: Symbol(0) });
    // Declared patterns and their expected substitutions, interned in pairs.
    let list_param = types.intern(Type::List(param));
    let list_float = types.intern(Type::List(float));
    let nested_param = types.intern(Type::List(list_param));
    let nested_float = types.intern(Type::List(list_float));
    let set_param = types.intern(Type::Set(param));
    let set_float = types.intern(Type::Set(float));
    let optional_param = types.intern(Type::Optional(param, smelt_hir::Absence::Undefined));
    let optional_float = types.intern(Type::Optional(float, smelt_hir::Absence::Undefined));
    let future_param = types.intern(Type::Future(param));
    let future_float = types.intern(Type::Future(float));
    let dict_param = types.intern(Type::Dict(string, param));
    let dict_float = types.intern(Type::Dict(string, float));
    let map_param = types.intern(Type::JsMap(string, param));
    let map_float = types.intern(Type::JsMap(string, float));
    let tuple_param = types.intern(Type::Tuple(vec![param, string]));
    let tuple_float = types.intern(Type::Tuple(vec![float, string]));
    let class_param = types.intern(Type::Class {
        name: Symbol(9),
        args: vec![param],
    });
    let class_float = types.intern(Type::Class {
        name: Symbol(9),
        args: vec![float],
    });
    let generator_param = types.intern(Type::Generator {
        is_async: false,
        yield_ty: param,
        return_ty: string,
        next_ty: string,
    });
    let generator_float = types.intern(Type::Generator {
        is_async: false,
        yield_ty: float,
        return_ty: string,
        next_ty: string,
    });
    let result_param = types.intern(Type::GeneratorResult {
        yield_ty: param,
        return_ty: string,
    });
    let result_float = types.intern(Type::GeneratorResult {
        yield_ty: float,
        return_ty: string,
    });
    let function_param = types.intern(Type::Function(FunctionType {
        params: vec![param],
        rest: None,
        required_params: Some(1),
        mutable_params: Vec::new(),
        return_ty: param,
        is_async: false,
        may_throw: false,
    }));
    let function_float = types.intern(Type::Function(FunctionType {
        params: vec![float],
        rest: None,
        required_params: Some(1),
        mutable_params: Vec::new(),
        return_ty: float,
        is_async: false,
        may_throw: false,
    }));
    let mir = mir_with_types(types);
    let bindings = concrete_binding(Symbol(0), float);

    for (declared, expected) in [
        (param, float),
        (list_param, list_float),
        (nested_param, nested_float),
        (set_param, set_float),
        (optional_param, optional_float),
        (future_param, future_float),
        (dict_param, dict_float),
        (map_param, map_float),
        (tuple_param, tuple_float),
        (class_param, class_float),
        (generator_param, generator_float),
        (result_param, result_float),
        (function_param, function_float),
        // A pattern mentioning no type parameter substitutes to itself.
        (string, string),
    ] {
        assert_eq!(
            substituted_type_id(&mir, declared, &bindings),
            Some(expected)
        );
        assert!(substitution_matches(&mir, declared, expected, &bindings));
    }
}

#[test]
/// A mismatched constructor, arity or class name fails closed at any depth.
fn substitution_rejects_mismatched_shapes() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: Symbol(0) });
    let list_param = types.intern(Type::List(param));
    let set_float = types.intern(Type::Set(float));
    let list_string = types.intern(Type::List(string));
    let class_param = types.intern(Type::Class {
        name: Symbol(9),
        args: vec![param],
    });
    let other_class_float = types.intern(Type::Class {
        name: Symbol(10),
        args: vec![float],
    });
    let tuple_param = types.intern(Type::Tuple(vec![param]));
    let tuple_pair = types.intern(Type::Tuple(vec![float, float]));
    let mir = mir_with_types(types);
    let bindings = concrete_binding(Symbol(0), float);

    // Different constructor, different element, different class, different
    // arity: none of these is `List<T>` with `T = f64`.
    assert!(!substitution_matches(
        &mir, list_param, set_float, &bindings
    ));
    assert!(!substitution_matches(
        &mir,
        list_param,
        list_string,
        &bindings
    ));
    assert!(!substitution_matches(
        &mir,
        class_param,
        other_class_float,
        &bindings
    ));
    assert!(!substitution_matches(
        &mir,
        tuple_param,
        tuple_pair,
        &bindings
    ));
}

#[test]
/// Substitution is stricter than the evidence matcher in a type-parameter-free
/// subtree, which is the whole reason it is a separate walk.
///
/// `match_types` deliberately tolerates a mismatch that lands where no type
/// parameter occurs (a `Dict` key), because such a mismatch says nothing
/// about `V`. Accepting it at a call site would render a `Dict<Int, Float>`
/// argument against a `Dict<String, T>` parameter: E0308.
fn substitution_is_stricter_than_the_evidence_matcher() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let int = types.intern(Type::Int);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared = types.intern(Type::Dict(string, param));
    let actual = types.intern(Type::Dict(int, float));
    let mir = mir_with_types(types);

    let own = HashSet::from([Symbol(0)]);
    let mut evidence = one_binding(Symbol(0));
    match_types(&mir, declared, actual, &own, &mut evidence);
    assert_eq!(
        evidence.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(float)),
        "the evidence matcher still binds V through a disagreeing key"
    );

    assert!(
        !substitution_matches(&mir, declared, actual, &evidence),
        "substitution must reject the disagreeing key"
    );
}

#[test]
/// Unions fail closed on either side, at any depth.
fn substitution_refuses_unions() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: Symbol(0) });
    let declared_union = types.intern(Type::Union(vec![param, string]));
    let actual_union = types.intern(Type::Union(vec![float, string]));
    let declared_nested = types.intern(Type::List(declared_union));
    let actual_nested = types.intern(Type::List(actual_union));
    let mir = mir_with_types(types);
    let bindings = concrete_binding(Symbol(0), float);

    assert_eq!(substituted_type_id(&mir, declared_union, &bindings), None);
    assert_eq!(substituted_type_id(&mir, declared_nested, &bindings), None);
    assert!(!substitution_matches(
        &mir,
        declared_nested,
        actual_nested,
        &bindings
    ));
}

#[test]
/// Every non-concrete binding state, and an undeclared parameter, fail closed.
fn substitution_fails_closed_on_weak_bindings() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let param = types.intern(Type::TypeParam { name: Symbol(0) });
    let list_param = types.intern(Type::List(param));
    let list_float = types.intern(Type::List(float));
    let mir = mir_with_types(types);

    for state in [
        TypeParamBinding::Unbound,
        TypeParamBinding::Erased,
        TypeParamBinding::Conflict {
            first: float,
            second: param,
        },
        TypeParamBinding::Unsupported(BindingUnsupportedReason::Union),
    ] {
        let bindings = CalleeTypeParamBindings {
            bindings: IndexMap::from([(Symbol(0), state)]),
        };
        assert_eq!(substituted_type_id(&mir, list_param, &bindings), None);
        assert!(!substitution_matches(
            &mir, list_param, list_float, &bindings
        ));
    }

    // A type parameter belonging to some unrelated scope has no
    // instantiation here at all.
    let foreign = concrete_binding(Symbol(1), float);
    assert_eq!(substituted_type_id(&mir, list_param, &foreign), None);
}

#[test]
/// A substituted type absent from the frozen interner fails closed.
fn substitution_requires_an_interned_result() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let param = types.intern(Type::TypeParam { name: Symbol(0) });
    // `List<T>` is interned; `List<Float>` deliberately is not.
    let list_param = types.intern(Type::List(param));
    let mir = mir_with_types(types);
    let bindings = concrete_binding(Symbol(0), float);

    assert_eq!(substituted_type_id(&mir, list_param, &bindings), None);
}

#[test]
/// A concrete receiver pins the class type parameters; anything else does not.
fn class_type_params_bind_from_the_receiver() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let unknown = types.intern(Type::Unknown);
    let receiver = types.intern(Type::Class {
        name: Symbol(9),
        args: vec![float],
    });
    let erased_receiver = types.intern(Type::Class {
        name: Symbol(9),
        args: vec![unknown],
    });
    let wrong_arity = types.intern(Type::Class {
        name: Symbol(9),
        args: Vec::new(),
    });
    let mir = mir_with_types(types);

    let bound = bind_class_type_params(&mir, &[Symbol(0)], receiver, &|_| false);
    assert_eq!(
        bound.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(float))
    );
    assert!(bound.all_concrete());

    assert_eq!(
        bind_class_type_params(&mir, &[Symbol(0)], erased_receiver, &|_| false).get(Symbol(0)),
        Some(TypeParamBinding::Erased)
    );
    assert!(!bind_class_type_params(&mir, &[Symbol(0)], wrong_arity, &|_| false).all_concrete());
    assert!(!bind_class_type_params(&mir, &[Symbol(0)], float, &|_| false).all_concrete());
}

#[test]
/// The positional core agrees with the operand-resolving wrapper, and an
/// absent actual type contributes no evidence.
fn positional_binding_core_matches_the_operand_wrapper() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let param = types.intern(Type::TypeParam { name: Symbol(0) });
    let list_param = types.intern(Type::List(param));
    let list_float = types.intern(Type::List(float));
    let mir = mir_with_types(types);

    let callee = function_with_params(0, &[Symbol(0)], &[list_param], list_param);
    let call_site = function_with_params(1, &[], &[list_float], list_float);
    let through_operands = collect_bindings(&mir, &callee, &call_site, &[local_arg(0)]);
    let through_types =
        collect_bindings_from_types(&mir, &[Symbol(0)], &[list_param], &[Some(list_float)]);
    assert_eq!(through_operands, through_types);
    assert_eq!(
        through_types.get(Symbol(0)),
        Some(TypeParamBinding::Concrete(float))
    );

    // No supplied argument at that position: no evidence, so `Unbound`.
    let omitted = collect_bindings_from_types(&mir, &[Symbol(0)], &[list_param], &[None]);
    assert_eq!(omitted.get(Symbol(0)), Some(TypeParamBinding::Unbound));
    assert!(!omitted.all_concrete());
}
