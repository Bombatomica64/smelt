//! Functions that make a class from the class they are given.

use super::*;

/// The diagnostics of `source` with its class copies found, as the driver does.
fn copied_lowering_errors(source: &str) -> Result<Vec<SmeltError>, String> {
    let mut ctx = HirCtx::new();
    let path = "src/main.ts";
    record_module_declarations(source, FileId(0), path, &mut ctx);
    record_class_copies(&[(path, source, FileId(0))], &mut ctx);
    checked_lowering_errors(source, &mut ctx)
}

#[test]
fn a_function_that_gives_itself_its_own_class_is_named() -> Result<(), String> {
    let errors = copied_lowering_errors(ts!(r"
type Constructor<T = object> = new (...args: any[]) => T;
class First { v = 1; }
function stack(B: Constructor<First>, n: number): Constructor<First> {
  return n > 0 ? stack(class extends B {}, n - 1) : B;
}
export const made = new (stack(First, 3))().v;
"))?;
    ensure!(
        errors
            .iter()
            .any(|error| error.message.contains("(`stack` -> its class -> `stack`)")),
        "the cycle is not named: {errors:?}"
    );
    Ok(())
}

#[test]
fn a_loop_that_gives_a_function_its_own_class_is_named() -> Result<(), String> {
    let errors = copied_lowering_errors(ts!(r"
type Maker = new (...args: any[]) => { v: number };
class First { v = 1; }
function Tagged<T extends Maker>(Base: T) { return class extends Base {}; }
let Made: Maker = First;
for (let turn = 0; turn < 3; turn++) Made = Tagged(Made);
export const made = new Made().v;
"))?;
    ensure!(
        errors.iter().any(|error| error
            .message
            .contains("(`Tagged` -> its class -> `Tagged`)")),
        "the cycle is not named: {errors:?}"
    );
    Ok(())
}

#[test]
fn a_class_lost_on_its_way_back_is_named() -> Result<(), String> {
    let errors = copied_lowering_errors(ts!(r"
type Maker = new (...args: any[]) => { v: number };
class First { v = 1; }
function Tagged<T extends Maker>(Base: T) { return class extends Base {}; }
const held: any = { keep: (value: any) => value };
export const made = new (Tagged(held.keep(Tagged(First))))().v;
"))?;
    ensure!(
        errors.iter().any(|error| error
            .message
            .contains("(`Tagged` -> its class -> that value -> `Tagged`)")),
        "the cycle is not named: {errors:?}"
    );
    Ok(())
}
