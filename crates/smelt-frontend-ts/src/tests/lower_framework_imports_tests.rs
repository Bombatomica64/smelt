//! TypeScript lowering regression tests for test-framework imports, exported namespace
//! objects, and assert and expect matchers.

use super::*;

#[test]
fn vitest_public_api_imports_lower_as_test_builtins() -> Result<(), String> {
    let source = ts!(r#"
import { describe, it, test, beforeAll, afterAll, beforeEach, afterEach } from "vitest";

describe("group", () => {});
it("case", () => {});
test("case 2", () => {});
beforeAll(() => {});
afterAll(() => {});
beforeEach(() => {});
afterEach(() => {});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/example.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure_eq!(body.stmts.len(), 0);
    Ok(())
}

#[test]
fn effect_vitest_concurrent_describe_lowers_as_test_builtin() -> Result<(), String> {
    let source = ts!(r#"
import { describe, test } from "@effect/vitest";

describe.concurrent("group", () => {});
test("case", () => {});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        source,
        "packages/typeclass/test/data/Number.test.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure_eq!(body.stmts.len(), 0);
    Ok(())
}

#[test]
fn generic_interfaces_substitute_defaults_and_inherited_fields() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r"
interface ContextOptions<DateType extends Date = Date> {
  in?: DateType;
}

interface AddOptions<DateType extends Date = Date> extends ContextOptions<DateType> {
  amount: number;
}

export type DateArg<DateType extends Date> = DateType | number | string;
export type ContextFn<DateType extends Date> = (value: DateArg<Date> & {}) => DateType;

function sameDate<DateType extends Date>(
  date: DateType,
  options: AddOptions<DateType>,
  normalize: ContextFn<DateType>
): DateType {
  return date;
}
"),
        "src/generic-options.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let interface = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Interface(interface)
                if ctx.krate.symbols.get(interface.name) == Some("AddOptions") =>
            {
                Some(interface)
            }
            _ => None,
        })
        .ok_or_else(|| "missing AddOptions interface".to_owned())?;

    ensure_eq!(interface.type_params.len(), 1);
    let inherited = interface
        .fields
        .iter()
        .find(|field| ctx.krate.symbols.get(field.name) == Some("in"))
        .ok_or_else(|| "missing inherited `in` field".to_owned())?;
    let Some(Type::Optional(inner, _)) = ctx.krate.types.get(inherited.ty) else {
        return Err("inherited field should be optional".to_owned());
    };
    ensure!(matches!(
        ctx.krate.types.get(*inner),
        Some(Type::TypeParam { name })
            if ctx.krate.symbols.get(*name) == Some("DateType")
    ));

    let function = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function) if ctx.krate.names.get(function.name) == Some("sameDate") => {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing sameDate function".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(function.return_ty),
        Some(Type::TypeParam { name })
            if ctx.krate.symbols.get(*name) == Some("DateType")
    ));
    ensure!(matches!(
        ctx.krate.types.get(function.params[2].ty),
        Some(Type::Function(function))
            if matches!(
                ctx.krate.types.get(function.return_ty),
                Some(Type::TypeParam { name })
                    if ctx.krate.symbols.get(*name) == Some("DateType")
            )
    ));
    Ok(())
}

#[test]
fn date_fns_shared_types_lower() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r"
export type DateArg<DateType extends Date> = DateType | number | string;

export interface ConstructableDate extends Date {
  [constructFromSymbol]: <DateType extends Date = Date>(
    value: DateArg<Date> & {},
  ) => DateType;
}

export interface GenericDateConstructor<DateType extends Date = Date> {
  new (): DateType;
  new (value: DateArg<Date> & {}): DateType;
  new (
    year: number,
    month: number,
    date?: number,
    hours?: number,
    minutes?: number,
    seconds?: number,
    ms?: number,
  ): DateType;
}

export interface Duration {
  years?: number;
  months?: number;
}

export type DurationUnit = keyof Duration;
export interface LocalizedOptions<LocaleFields extends keyof Locale> {
  locale?: Pick<Locale, LocaleFields>;
}
export type NearestMinutesOptions = NearestToUnitOptions<1 | 2>;
export interface ContextOptions<DateType extends Date> {
  in?: ContextFn<DateType> | undefined;
}
export type ResultType<DateType extends Date> = DateType extends Date ? DateType : Date;
"),
        "src/types.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(
        module.items.len() >= 4,
        "expected date-fns shared type items to lower"
    );
    let duration_unit = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::TypeAlias(alias) if ctx.krate.symbols.get(alias.name) == Some("DurationUnit") => {
                Some(alias)
            }
            _ => None,
        })
        .ok_or_else(|| "missing DurationUnit alias".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(duration_unit.ty),
        Some(Type::String)
    ));
    Ok(())
}

#[test]
fn lowers_never_type_surface_without_runtime_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export type StrictFunction = (...args: never) => unknown;
export type Value = string | never;
export type ImpossibleTuple = [never, ...never[]];
export type NTuple<T, Result extends unknown[] = []> = [...Result, T];
export type NonEmptyArray<T> = [T, ...T[]];
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;

    let strict_function = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::TypeAlias(alias)
                if ctx.krate.symbols.get(alias.name) == Some("StrictFunction") =>
            {
                Some(alias)
            }
            _ => None,
        })
        .ok_or_else(|| "missing StrictFunction alias".to_owned())?;
    let Some(Type::Function(function)) = ctx.krate.types.get(strict_function.ty) else {
        return Err("StrictFunction did not lower to a function type".to_owned());
    };
    ensure!(matches!(
        function.params.as_slice(),
        [param] if matches!(ctx.krate.types.get(*param), Some(Type::List(item)) if matches!(ctx.krate.types.get(*item), Some(Type::Never)))
    ));
    ensure!(matches!(
        ctx.krate.types.get(function.return_ty),
        Some(Type::Unknown)
    ));

    let value = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::TypeAlias(alias) if ctx.krate.symbols.get(alias.name) == Some("Value") => {
                Some(alias)
            }
            _ => None,
        })
        .ok_or_else(|| "missing Value alias".to_owned())?;
    ensure!(matches!(ctx.krate.types.get(value.ty), Some(Type::String)));

    let tuple = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::TypeAlias(alias)
                if ctx.krate.symbols.get(alias.name) == Some("ImpossibleTuple") =>
            {
                Some(alias)
            }
            _ => None,
        })
        .ok_or_else(|| "missing ImpossibleTuple alias".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(tuple.ty),
        Some(Type::Tuple(items))
            if matches!(items.as_slice(), [item] if matches!(ctx.krate.types.get(*item), Some(Type::Never)))
    ));

    let generic_tuple = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::TypeAlias(alias) if ctx.krate.symbols.get(alias.name) == Some("NTuple") => {
                Some(alias)
            }
            _ => None,
        })
        .ok_or_else(|| "missing NTuple alias".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(generic_tuple.ty),
        Some(Type::Tuple(items)) if items.len() == 1
    ));

    let non_empty_array = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::TypeAlias(alias)
                if ctx.krate.symbols.get(alias.name) == Some("NonEmptyArray") =>
            {
                Some(alias)
            }
            _ => None,
        })
        .ok_or_else(|| "missing NonEmptyArray alias".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(non_empty_array.ty),
        Some(Type::List(_))
    ));
    Ok(())
}

#[test]
fn rejects_runtime_never_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(ts!("const value: never = 1;"), &mut ctx)?;
    assert_unsupported_ts(&errors, "never")?;

    let errors = lowering_errors(ts!("const value: [never] = [1];"), &mut HirCtx::new())?;
    assert_unsupported_ts(&errors, "never")
}

#[test]
fn preserves_runtime_value_of_never_assertions() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function intersects<T>(left: readonly T[], right: readonly T[]): boolean {
  return false;
}

const left = intersects(null as unknown as never, []);
const right = intersects([], null as unknown as never);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let calls = body
        .exprs
        .iter()
        .filter_map(|expr| match &expr.kind {
            ExprKind::Call { args, .. } => Some(args),
            _ => None,
        })
        .collect::<Vec<_>>();
    ensure_eq!(calls.len(), 2);
    for args in calls {
        ensure!(args.iter().any(|argument| {
            let Some(ExprKind::TypeAssert { value }) =
                body.exprs.get(argument.0 as usize).map(|expr| &expr.kind)
            else {
                return false;
            };
            matches!(
                body.exprs.get(value.0 as usize).map(|expr| &expr.kind),
                Some(ExprKind::Literal(Literal::None))
            )
        }));
    }
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn allows_never_inside_uninhabited_union_assertion_branch() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type LocaleWidth = "narrow" | "wide";
type LocaleValues<Value extends string> = Value extends "known" ? string[] : never;

function values<Value extends string>(input: string[]): string[] {
  return input as LocaleValues<Value>;
}
"#),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "values",
        "values<Value>(input: List<String>) -> List<String>",
    )?;
    ensure_exprs!(&ctx, TypeAssert);
    Ok(())
}

#[test]
#[expect(
    clippy::float_cmp,
    reason = "exact folded literal value is the thing under test"
)]
fn exported_literal_constants_are_visible_to_later_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!("export const monthsInQuarter = 3;\n"),
        "src/constants/index.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { monthsInQuarter } from "../constants/index.ts";

export function quartersToMonths(quarters: number): number {
  return Math.trunc(quarters * monthsInQuarter);
}
"#),
        "src/quartersToMonths/index.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;

    ensure!(body.exprs.iter().any(
        |expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == 3.0_f64)
    ));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
#[expect(
    clippy::float_cmp,
    reason = "exact folded literal value is the thing under test"
)]
fn exported_foldable_constants_are_visible_to_later_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export const base = Math.pow(10, 2);
export const maxTime = base * 5;
export const minTime = -maxTime;
export const rounded = Math.trunc((+minTime) / 3);
"),
        "src/constants.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { minTime, rounded } from "./constants";
const value = minTime + rounded;
"#),
        "src/main.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(body.exprs.iter().any(
        |expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == -500.0_f64)
    ));
    ensure!(body.exprs.iter().any(
        |expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == -166.0_f64)
    ));
    Ok(())
}

#[test]
#[expect(
    clippy::float_cmp,
    reason = "exact folded literal value is the thing under test"
)]
fn date_fns_constant_slice_folds_importable_numeric_consts() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
export const daysInWeek = 7;
export const daysInYear = 365.2425;
export const maxTime = Math.pow(10, 8) * 24 * 60 * 60 * 1000;
export const minTime = -maxTime;
export const secondsInHour = 3600;
export const secondsInDay = secondsInHour * 24;
export const secondsInWeek = secondsInDay * +daysInWeek;
export const secondsInYear = secondsInDay * (daysInYear);
export const secondsInMonth = secondsInYear / 12;
export const secondsInQuarter = Math.trunc(secondsInMonth * 3);
export const monthsInQuarter = 3;
export const constructFromSymbol = Symbol.for("constructDateFrom");
"#),
        "src/constants/index.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { monthsInQuarter, secondsInQuarter, minTime } from "../constants/index.ts";

export function quartersToMonths(quarters: number): number {
  return Math.trunc(quarters * monthsInQuarter + secondsInQuarter * 0 + minTime * 0);
}
"#),
        "src/quartersToMonths/index.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;

    ensure!(body.exprs.iter().any(
        |expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == 3.0_f64)
    ));
    ensure!(body.exprs.iter().any(
        |expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == -8_640_000_000_000_000.0_f64)
    ));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Return the const item with the given source name from a lowered module.
fn named_const_item<'a>(
    ctx: &'a HirCtx,
    module: &smelt_hir::Module,
    name: &str,
) -> Result<&'a smelt_hir::ConstItem, String> {
    module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize) {
            Some(Item::Const(const_item)) if ctx.krate.names.get(const_item.name) == Some(name) => {
                Some(const_item)
            }
            _ => None,
        })
        .ok_or_else(|| format!("expected const item `{name}` in lowered module"))
}

/// An exported const initialized from another module-level const identifier
/// (es-toolkit's `WORD_SEPARATORS` shape) resolves the referenced const array
/// through the general expression path instead of erroring as an unresolved
/// literal: it reads the array's one slot, built from its three elements.
#[test]
fn exported_const_from_module_const_identifier() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const separators = ["-", "_", " "];
export const WORD_SEPARATORS: ReadonlyArray<string> = separators;
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let const_item = named_const_item(&ctx, module, "WORD_SEPARATORS")?;
    let body = ctx
        .krate
        .bodies
        .get(const_item.body.0 as usize)
        .ok_or("missing const item body")?;
    ensure!(
        reachable_exprs(&ctx, body)
            .into_iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListLit(items) if items.len() == 3)),
        "expected the referenced const array to resolve to its three-element list literal"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An exported const initialized from a member of another module-level const
/// object resolves through the referenced const instead of being rejected by
/// the well-known Number/Math member folder.
#[test]
#[expect(
    clippy::float_cmp,
    reason = "exact folded literal value is the thing under test"
)]
fn exported_const_from_module_const_member() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const limits = { lower: 1, upper: 640 };
export const UPPER_LIMIT = limits.upper;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let const_item = named_const_item(&ctx, module, "UPPER_LIMIT")?;
    let body = ctx
        .krate
        .bodies
        .get(const_item.body.0 as usize)
        .ok_or("missing const item body")?;
    ensure!(
        body.exprs.iter().any(
            |expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == 640.0_f64)
        ),
        "expected the const object member to resolve to its literal value"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Well-known Number/Math numeric constants keep folding to literal consts
/// (they must not be routed through the module-reference expression path).
#[test]
#[expect(
    clippy::float_cmp,
    reason = "exact folded literal value is the thing under test"
)]
fn exported_const_number_math_constants_still_fold() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const MAX_INTEGER = Number.MAX_VALUE;
export const PI_VALUE = Math.PI;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    for (name, expected) in [
        ("MAX_INTEGER", f64::MAX),
        ("PI_VALUE", std::f64::consts::PI),
    ] {
        let const_item = named_const_item(&ctx, module, name)?;
        let body = ctx
            .krate
            .bodies
            .get(const_item.body.0 as usize)
            .ok_or("missing const item body")?;
        ensure!(
            body.exprs.iter().any(|expr| matches!(
                expr.kind,
                ExprKind::Literal(Literal::Float(value)) if value == expected
            )),
            "expected `{name}` to fold to its numeric literal"
        );
    }
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An exported const initialized from a member expression on a
/// builtin/global root that is not a well-known Number/Math numeric constant
/// (`Array.prototype`, `Array.prototype.slice`, `Object.prototype`, ...) is a
/// genuine dynamic boundary. It must route through general expression lowering
/// into an `Unknown`-typed const instead of being rejected by the numeric
/// member folder.
#[test]
fn exported_const_builtin_member_lowers_to_unknown() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const arrayProto = Array.prototype;
export const slice = Array.prototype.slice;
export const objectProto = Object.prototype;
export const stringProto = String.prototype;
export const numberProto = Number.prototype;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    for name in [
        "arrayProto",
        "slice",
        "objectProto",
        "stringProto",
        "numberProto",
    ] {
        let const_item = named_const_item(&ctx, module, name)?;
        ensure!(
            matches!(ctx.krate.types.get(const_item.ty), Some(Type::Unknown)),
            "expected builtin member const `{name}` to lower to an Unknown-typed const"
        );
    }
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A builtin `.prototype` member and a well-known numeric constant
/// can coexist in the same module — the numeric alias keeps folding to its
/// literal const while the prototype member routes to the general path — so the
/// numeric folder is not disturbed by the new member routing.
#[test]
#[expect(
    clippy::float_cmp,
    reason = "exact folded literal value is the thing under test"
)]
fn exported_const_mixed_builtin_member_and_numeric_constant() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const MAX_INTEGER = Number.MAX_VALUE;
export const slice = Array.prototype.slice;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;

    let max_integer = named_const_item(&ctx, module, "MAX_INTEGER")?;
    let max_body = ctx
        .krate
        .bodies
        .get(max_integer.body.0 as usize)
        .ok_or("missing MAX_INTEGER body")?;
    ensure!(
        max_body.exprs.iter().any(
            |expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == f64::MAX)
        ),
        "expected MAX_INTEGER to keep folding to its numeric literal"
    );

    let slice = named_const_item(&ctx, module, "slice")?;
    ensure!(
        matches!(ctx.krate.types.get(slice.ty), Some(Type::Unknown)),
        "expected the builtin member const `slice` to lower to an Unknown-typed const"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An exported const-from-const array is visible to later modules that import
/// it, mirroring how exported foldable numeric constants travel across files.
#[test]
fn exported_const_from_const_is_visible_to_later_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
const separators = ["-", "_", " "];
export const WORD_SEPARATORS: ReadonlyArray<string> = separators;
"#),
        "src/constants.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { WORD_SEPARATORS } from "./constants";

export function firstSeparator(): string {
  return WORD_SEPARATORS[0];
}
"#),
        "src/words.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        reachable_exprs(&ctx, body)
            .into_iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListLit(items) if items.len() == 3)),
        "expected the imported exported const array to reach the function body"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An imported const whose initializer uses an array spread (es-toolkit's
/// `arrayViews = [...typedArrays, 'DataView']` shape) inlines its computed
/// `ListConcat` expression into the importing function body instead of
/// erroring as an unsupported const item expression shape.
#[test]
fn imported_const_with_array_spread_initializer_inlines() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
export const typedNames = ["Float32Array", "Int8Array", "Uint8Array"];
export const viewNames = [...typedNames, "DataView"];
"#),
        "src/constants.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { viewNames } from "./constants";

export function viewCount(): number {
  const names = viewNames;
  return names.length;
}
"#),
        "src/views.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        reachable_exprs(&ctx, body)
            .into_iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListConcat { .. })),
        "expected the imported spread const to inline its ListConcat expression"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An imported const whose initializer is a method-call chain (es-toolkit's
/// `empties = [[], {}].concat(falsey.slice(1))` shape) inlines the computed
/// `ListConcat`/`ListSlice` expressions into the importing function body.
#[test]
fn imported_const_with_method_chain_initializer_inlines() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export const smallNumbers = [0, 1].concat([2, 3, 4].slice(1));
"),
        "src/constants.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { smallNumbers } from "./constants";

export function numberCount(): number {
  const values = smallNumbers;
  return values.length;
}
"#),
        "src/numbers.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        reachable_exprs(&ctx, body)
            .into_iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListConcat { .. })),
        "expected the imported concat const to inline its ListConcat expression"
    );
    ensure!(
        reachable_exprs(&ctx, body)
            .into_iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListSlice { .. })),
        "expected the imported concat const to inline its ListSlice argument"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An imported const whose initializer is a callback chain (es-toolkit's
/// `whitespace = [...].filter(chr => /\s/.exec(chr)).join('')` shape) is
/// evaluated once, by its own module, and every importer reads that one value.
///
/// Old requirement: the importer inlined the computed `ListCallback` and
/// `StringJoin` expressions, cloning the callback into its own body, so each
/// read re-ran the initializer. New requirement: JavaScript evaluates the
/// declaration once when its module runs, and an importer reads the binding
/// (ES2015 §15.2.1.16.4, module bindings are live views of the exporting
/// module's environment), so the chain runs once, in the declaring module, and
/// the importer reads the module's slot, still typed `String` (no erasure).
/// For this pure chain the two print the same; the evaluation count is what an
/// initializer with effects (`export const x = make()`) observes.
#[test]
fn imported_const_with_callback_chain_initializer_is_evaluated_once() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
export const whitespace = [" ", "\t", "a"].filter(chr => /\s/.exec(chr)).join("");
"#),
        "src/constants.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { whitespace } from "./constants";

export function padded(value: string): string {
  const pad = whitespace;
  return pad + value;
}
"#),
        "src/pad.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        !body.exprs.iter().any(|expr| matches!(
            &expr.kind,
            ExprKind::StringJoin { .. } | ExprKind::ListCallback { .. }
        )),
        "the importer must not re-run the imported initializer"
    );
    let slot = body
        .exprs
        .iter()
        .find_map(|expr| match &expr.kind {
            ExprKind::GlobalGet { item } => Some(*item),
            _ => None,
        })
        .ok_or("expected the importer to read the imported binding's slot")?;
    let Some(Item::MutableGlobal(global)) = ctx
        .krate
        .items
        .get(usize::try_from(slot.0).map_err(|error| error.to_string())?)
    else {
        return Err("the importer's read is no module slot".to_owned());
    };
    ensure!(
        matches!(ctx.krate.types.get(global.ty), Some(Type::String)),
        "the imported slot keeps the initializer's `String` type"
    );
    let joins = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|any_body| any_body.exprs.iter())
        .filter(|expr| matches!(&expr.kind, ExprKind::StringJoin { .. }))
        .count();
    ensure!(
        joins == 1,
        "the chain is lowered once, by its module: {joins} joins"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A member expression whose root is genuinely undefined still fails rather
/// than lowering incorrectly.
///
/// Issue #73 routes non-foldable member expressions through general expression
/// lowering, so an undefined root now surfaces the precise `unresolved
/// identifier` diagnostic instead of the misleading "well-known Number/Math"
/// message. The important invariant is that it still errors.
#[test]
fn exported_const_unresolved_member_still_errors() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!(r"
export const MYSTERY = missingNamespace.someMember;
"),
        &mut ctx,
    )?;
    ensure!(
        errors
            .iter()
            .any(|error| format!("{error:?}").contains("unresolved identifier `missingNamespace`")),
        "expected an unresolved-identifier error, got: {errors:?}"
    );
    Ok(())
}

#[test]
fn reexported_named_items_are_visible_to_later_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!("export function add(a: number, b: number): number { return a + b; }\n"),
        "src/math.ts",
        &mut ctx,
    )?;
    lower_path_ok(
        ts!("export { add as plus } from \"./math\";\n"),
        "src/index.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { plus } from "./index";
const value = plus(2, 3);
"#),
        "src/main.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. }))
    );
    Ok(())
}

#[test]
fn namespace_import_members_are_visible_to_later_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!("export function double(value: number): number { return value * 2; }\n"),
        "src/number.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import * as NumberInstances from "./number";
const value = NumberInstances.double(4);
"#),
        "src/main.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. }))
    );
    Ok(())
}

#[test]
fn exported_arrow_function_constants_are_visible_to_later_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!("export const double = (value: number): number => value * 2;\n"),
        "src/number.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { double } from "./number";
const value = double(4);
"#),
        "src/main.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. }))
    );
    Ok(())
}

#[test]
fn exported_object_constants_can_act_as_namespace_apis() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export function double(value: number): number { return value * 2; }
export const NumberInstances = { double };
"),
        "src/number.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { NumberInstances } from "./number";
const value = NumberInstances.double(4);
"#),
        "src/main.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. }))
    );
    Ok(())
}

#[test]
fn exported_literal_object_constants_are_visible_to_later_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export const SKIP_ITEM = { done: false, hasNext: false } as const;
"),
        "src/utilityEvaluators.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import { SKIP_ITEM } from "./utilityEvaluators";
const value = SKIP_ITEM;
"#),
        "src/main.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        reachable_exprs(&ctx, body)
            .into_iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictLit(_))),
        "expected imported object const to lower as a Rust record literal"
    );
    Ok(())
}

#[test]
fn remeda_lazy_utility_evaluator_consts_lower() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r"
type LazyResult<T> =
  | { done: true; hasNext: false }
  | { done: false; hasNext: false }
  | { done: false; hasNext: true; next: T };

const EMPTY_PIPE = { done: true, hasNext: false } as const;
export const SKIP_ITEM = { done: false, hasNext: false } as const;
export const lazyEmptyEvaluator = <T>(): LazyResult<T> => EMPTY_PIPE;
export const lazyIdentityEvaluator = <T>(value: T) =>
  ({
    hasNext: true,
    next: value,
    done: false,
  }) as const;
"),
        "src/internal/utilityEvaluators.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    // Four items were the two exported consts and the two evaluators. The
    // evaluator RETURNS `EMPTY_PIPE`, so every call must answer the one
    // object (`lazyEmptyEvaluator() === lazyEmptyEvaluator()` is true in
    // JavaScript) rather than a fresh replay of its literal: `EMPTY_PIPE` is
    // now a module slot, the fifth item.
    ensure_eq!(module.items.len(), 5);
    ensure!(
        module.items.iter().any(|item| matches!(
            usize::try_from(item.0).ok().and_then(|index| ctx.krate.items.get(index)),
            Some(Item::MutableGlobal(global)) if ctx.krate.symbols.get(global.name) == Some("empty_pipe")
        )),
        "expected the returned `EMPTY_PIPE` to be one module slot"
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::DictLit(_))),
        "expected static and inferred object const paths to lower object literals"
    );
    Ok(())
}

#[test]
fn remeda_local_arrow_const_is_visible_before_declaration_order() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r"
type StrictFunction = (...args: never) => unknown;

function purry(fn: StrictFunction, args: readonly unknown[]): unknown {
  return 0;
}

export function add(...args: readonly unknown[]): unknown {
  return purry(addImplementation, args);
}

const addImplementation = (value: number, addend: number): number =>
  value + addend;
"),
        "src/add.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(
        module.items.len() >= 3,
        "expected local arrow const to lower as a callable item"
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::Closure(_))),
        "expected function item argument to lower through a first-class closure"
    );
    Ok(())
}

#[test]
fn remeda_overload_calls_select_public_signature() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_path_ok(
        ts!(r"
export function add(value: number, addend: number): number;
export function add(addend: number): (value: number) => number;
export function add(...args: readonly unknown[]): unknown {
  return args;
}

const dataFirst = add(10, 5);
const dataLast = add(5)(10);
"),
        "src/add.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. })),
        "expected curried overload call to lower as a closure call"
    );
    ensure!(
        body.locals
            .iter()
            .any(|local| matches!(ctx.krate.types.get(local.ty), Some(Type::Float))),
        "expected data-first overload call to produce number"
    );
    Ok(())
}

#[test]
fn remeda_overload_signatures_are_visible_to_imports() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_import_ok(
        &[
            (
                "src/add.ts",
                ts!(r"
export function add(value: bigint, addend: bigint): bigint;
export function add(value: number, addend: number): number;
export function add(addend: number): (value: number) => number;
export function add(...args: readonly unknown[]): unknown {
  return args;
}
"),
            ),
            (
                "src/add.test.ts",
                ts!(r#"
import { add } from "./add";
const dataFirst = add(10, 5);
const dataLast = add(5)(10);
"#),
            ),
        ],
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. })),
        "expected imported curried overload call to lower"
    );
    Ok(())
}

#[test]
fn constrained_data_last_overload_does_not_capture_direct_string_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_import_ok(
        &[
            (
                "src/convert.ts",
                ts!(r"
type Options = { readonly preserve?: boolean };

export function convert<T extends string>(data: T): string;
export function convert<Config extends Options>(options?: Config): (data: string) => string;
export function convert(value?: Options | string): unknown {
  return typeof value === 'string' ? value : (data: string) => data;
}
"),
            ),
            (
                "src/convert.test.ts",
                ts!(r#"
import { convert } from "./convert";

const direct = convert("Ada");
const dataLast = convert({ preserve: true });
"#),
            ),
        ],
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let local_ty = |name: &str| {
        body.locals
            .iter()
            .find(|local| local.name.and_then(|symbol| ctx.krate.symbols.get(symbol)) == Some(name))
            .map(|local| local.ty)
            .ok_or_else(|| format!("missing `{name}` local"))
    };
    ensure!(
        matches!(ctx.krate.types.get(local_ty("direct")?), Some(Type::String)),
        "expected direct string argument to select the data-first overload"
    );
    ensure!(
        matches!(
            ctx.krate.types.get(local_ty("data_last")?),
            Some(Type::Function(_))
        ),
        "expected options object argument to select the data-last overload"
    );
    Ok(())
}

#[test]
fn dependent_data_last_constraint_waits_for_callback_context() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_import_ok(
        &[
            (
                "src/pick.ts",
                ts!(r"
export function pick<T extends object, K extends KeysOf<T>>(
  key: K,
): (data: T) => unknown;
export function pick(value: unknown): unknown {
  return value;
}
"),
            ),
            (
                "src/pick.test.ts",
                ts!(r#"
import { pick } from "./pick";
const getter = pick("active");
"#),
            ),
        ],
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let getter = body
        .locals
        .iter()
        .find(|local| local.name.and_then(|symbol| ctx.krate.symbols.get(symbol)) == Some("getter"))
        .ok_or_else(|| "missing `getter` local".to_owned())?;
    ensure!(
        matches!(ctx.krate.types.get(getter.ty), Some(Type::Function(_))),
        "expected a dependent data-last constraint to preserve its callable return"
    );
    Ok(())
}

#[test]
fn optional_overload_parameters_preserve_data_first_selection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_import_ok(
        &[
            (
                "src/flatten.ts",
                ts!(r"
export function flatten<T extends readonly unknown[]>(data: T, depth?: number): unknown[];
export function flatten(depth?: number): (data: readonly unknown[]) => unknown[];
export function flatten(value?: readonly unknown[] | number, depth?: number): unknown {
  return value;
}
"),
            ),
            (
                "src/flatten.test.ts",
                ts!(r#"
import { flatten } from "./flatten";
const direct = flatten([1, [2]]);
const curried = flatten(2);
"#),
            ),
        ],
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let local_ty = |name: &str| {
        body.locals
            .iter()
            .find(|local| local.name.and_then(|symbol| ctx.krate.symbols.get(symbol)) == Some(name))
            .map(|local| local.ty)
            .ok_or_else(|| format!("missing `{name}` local"))
    };
    ensure!(
        matches!(
            ctx.krate.types.get(local_ty("direct")?),
            Some(Type::List(_))
        ),
        "expected optional trailing depth to allow the direct overload"
    );
    ensure!(
        matches!(
            ctx.krate.types.get(local_ty("curried")?),
            Some(Type::Function(_))
        ),
        "expected numeric argument to retain the curried overload"
    );
    Ok(())
}

#[test]
fn union_overload_parameters_preserve_numeric_datalast_selection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_import_ok(
        &[
            (
                "src/split.ts",
                ts!(r"
export function split(data: string, separator: RegExp, limit?: number): string[];
export function split(separator: RegExp, limit?: number): (data: string) => string[];
export function split<S extends string, Separator extends string, N extends number | undefined = undefined>(
  data: S,
  separator: Separator,
  limit?: N,
): string[];
export function split<S extends string, Separator extends string, N extends number | undefined = undefined>(
  separator: Separator,
  limit?: N,
): (data: S) => string[];
export function split(
  dataOrSeparator: RegExp | string,
  separatorOrLimit?: RegExp | number | string,
  limit?: number,
): unknown {
  return typeof separatorOrLimit === 'number' || separatorOrLimit === undefined
    ? (data: string) => data.split(dataOrSeparator, separatorOrLimit)
    : String(dataOrSeparator).split(separatorOrLimit, limit);
}
"),
            ),
            (
                "src/split.test.ts",
                ts!(r#"
import { split } from "./split";
const direct = split("a,b", ",", 1);
const limited = split(",", 1);
"#),
            ),
        ],
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let local_ty = |name: &str| {
        body.locals
            .iter()
            .find(|local| local.name.and_then(|symbol| ctx.krate.symbols.get(symbol)) == Some(name))
            .map(|local| local.ty)
            .ok_or_else(|| format!("missing `{name}` local"))
    };
    ensure!(
        matches!(
            ctx.krate.types.get(local_ty("direct")?),
            Some(Type::List(_))
        ),
        "expected three-argument split to select the data-first overload"
    );
    ensure!(
        matches!(
            ctx.krate.types.get(local_ty("limited")?),
            Some(Type::Function(_))
        ),
        "expected numeric second argument to select the data-last overload, got {:?}",
        ctx.krate.types.get(local_ty("limited")?)
    );
    Ok(())
}

#[test]
fn remeda_test_overload_fallback_rejects_impossible_argument_shapes() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_import_ok(
        &[
            (
                "src/conditional.ts",
                ts!(r"
type Case<In, Out, When extends (x: In) => boolean = (x: In) => boolean> =
  readonly [when: When, then: (x: In) => Out];
type DefaultCase<In, Out> = (x: In) => Out;

export function conditional<T, Fn0 extends (x: T) => boolean, Return0, Fallback = never>(
  case0: Case<T, Return0, Fn0>,
  fallback?: DefaultCase<T, Fallback>,
): (data: T) => Return0 | Fallback;
export function conditional<T, Fn0 extends (x: T) => boolean, Return0, Fallback = never>(
  data: T,
  case0: Case<T, Return0, Fn0>,
  fallback?: DefaultCase<T, Fallback>,
): Return0 | Fallback;
export function conditional(...args: readonly unknown[]): unknown {
  return args;
}
"),
            ),
            (
                "src/conditional.test.ts",
                ts!(r#"
import { conditional } from "./conditional";

function constant<T>(value: T): () => T {
  return () => value;
}

const dataFirst = conditional("Jokic", [constant(false), constant("hello")], constant(undefined));
const dataLast = conditional([constant(false), constant("hello")], constant(undefined));
"#),
            ),
        ],
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let local_ty = |name: &str| {
        body.locals
            .iter()
            .find(|local| local.name.and_then(|symbol| ctx.krate.symbols.get(symbol)) == Some(name))
            .map(|local| local.ty)
            .ok_or_else(|| {
                let names = body
                    .locals
                    .iter()
                    .filter_map(|local| local.name.and_then(|symbol| ctx.krate.symbols.get(symbol)))
                    .collect::<Vec<_>>();
                format!("missing `{name}` local; locals: {names:?}")
            })
    };
    ensure!(
        !matches!(
            ctx.krate.types.get(local_ty("data_first")?),
            Some(Type::Function(_))
        ),
        "expected data-first conditional call not to select the data-last closure overload"
    );
    ensure!(
        matches!(
            ctx.krate.types.get(local_ty("data_last")?),
            Some(Type::Function(_))
        ),
        "expected data-last conditional call to select the closure overload"
    );
    Ok(())
}

#[test]
fn remeda_pipe_overload_infers_curried_generic_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_path_ok(
        ts!(r#"
type UpsertProp<T, K, V> = T & Record<K, V>;

export function addProp<T, K extends PropertyKey, V>(
  obj: T,
  prop: K,
  value: V,
): UpsertProp<T, K, V>;
export function addProp<T, K extends PropertyKey, V>(
  prop: K,
  value: V,
): (obj: T) => UpsertProp<T, K, V>;
export function addProp(...args: readonly unknown[]): unknown {
  return args;
}

export function pipe<A>(data: A): A;
export function pipe<A, B>(data: A, funcA: (input: A) => B): B;
export function pipe(...args: readonly unknown[]): unknown {
  return args[0];
}

const actual = pipe({ a: 1 }, addProp("b", 2));
"#),
        "src/addProp.test.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.locals
            .iter()
            .any(|local| local.name.and_then(|name| ctx.krate.names.get(name)) == Some("actual")),
        "expected Remeda-style pipe/addProp call to lower"
    );
    Ok(())
}

#[test]
fn remeda_predicate_array_arrows_lower_as_closure_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_path_ok(
        ts!(r"
export function allPass<T>(
  data: T,
  fns: readonly ((data: T) => boolean)[],
): boolean;
export function allPass<T>(
  fns: readonly ((data: T) => boolean)[],
): (data: T) => boolean;
export function allPass(...args: readonly unknown[]): unknown {
  return args[0];
}

const fns = [(x: number) => x % 3 === 0, (x: number) => x % 4 === 0] as const;
const dataFirst = allPass(12, fns);
const dataLast = allPass(fns)(12);
"),
        "src/allPass.test.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.locals
            .iter()
            .any(|local| local.name.and_then(|name| ctx.krate.names.get(name)) == Some("fns")),
        "expected predicate array binding to lower"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. })),
        "expected data-last allPass call to lower as a closure call"
    );
    Ok(())
}

#[test]
fn vitest_body_can_read_inferred_module_const_function_array() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r#"
import { describe, expect, test } from "vitest";

function allPass<T>(data: T, fns: readonly ((data: T) => boolean)[]): boolean {
  return true;
}

const fns = [(x: number) => x % 3 === 0, (x: number) => x % 4 === 0] as const;

describe("data first", () => {
  test("allPass", () => {
    expect(allPass(12, fns)).toBe(true);
  });
});
"#),
        "src/allPass.test.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let test_body = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function) if function.is_test => function
                .body
                .and_then(|body| ctx.krate.bodies.get(body.0 as usize)),
            _ => None,
        })
        .ok_or_else(|| {
            "expected Vitest body using module const function array to lower".to_owned()
        })?;
    // Corrected expectation. Old requirement: the top-level array was
    // replayed into the test body (a `ListLit` there), one fresh copy per
    // test. New requirement: the test reads the module slot the array lives
    // in (`GlobalGet`), evaluated once with the module body, because vitest
    // evaluates a test file's top-level declarations once for all its tests.
    ensure!(
        test_body
            .exprs
            .iter()
            .any(|expr| matches!(&expr.kind, ExprKind::GlobalGet { .. })),
        "expected the test to read the module const function array's slot"
    );
    ensure!(
        !test_body
            .exprs
            .iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListLit(items) if items.len() == 2)),
        "the module const must not be re-evaluated in the test body"
    );
    Ok(())
}

#[test]
fn function_can_read_module_const_object_function_table() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r"
const COMPARATORS = {
  asc: (x: number, y: number) => x > y,
  desc: (x: number, y: number) => x < y,
} as const;

export function compare(direction: string, x: number, y: number): boolean {
  const { [direction]: comparator } = COMPARATORS;
  return comparator(x, y);
}
"),
        "src/comparators.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let compare_body = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("compare") => {
                function
                    .body
                    .and_then(|body| ctx.krate.bodies.get(body.0 as usize))
            }
            _ => None,
        })
        .ok_or_else(|| "expected compare function to lower".to_owned())?;
    ensure!(
        reachable_exprs(&ctx, compare_body)
            .into_iter()
            .any(|expr| { matches!(&expr.kind, ExprKind::DictLit(entries) if entries.len() == 2) }),
        "expected module const function table read to recreate both object entries"
    );
    Ok(())
}

#[test]
fn spread_call_uses_optional_index_for_optional_fixed_parameter() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r"
function choose(primary: string, secondary?: string, ...rest: string[]): string {
  return secondary ?? primary;
}

export function run(values: string[]): string {
  return choose(...values);
}
"),
        "src/spread-optional.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let run_body = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("run") => {
                function
                    .body
                    .and_then(|body| ctx.krate.bodies.get(body.0 as usize))
            }
            _ => None,
        })
        .ok_or_else(|| "expected run function to lower".to_owned())?;
    ensure!(
        run_body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::OptionalIndex { .. })),
        "expected spread expansion to optional-index the optional fixed parameter"
    );
    Ok(())
}

#[test]
fn remeda_capitalize_generic_string_constraint_lowers() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_path_ok(
        ts!(r#"
export function capitalize<T extends string>(data: T): Capitalize<T>;
export function capitalize(): <T extends string>(data: T) => Capitalize<T>;
export function capitalize(...args: readonly unknown[]): unknown {
  return args[0];
}

const capitalizeImplementation = <T extends string>(data: T): Capitalize<T> =>
  `${data[0]?.toUpperCase() ?? ""}${data.slice(1)}` as Capitalize<T>;

const templated = capitalize("prefix_123" as `prefix_${number}`);
"#),
        "src/capitalize.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    // A module's generic `const` arrow lowers as the function it names
    // (`lowering/function_consts.rs`).
    let implementation = named_function_item(&ctx, module, "capitalize_implementation")?;
    ensure!(
        implementation.body.is_some() && !implementation.type_params.is_empty(),
        "expected generic string-constrained implementation const to lower"
    );
    Ok(())
}

#[test]
fn remeda_with_precision_block_bodied_arrow_expression_lowers() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r#"
const MAX_PRECISION = 15;

export const withPrecision =
  (roundingFn: (value: number) => number) =>
  (value: number, precision: number): number => {
    if (precision === 0) {
      return roundingFn(value);
    }

    if (precision > MAX_PRECISION || precision < -MAX_PRECISION) {
      throw new RangeError("precision must be between -15 and 15");
    }

    const shiftedValue = value + precision;
    const rounded = roundingFn(shiftedValue);
    return rounded - precision;
  };
"#),
        "src/internal/withPrecision.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(
        module.items.iter().any(|item| {
            matches!(
                ctx.krate.items.get(item.0 as usize),
                Some(Item::Function(function))
                    if ctx.krate.names.get(function.name) == Some("withPrecision")
            )
        }),
        "expected block-bodied arrow expression export to lower"
    );
    Ok(())
}

#[test]
fn unknown_and_readonly_unknown_array_types_lower() -> Result<(), String> {
    let source = ts!(r"
export function identity(value: unknown): unknown {
  return value;
}

export function passthrough(values: readonly unknown[]): readonly unknown[] {
  return values;
}
");
    let mut ctx = HirCtx::new();
    lower_ok(source, &mut ctx)?;
    ensure!(
        ctx.krate
            .types
            .all()
            .iter()
            .any(|ty| matches!(ty, Type::Unknown)),
        "expected unknown to lower as a distinct HIR type",
    );
    ensure!(
        ctx.krate
            .types
            .all()
            .iter()
            .any(|ty| matches!(ty, Type::List(item) if matches!(ctx.krate.types.get(*item), Some(Type::Unknown)))),
        "expected readonly unknown[] to lower as List<Unknown>",
    );
    Ok(())
}

#[test]
fn unknown_narrowing_guards_and_assertions_lower() -> Result<(), String> {
    let source = ts!(r#"
function assertString(value: unknown): asserts value is string {
  if (typeof value !== "string") {
    throw "not string";
  }
}

export function read(value: unknown): string {
  if (typeof value === "string") {
    return value;
  }
  assertString(value);
  return value;
}

export function isList(value: unknown): boolean {
  return Array.isArray(value);
}

export function isNull(value: unknown): boolean {
  return value === null;
}
"#);
    let mut ctx = HirCtx::new();
    lower_ok(source, &mut ctx)?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::UnknownIs { .. })),
        "expected unknown runtime tag checks",
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::UnknownCast { .. })),
        "expected narrowed unknown extraction",
    );
    Ok(())
}

#[test]
fn vitest_common_positive_matchers_lower_to_assertion_checks() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

test("common matchers", () => {
  expect(1 + 1).toEqual(2);
  expect([1, 2, 3]).toContain(2);
  expect([1, 2, 3]).toHaveLength(3);
  expect(["a"]).toStrictEqual(["a"]);
  expect([1, 2, 3]).not.toContain(4);
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/example.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let test_fn = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, test_fn)?;

    ensure!(test_fn.is_test);
    // Numeric operands compare with `Object.is` (`StrictNotEq`) under every
    // equality matcher, so `expect(1 + 1).toEqual(2)` is a strict comparison
    // while the structural matchers stay `NotEq`.
    ensure!(
        body.exprs
            .iter()
            .filter(|expr| matches!(
                expr.kind,
                ExprKind::BinOp {
                    op: BinOp::NotEq | BinOp::StrictNotEq,
                    ..
                }
            ))
            .count()
            >= 3
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListContains { .. }))
    );
    ensure!(
        body.exprs
            .iter()
            .filter(|expr| matches!(expr.kind, ExprKind::UnaryOp { .. }))
            .count()
            >= 2
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Len { .. }))
    );
    Ok(())
}

/// Regression: a deep-equality matcher hints the expected literal with the
/// actual's type. When the actual resolves to a non-array type (here a data-last
/// overload returning a `Fn(...) -> ...` function value), the array literal must
/// keep its own inferred `List` type instead of adopting the function hint, which
/// would emit `let tmp: Rc<dyn Fn(...)> = vec![...]` and fail to compile (E0308).
#[test]
fn to_strict_equal_expected_literal_ignores_non_array_actual_hint() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

function f(start: number, end: number): number[];
function f(count: number): (x: number) => number[];
function f(a: number, b?: number): unknown {
  return [] as unknown;
}

test("data-last overload", () => {
  expect(f(4)).toStrictEqual([0, 1, 2, 3]);
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_path_ok(source, "src/example.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let test_fn = module
        .items
        .iter()
        .find_map(|item_id| {
            let item = ctx.krate.items.get(usize::try_from(item_id.0).ok()?)?;
            match item {
                Item::Function(function) if function.is_test => Some(function),
                _ => None,
            }
        })
        .ok_or_else(|| "missing test function".to_owned())?;
    let body = function_body(&ctx, test_fn)?;

    let list_lit = body
        .exprs
        .iter()
        .find(|expr| matches!(expr.kind, ExprKind::ListLit(_)))
        .ok_or_else(|| "expected a list literal for the expected value".to_owned())?;
    ensure!(
        matches!(ctx.krate.types.get(list_lit.ty), Some(Type::List(_))),
        "expected list literal to keep its List type, got {:?}",
        ctx.krate.types.get(list_lit.ty),
    );
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListLit(_))
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Function(_)))),
        "no list literal may be typed as a function value",
    );
    Ok(())
}

#[test]
fn vitest_lifecycle_hooks_are_inlined_into_tests() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect, beforeEach, afterEach } from "vitest";

beforeEach(() => {
  expect(true).toBe(true);
});
afterEach(() => {
  expect(true).toBe(true);
});
test("uses hooks", () => {
  expect(true).toBe(true);
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/hooks.test.ts", &mut ctx)?;
    // Corrected expectation. Old requirement: both hooks were inlined into
    // the one test function (three statements). New requirement: `beforeEach`
    // is still inlined before the body, while `afterEach` is a hook function
    // of the module's test plan that the runner calls after the test, so it
    // also runs after a failing test, as in vitest.
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 2);
    let function = function_item(&ctx, module, 0)?;
    ensure!(!function.is_test, "the afterEach hook is lowered first");
    let test = function_item(&ctx, module, 1)?;
    ensure!(test.is_test);
    let body = function_body(&ctx, test)?;
    ensure!(
        body.stmts.len() >= 2,
        "expected beforeEach and test body statements"
    );
    let plan = ctx
        .krate
        .test_plans
        .first()
        .ok_or_else(|| "expected a test plan".to_owned())?;
    ensure_eq!(plan.tests.len(), 1);
    ensure_eq!(
        plan.scopes.first().map(|scope| scope.after_each.len()),
        Some(1)
    );
    Ok(())
}

#[test]
fn vitest_nested_describe_inherits_lifecycle_hooks() -> Result<(), String> {
    let source = ts!(r#"
import { describe, test, expect, beforeEach, afterEach } from "vitest";

describe("outer", () => {
  beforeEach(() => {
    expect(true).toBe(true);
  });
  describe("inner", () => {
    afterEach(() => {
      expect(true).toBe(true);
    });
    test("case", () => {
      expect(true).toBe(true);
    });
  });
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/nested-hooks.test.ts", &mut ctx)?;
    // Corrected expectation. Old requirement: the inner `afterEach` was
    // inlined into the test after its body. New requirement: it is a hook of
    // the inner `describe` scope that the runner calls after each test of
    // that scope (also after a failing one), while the inherited `beforeEach`
    // stays inlined before the body.
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 2);
    let function = function_item(&ctx, module, 1)?;
    ensure!(function.is_test);
    ensure_eq!(
        ctx.krate
            .symbols
            .get(function.name)
            .ok_or_else(|| "missing function symbol".to_owned())?,
        "test_outer_inner_case"
    );
    let body = function_body(&ctx, function)?;
    ensure!(
        body.stmts.len() >= 2,
        "expected inherited beforeEach and test body statements"
    );
    let plan = ctx
        .krate
        .test_plans
        .first()
        .ok_or_else(|| "expected a test plan".to_owned())?;
    // The file, `outer`, `inner`.
    ensure_eq!(plan.scopes.len(), 3);
    ensure_eq!(
        plan.scopes
            .get(2)
            .map(|scope| (scope.parent, scope.after_each.len())),
        Some((1, 1))
    );
    ensure_eq!(plan.tests.first().map(|test| test.scope), Some(2));
    Ok(())
}

#[test]
fn vitest_describe_bindings_tests_share_are_scope_slots() -> Result<(), String> {
    // Vitest calls a `describe` callback once, so its tests share its
    // bindings. A body binding written somewhere (`count`) or read by an
    // `afterEach` (`seen`) is a scope slot, initialized by the scope's
    // collection step, so the `afterEach` is a runner-called hook; a binding
    // only tests read (`label`) keeps its per-test replay, and so does the
    // setup-helper call (`register()`), whose hooks a replay reproduces.
    let source = ts!(r#"
import { describe, test, expect, afterEach } from "vitest";

function register(): void {}

describe("suite", () => {
  let count = 0;
  const seen: string[] = [];
  const label = "x";
  register();
  afterEach(() => {
    seen.push("done");
  });
  test("first", () => {
    count += 1;
    expect(count + label.length).toBe(2);
  });
  test("second", () => {
    expect(seen.length + count).toBe(2);
  });
});
"#);
    let mut ctx = HirCtx::new();
    lower_path_ok(source, "src/describe-slots.test.ts", &mut ctx)?;
    let plan = ctx
        .krate
        .test_plans
        .first()
        .ok_or_else(|| "expected a test plan".to_owned())?;
    let suite = plan
        .scopes
        .get(1)
        .ok_or_else(|| "expected the describe scope".to_owned())?;
    ensure!(suite.collect.is_some(), "expected a collection step");
    ensure_eq!(suite.after_each.len(), 1);
    let slots: Vec<&str> = ctx
        .krate
        .items
        .iter()
        .filter_map(|item| match item {
            Item::MutableGlobal(global) => ctx.krate.symbols.get(global.name),
            _ => None,
        })
        .collect();
    ensure_eq!(slots, vec!["count", "seen"]);
    // `label` and the helper call still replay into each test.
    let tests: Vec<_> = ctx
        .krate
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(function) if function.is_test => Some(function),
            _ => None,
        })
        .collect();
    ensure_eq!(tests.len(), 2);
    for test in tests {
        let body = test
            .body
            .and_then(|body| ctx.krate.bodies.get(usize::try_from(body.0).ok()?))
            .ok_or_else(|| "missing test body".to_owned())?;
        let named = |name: &str| {
            body.locals
                .iter()
                .any(|local| local.name.and_then(|n| ctx.krate.symbols.get(n)) == Some(name))
        };
        ensure!(named("label"), "`label` keeps its per-test replay");
        ensure!(
            !named("count") && !named("seen"),
            "scope slots are not replayed"
        );
    }
    Ok(())
}

#[test]
fn vitest_top_level_clock_calls_run_once_in_the_module_body() -> Result<(), String> {
    // Vitest keeps the fake clock for the whole file and never resets it
    // between tests, so a top-level `vi.setSystemTime` runs once, with the
    // module body, and is not replayed into each test (where it would undo a
    // test's own `vi.useRealTimers()` before the next test).
    let source = ts!(r#"
import { test, expect, vi } from "vitest";

vi.setSystemTime(1500000000000);

test("reads the clock", () => {
  expect(Date.now()).toBe(1500000000000);
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/clock.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let sets_clock = |body: &smelt_hir::Body| {
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DateSetNow { .. }))
    };
    ensure!(sets_clock(module_body(&ctx, module)?));
    let test = function_item(&ctx, module, 0)?;
    ensure!(test.is_test);
    ensure!(!sets_clock(function_body(&ctx, test)?));
    Ok(())
}

#[test]
fn vitest_setup_helpers_inline_registered_before_each_callbacks() -> Result<(), String> {
    let source = ts!(r#"
import { beforeEach, describe, test, vi } from "vitest";

function fakeClock(date: Date) {
  beforeEach(() => {
    vi.useFakeTimers({ now: date });
  });
}

describe("clock", () => {
  fakeClock(new Date(2020, 0, 1));
  test("reads the mocked clock", () => {
    Date.now();
  });
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/setup-helper.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let helper_has_clock_setup = module
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, _)| function_item(&ctx, module, index).ok())
        .filter(|function| !function.is_test)
        .filter_map(|function| function_body(&ctx, function).ok())
        .any(|body| {
            body.exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::DateSetNow { .. }))
        });
    ensure!(helper_has_clock_setup);
    Ok(())
}

#[test]
fn node_assert_deep_strict_equal_identifier_lowers() -> Result<(), String> {
    let source = ts!(r#"
import { test } from "vitest";
import { deepStrictEqual } from "node:assert";

test("assert helper", () => {
  deepStrictEqual(1 + 1, 2);
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/assert.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::BinOp {
                op: BinOp::NotEq,
                ..
            }
        )),
        "expected deepStrictEqual identifier to lower to an assertion check",
    );
    Ok(())
}

#[test]
fn node_assert_default_member_calls_lower_as_statements() -> Result<(), String> {
    let source = ts!(r#"
import assert from "node:assert";

assert.strictEqual(1, 1);
assert.deepStrictEqual("same", "same");
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/assert-basic.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::If { .. })),
        "expected node assert calls to lower into assertion checks",
    );
    Ok(())
}

#[test]
fn vitest_test_each_expands_literal_rows() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

test.each([[1, 2, 3], [2, 3, 5]])("adds", (a, b, expected) => {
  expect(a + b).toBe(expected);
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/table.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 2);
    for index in 0..module.items.len() {
        let function = function_item(&ctx, module, index)?;
        ensure!(function.is_test);
    }
    Ok(())
}

#[test]
fn vitest_test_each_accepts_scalar_rows() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

test.each([Number.NaN, Number.POSITIVE_INFINITY])("value", (value) => {
  expect(value).toBe(value);
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/scalar-table.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 2);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn vitest_to_throw_lowers_arrow_callback_assertion() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

function fail(): void {
  throw "boom";
}

test("throws", () => {
  expect(() => fail()).toThrow("boom");
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/to-throw.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    let body_id = function
        .body
        .ok_or_else(|| "missing test body id".to_owned())?;
    let body = ctx
        .krate
        .bodies
        .get(body_id.0 as usize)
        .ok_or_else(|| "missing test body".to_owned())?;
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::TryCatch { .. })),
        "expected toThrow to lower through try/catch",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn vitest_to_throw_lowers_bound_function_callback_assertion() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

function noop(value?: number): void {}

test("does not throw", () => {
  const block = noop.bind(null);
  expect(block).not.toThrow();
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/to-throw-bound.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    let body_id = function
        .body
        .ok_or_else(|| "missing test body id".to_owned())?;
    let body = ctx
        .krate
        .bodies
        .get(body_id.0 as usize)
        .ok_or_else(|| "missing test body".to_owned())?;
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::TryCatch { .. })),
        "expected bound toThrow to lower through try/catch",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn vitest_to_throw_preserves_throwing_bound_function_type() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

function fail(value: string): never {
  throw new RangeError(value);
}

test("throws", () => {
  expect(fail.bind(null, "bad")).toThrow();
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/to-throw-bound-error.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    let body_id = function
        .body
        .ok_or_else(|| "missing test body id".to_owned())?;
    let body = ctx
        .krate
        .bodies
        .get(body_id.0 as usize)
        .ok_or_else(|| "missing test body".to_owned())?;
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::TryCatch { .. })),
        "expected throwing bound toThrow to lower through try/catch",
    );
    let throwing_assertion_callee = body
        .exprs
        .iter()
        .find_map(|expr| matches!(expr.kind, ExprKind::TypeAssert { .. }).then_some(expr.ty))
        .ok_or_else(|| "missing throwing assertion callable cast".to_owned())?;
    ensure!(
        matches!(
            ctx.krate.types.get(throwing_assertion_callee),
            Some(Type::Function(function)) if function.may_throw
        ),
        "toThrow call site must use a throwing callable ABI",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn vitest_expect_matchers_lower_inside_nested_test_blocks() -> Result<(), String> {
    let source = ts!(r#"
import { test, expect } from "vitest";

test("loop", () => {
  for (const value of [1, 2]) {
    expect(value).toBe(value);
  }
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/nested-expect.test.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body_id = function
        .body
        .ok_or_else(|| "missing test body id".to_owned())?;
    let body = ctx
        .krate
        .bodies
        .get(body_id.0 as usize)
        .ok_or_else(|| "missing test body".to_owned())?;
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::If { .. })),
        "expected nested matcher to lower into an assertion branch",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_symbol_brand_and_type_query_metadata() -> Result<(), String> {
    let source = ts!(r#"
const Brand = Symbol("Brand");
export type Branded = typeof Brand;
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::Literal(Literal::Symbol(ref value)) if value.starts_with("Symbol(Brand)@")
        )),
        "expected Symbol(...) to lower to an opaque symbol literal",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_unhinted_empty_array_as_unknown_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(ts!("const values = [];"), &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            ctx.krate.types.get(expr.ty),
            Some(Type::List(item)) if matches!(ctx.krate.types.get(*item), Some(Type::Unknown))
        )),
        "expected unhinted empty array to lower as unknown[]",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_single_spread_array_literal_as_list_clone() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("const data: number[] = [1, 2]; const cloned = [...data];"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .filter(|expr| matches!(ctx.krate.types.get(expr.ty), Some(Type::List(_))))
            .count()
            >= 2,
        "expected spread clone to lower as a list expression",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_array_length_constructor_as_list_container() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(ts!("const result = new Array<number[]>(3);"), &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    // `new Array<T>(3)` allocates LENGTH 3 in JavaScript, so it lowers to a
    // sized allocation, not the empty list container it used to build (which
    // dropped the length and left every `.length`-driven consumer empty).
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListFromLength { .. })),
        "expected Array constructor to lower as a sized list allocation",
    );
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            ctx.krate.types.get(expr.ty),
            Some(Type::List(item))
                if matches!(ctx.krate.types.get(*item), Some(Type::List(_)))
        )),
        "expected Array constructor generic to become the list item type",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_index_access_on_union_collections() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function read(value: number[] | [string]): number | string {
  return value[0];
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    ensure!(matches!(
        ctx.krate.types.get(function.return_ty),
        Some(Type::Union(items)) if items.len() == 2
    ));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_array_destructuring_rest_binding() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("const values: number[] = [1, 2, 3]; const [head, ...tail] = values;"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListSlice { .. })),
        "expected array rest destructuring to lower as a list slice",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_nested_array_destructuring_rest_binding() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(
            "const chunks: (string | number)[][] = [[\"abc\", 1, 2]]; const [[first, second, ...otherItems]] = chunks;"
        ),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListSlice { .. })),
        "expected nested array rest destructuring to lower as a list slice",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_unhinted_empty_array_call_argument_as_unknown_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function passthrough(values: unknown[]): unknown[] {
  return values;
}

const result = passthrough([]);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs.iter().any(|expr| {
            matches!(expr.kind, ExprKind::ListLit(ref items) if items.is_empty())
                && matches!(
                    ctx.krate.types.get(expr.ty),
                    Some(Type::List(item)) if ctx.krate.types.get(*item) == Some(&Type::Unknown)
                )
        }),
        "expected unhinted [] to lower as unknown[]",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_destructured_arrow_function_parameters() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Limits = { min?: number; max?: number };
const clampImplementation = (value: number, { min, max }: Limits): number =>
  min !== undefined && value < min ? min : max !== undefined && value > max ? max : value;
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Closure, Conditional);
    ensure!(crate_has_field(&ctx, "max"), "no read of field `max`");
    ensure!(crate_has_field(&ctx, "min"), "no read of field `min`");
    Ok(())
}

#[test]
fn lowers_object_constraint_and_structured_clone() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function cloneObject<T extends object>(value: T): T {
  return structuredClone(value);
}
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "clone_object", "clone_object<T>(value: T) -> T")?;
    ensure_no_exprs!(&ctx, ClosureCall);
    Ok(())
}

#[test]
fn lowers_push_into_unknown_array() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: unknown[] = [];
const copied: Record<PropertyKey, unknown> = {};
values.push(copied);
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListPush);
    Ok(())
}

#[test]
fn lowers_object_prototype_and_entries_on_generic_object() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function inspect<T extends object>(value: T): unknown {
  const prototype = Object.getPrototypeOf(value);
  const same = prototype === Object.prototype;
  const entries = Object.entries(value);
  return entries[0];
}
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "inspect", "inspect<T>(value: T) -> Unknown")?;
    ensure_exprs!(&ctx, PrototypeSentinel, DictProjection);
    Ok(())
}

#[test]
fn lowers_unknown_array_cycle_lookup() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function lookup<T>(value: T, refFrom: unknown[] = [], refTo: unknown[] = []): T {
  const idx = refFrom.indexOf(value);
  return refTo[idx] as T;
}
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "lookup",
        "lookup<T>(value: T, ref_from: List<Unknown>, ref_to: List<Unknown>) -> T",
    )?;
    ensure_exprs!(&ctx, ListSearch, Index);
    Ok(())
}

#[test]
fn lowers_unknown_array_index_assignment() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function copy(index: number, item: unknown): unknown[] {
  const copiedValue: unknown[] = [];
  copiedValue[index] = item;
  return copiedValue;
}
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "copy",
        "copy(index: Float, item: Unknown) -> List<Unknown>",
    )?;
    ensure_exprs!(&ctx, Index);
    Ok(())
}

#[test]
fn lowers_array_entries_for_destructured_for_of() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function copy(value: readonly unknown[]): unknown[] {
  const copiedValue: unknown[] = [];
  for (const [index, item] of value.entries()) {
    copiedValue[index] = item;
  }
  return copiedValue;
}
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "copy", "copy(value: List<Unknown>) -> List<Unknown>")?;
    ensure_exprs!(&ctx, ListProjection, TupleIndex);
    Ok(())
}

#[test]
fn lowers_any_like_unknown_access_in_test_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r"
const value: any = { a: [{ b: 1 }] };
const first = value.a[0].b;
"),
        "src/clone.test.ts",
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Index);
    ensure!(crate_has_field(&ctx, "b"), "no read of field `b`");
    Ok(())
}

#[test]
fn lowers_object_and_regexp_array_elements() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values = [{ a: (x: number): number => x + x }, /x/u];
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Closure, ListLit);
    ensure!(crate_has_new(&ctx, "RegExp"), "no construction of `RegExp`");
    Ok(())
}

#[test]
fn lowers_nullish_expect_matchers() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r#"
import { expect, test } from "vitest";

test("nullish", () => {
  expect(undefined).toBeUndefined();
  expect(null).toBeNull();
});
"#),
        "src/nullish.test.ts",
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "test_nullish", "test_nullish() -> None")?;
    Ok(())
}

#[test]
fn lowers_type_test_index_access_on_unknown_metadata() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { expectTypeOf, test } from "vitest";

test("metadata", () => {
  const value = 1 as unknown;
  expectTypeOf(value[0]).toEqualTypeOf<unknown>();
});
"#),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "test_metadata", "test_metadata() -> None")?;
    ensure_exprs!(&ctx, Index, TypeAssert);
    Ok(())
}

#[test]
fn lowers_declaration_type_test_index_access_on_unknown_metadata() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        "const value = 1 as unknown; const item = value[0];",
        "src/value.test-d.ts",
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Index);
    Ok(())
}

#[test]
fn lowers_runtime_index_access_on_unknown_metadata() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("function read(value: unknown): unknown { return value[0]; }"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "read", "read(value: Unknown) -> Unknown")?;
    ensure_exprs!(&ctx, Index);
    Ok(())
}

/// A rest-bearing function must not lend its rest slot to a same-named
/// function in another module. es-toolkit declares both `compat/function/delay`
/// (`delay(fn, wait, ...args)`, with a rest) and `promise/delay`
/// (`delay(ms, options = {})`, no rest). Because `function_rests` is keyed on
/// the bare function name, the compat rest slot used to leak into promise
/// `delay`, synthesizing a spurious empty rest-list argument for the omitted
/// `options` and mistyping it against the declared record parameter. The
/// resolved item is authoritative, so the promise-delay call must lower with
/// exactly its single supplied argument.
#[test]
fn same_named_rest_function_does_not_leak_rest_slot_across_modules() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export function delay(
  fn: (...args: readonly unknown[]) => unknown,
  wait: number,
  ...args: readonly unknown[]
): unknown {
  return fn(...args);
}
"),
        "src/compat.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r"
interface DelayOptions {
  signal?: number;
}
export function delay(ms: number, { signal }: DelayOptions = {}): number {
  return ms;
}
export function run(): number {
  return delay(100);
}
"),
        "src/promise.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let run = named_function_item(&ctx, module, "run")?;
    let body = function_body(&ctx, run)?;
    let mut saw_call = false;
    for expr in &body.exprs {
        if let ExprKind::Call { args, .. } = &expr.kind {
            saw_call = true;
            ensure_eq!(args.len(), 1);
        }
    }
    ensure!(saw_call);
    Ok(())
}
