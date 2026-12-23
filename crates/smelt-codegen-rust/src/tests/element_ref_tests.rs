//! Which rendering each list element read gets: in place (`element_ref`) where
//! nothing in its statement may write the list, a copy in a block that ends
//! the borrow first where something may (`smelt_mir::list_borrow`).
//!
//! The runtime behaviour, including callbacks that push, overwrite and pop the
//! list being read, is pinned by the `list_element_callback_mutation`
//! node-parity fixture; these tests pin the emitted forms and types.

use super::{emitted_function_body, source_for};

/// `sumBy` as es-toolkit writes it: a loop handing each element to a callback.
const SUM_BY: &str = r"
function sumBy<T>(items: readonly T[], getValue: (item: T, index: number) => number): number {
  let result = 0;
  for (let i = 0; i < items.length; i++) {
    result += getValue(items[i], i);
  }
  return result;
}
";

/// A loop called only from outside the program hands its `&T` callback the
/// element in place: the hand port's `get_value(&items[i], i)`, no copy.
#[test]
fn an_element_handed_to_an_outside_callback_is_looked_at_in_place() {
    let source = source_for(&SUM_BY.replace("function sumBy", "export function sumBy"));
    let body = emitted_function_body(&source, "fn sum_by<");
    assert!(
        body.contains("get_value(&(*items.element_ref(i, || "),
        "{body}"
    );
    assert!(!body.contains(".cloned()"), "{body}");
}

/// A loop some caller hands a callback that pushes to a captured alias of the
/// list copies each element in a block, so the borrow ends before the
/// callback runs; the callback still receives a `&T`.
#[test]
fn an_element_read_across_a_writing_callback_releases_the_borrow() {
    let source = source_for(&format!(
        "{SUM_BY}
export function grow(xs: {{ v: number }}[]): number {{
  const alias = xs;
  return sumBy(xs, (item, i) => {{
    if (i < 2) alias.push({{ v: item.v + 1 }});
    return item.v;
  }});
}}
"
    ));
    let body = emitted_function_body(&source, "fn sum_by<");
    assert!(
        body.contains(
            "get_value(&({ let smelt_element = items.borrow()[i].clone(); smelt_element })"
        ),
        "{body}"
    );
    assert!(!body.contains(".element_ref("), "{body}");
}

/// A number element costs nothing to copy: its read keeps the copying form
/// even where it could hold the borrow.
#[test]
fn a_scalar_element_keeps_its_copy() {
    let source = source_for(
        r"
export function total(items: number[], weight: (n: number) => number): number {
  let result = 0;
  for (let i = 0; i < items.length; i++) {
    result += weight(items[i]);
  }
  return result;
}
",
    );
    let body = emitted_function_body(&source, "fn total(");
    assert!(!body.contains(".element_ref("), "{body}");
    assert!(!body.contains("let smelt_element"), "{body}");
}
