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
    let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();
    ensure!(
        messages
            .iter()
            .any(|message| message.contains("(`stack` -> its class -> `stack`)")),
        "the cycle is not named: {messages:?}"
    );
    Ok(())
}
