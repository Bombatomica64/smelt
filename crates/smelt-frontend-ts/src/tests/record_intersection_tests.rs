//! What an intersection of records lowers to: the record that extends them
//! all, one type for every spelling of it.

use super::recursive_alias_tests::{arms, field, param_type};
use super::*;

/// The lowered types of the parameters of `f`, the function `source` declares.
fn parameters<const COUNT: usize>(
    ctx: &mut HirCtx,
    source: &str,
) -> Result<[smelt_hir::TypeId; COUNT], String> {
    lower_ok(source, ctx)?;
    let mut found = [ctx.krate.types.intern(Type::Never); COUNT];
    for (index, slot) in found.iter_mut().enumerate() {
        *slot = param_type(ctx, "f", index)?;
    }
    Ok(found)
}

#[test]
fn every_spelling_is_one_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let [alias, inline, literals, later] = parameters(
        &mut ctx,
        ts!("type Both = Left & Right
             export function f(
                 a: Both, b: Left & Right, c: { a: number } & { b: number }, d: Later): void {}
             type Later = (Left & Right)
             interface Left { a: number }
             interface Right { b: number }"),
    )?;
    ensure_eq!([inline, literals, later], [alias; 3]);
    ensure_eq!(field(&ctx, alias, "a")?.1, false);
    ensure_eq!(field(&ctx, alias, "b")?.1, false);
    Ok(())
}

#[test]
fn a_member_with_all_the_properties_is_the_intersection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let [dog, both, reversed] = parameters(
        &mut ctx,
        ts!("interface Animal { name: string }
             interface Dog extends Animal { bark: boolean }
             export function f(a: Dog, b: Animal & Dog, c: Dog & Animal): void {}"),
    )?;
    ensure_eq!([both, reversed], [dog; 2]);
    Ok(())
}

#[test]
fn a_shared_property_is_required_when_one_member_requires_it() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let [required, optional] = parameters(
        &mut ctx,
        ts!("interface Opt { id?: string; n: number }
             export function f(a: Opt & { id: string }, b: Opt & { id?: string; m: number }): void {}"),
    )?;
    ensure_eq!(field(&ctx, required, "id")?.1, false);
    ensure_eq!(field(&ctx, optional, "id")?.1, true);
    Ok(())
}

#[test]
fn members_that_disagree_on_a_literal_leave_no_value() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let [text, named, inline] = parameters(
        &mut ctx,
        ts!(
            "type Never = { k: \"a\" } & { k: \"b\" }
             export function f(
                 a: string, b: Never | string, c: ({ k: \"a\" } & { k: \"b\" }) | string): void {}"
        ),
    )?;
    ensure_eq!([named, inline], [text; 2]);
    Ok(())
}

#[test]
fn a_union_distributes_and_loses_the_impossible_arms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let [named, circle, round] = parameters(
        &mut ctx,
        ts!(
            "interface Circle { kind: \"circle\"; r: number }
             interface Square { kind: \"square\"; s: number }
             type Shape = Circle | Square
             export function f(
                 a: Shape & { name: string }, b: Circle, c: Shape & { kind: \"circle\" }): void {}"
        ),
    )?;
    let named = arms(&ctx, named)?;
    ensure_eq!(named.len(), 2);
    for arm in named {
        field(&ctx, arm, "name")?;
    }
    ensure_eq!(round, circle);
    Ok(())
}

/// Each `next` is the intersection itself, not one level of it.
#[test]
fn the_intersection_of_recursive_records_holds_itself() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let [both] = parameters(
        &mut ctx,
        ts!("interface A { next: A; x: number }
             interface B { next: B; y: number }
             export function f(a: A & B): void {}"),
    )?;
    ensure_eq!(field(&ctx, both, "next")?.0, both);
    Ok(())
}

/// The name of the struct of `A & B`, which holds itself, after `before`.
fn recursive_name(before: &str, arg: &str) -> Result<String, String> {
    let mut ctx = HirCtx::new();
    let source = format!(
        "{before}
         interface A<T> {{ next: A<T> | null; x: T }}
         interface B {{ next: B | null; y: string }}
         export function f(a: A<{arg}> & B): void {{}}"
    );
    let [both] = parameters(&mut ctx, &source)?;
    Ok(smelt_hir::type_display(&ctx.krate, both))
}

/// An edit elsewhere in the program does not rename the struct; its members and
/// their arguments do.
#[test]
fn a_recursive_intersection_is_named_by_how_its_members_are_spelled() -> Result<(), String> {
    let name = recursive_name("", "number")?;
    let others = "interface Other { a: Map<string, bigint[]>; b?: Set<number> }
                  type Pair = [Other, symbol];
                  export function g(p: Pair, o: Other | null): void {}";
    ensure_eq!(recursive_name(others, "number")?, name);
    let null = recursive_name("", "null")?;
    ensure!(null != name);
    ensure!(null != recursive_name("", "undefined")?);
    Ok(())
}
