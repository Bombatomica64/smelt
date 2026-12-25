//! Which loops over a Python `dict` or `set` keep the check that raises
//! `RuntimeError` when the loop changed the collection's size. What the check
//! does is pinned by the `collections_changed_in_loops` parity fixtures.

use super::*;

/// Declarations every case can use.
const HELPERS: &str = r"
class Box:
    def __init__(self) -> None:
        self.held: dict[str, int] = {}
        self.total: int = 0
    def put(self, key: str) -> None:
        self.held[key] = 1
    def add(self, value: int) -> None:
        self.total += value

def drop(d: dict[str, int], key: str) -> None:
    d.pop(key, 0)

def drop_later(d: dict[str, int], key: str) -> None:
    drop(d, key)

def tally(d: dict[str, int]) -> int:
    counts: dict[int, int] = {}
    for value in d.values():
        counts[value] = counts.get(value, 0) + 1
    return len(counts)
";

/// The body of `f(d, e, s, xs, box)`, whose statements are `body`.
fn emitted(body: &str) -> String {
    let indented = body.replace('\n', "\n    ");
    let source = source_for_py(&format!(
        "{HELPERS}\ndef f(d: dict[str, int], e: dict[str, int], s: set[int], xs: list[int], box: Box) -> int:\n    {indented}\n    return 0\n"
    ));
    emitted_function_body(&source, "fn f(").to_owned()
}

/// A loop that may resize a collection it could be walking keeps the check.
#[test]
fn a_loop_that_may_resize_what_it_walks_is_checked() {
    for body in [
        "for k in d:\n    del d[k]",
        "for k in d:\n    d[k] = 1",
        "for k in d:\n    d.pop(k, 0)",
        "for k in d:\n    d.setdefault(k, 1)",
        "for k in d:\n    d.clear()",
        "for k in d:\n    d.update(e)",
        // Another parameter can be the same dict.
        "for k in d:\n    e[k] = 1",
        "for x in s:\n    s.discard(x)",
        "for x in s:\n    s.add(x)",
        "for k in d:\n    drop(d, k)",
        "for k in d:\n    drop_later(e, k)",
        "for k in box.held:\n    box.put(k)",
        // The change sits in an inner loop, or after one.
        "for k in d:\n    for x in xs:\n        d[str(x)] = x",
        "own: dict[str, int] = {'a': 1}\nfor k in own:\n    own[k + k] = 1",
        "own: dict[str, int] = {'a': 1}\nalias = own\nfor k in own:\n    alias[k + k] = 1",
        // A dict read back from a list can be any the body put there.
        "own: dict[str, int] = {'a': 1}\nkept = [own]\nfor k in kept[0]:\n    own[k + k] = 1",
    ] {
        let text = emitted(body);
        assert!(
            text.contains("smelt_py_next_position("),
            "this loop may resize what it walks:\n{body}\n{text}"
        );
    }
}

/// A loop that cannot takes a plain step, so it cannot throw.
#[test]
fn a_loop_that_cannot_resize_what_it_walks_is_not_checked() {
    for body in [
        "for k in d:\n    print(k)",
        "total = 0\nfor k, v in d.items():\n    total += v",
        "for x in s:\n    xs.append(x)",
        "for v in d.values():\n    box.add(v)",
        "for k in d:\n    print(tally(e))",
        "own: dict[str, int] = {}\nfor k, v in d.items():\n    own[k] = v\nprint(len(own))",
        "own: set[int] = set()\nfor x in s:\n    if x not in own:\n        own.add(x)",
        // A dict the body built after it was called is not one it was given.
        "own: dict[str, int] = {'a': 1}\nkept = [own]\nfor k in d:\n    own[k] = len(kept)",
        // The change comes after the loop.
        "for k in d:\n    print(k)\nd.clear()",
    ] {
        let text = emitted(body);
        assert!(
            text.contains("smelt_next_slot(") && !text.contains("smelt_py_next_position("),
            "this loop cannot resize what it walks:\n{body}\n{text}"
        );
    }
}

/// Declarations every TypeScript case can use.
const TS_HELPERS: &str = r"
class Tally {
  counts = new Map<string, number>();
  sum = 0;
  drop(key: string): void { this.counts.delete(key); }
}
function drop(m: Map<string, number>, key: string): void { m.delete(key); }
function size(m: Map<string, number>): number { let n = 0; for (const [,] of m) n++; return n; }
const shared = new Map<string, number>([['a', 1]]);
function dropShared(key: string): void { shared.delete(key); }
";

/// The body of `f(m, n, s, tally, each)`, whose statements are `body`.
fn emitted_ts(body: &str) -> String {
    let source = source_for(&format!(
        "{TS_HELPERS}\nexport function f(m: Map<string, number>, n: Map<string, number>, s: Set<string>, tally: Tally, each: (key: string) => void): number {{\n  let total = 0;\n  {body}\n  return total;\n}}\n{TS_CALLS}"
    ));
    emitted_function_body(&source, "fn f(").to_owned()
}

/// A call of `f` whose callback deletes from the map it loops over.
const TS_CALLS: &str = r"
const given = new Map<string, number>([['a', 1], ['b', 2]]);
f(given, given, new Set(['a']), new Tally(), (key) => { given.delete(key); });
";

/// A loop that may write the collection it walks finds each entry by position.
#[test]
fn a_loop_that_may_write_what_it_walks_keeps_its_position() {
    for body in [
        "for (const [k] of m) m.delete(k);",
        "for (const [k] of m) m.set(k + k, 1);",
        "for (const [k] of m) n.delete(k);",
        "for (const [k] of m) drop(m, k);",
        "for (const [k] of m) drop(n, k);",
        "for (const [k] of m) each(k);",
        "for (const [k] of tally.counts) tally.drop(k);",
        "for (const [k] of shared) dropShared(k);",
        "for (const x of s) s.delete(x);",
        "for (const [k] of m) for (const x of s) if (x === k) m.delete(x);",
        "const same = m; for (const [k] of m) same.delete(k);",
        "const end = () => m.clear(); for (const [k, v] of m) { total += v; end(); }",
    ] {
        let text = emitted_ts(body);
        assert!(
            text.contains(".smelt_next_position(0)"),
            "this loop may write what it walks:\n{body}\n{text}"
        );
    }
}

/// One that cannot steps over the storage.
#[test]
fn a_loop_that_cannot_write_what_it_walks_steps_over_the_storage() {
    for body in [
        "for (const [k, v] of m) total += v + k.length;",
        "for (const v of m.values()) total += v;",
        "for (const x of s) total += x.length;",
        "for (const [k, v] of m) tally.sum += v;",
        "for (const [k] of m) total += size(n);",
        "for (const [k] of m) total += n.get(k) ?? 0;",
        "const own = new Map<string, number>(); for (const [k, v] of m) own.set(k, v); total = own.size;",
        "for (const [k] of m) for (const x of s) if (x === k) total++;",
        "for (const [k, v] of m) total += v; m.clear();",
        // The step after a delete is never taken.
        "for (const [k, v] of m) { if (v > 1) { m.delete(k); break; } }",
    ] {
        let text = emitted_ts(body);
        assert!(
            text.contains(".smelt_next_slot(0)") && !text.contains("smelt_next_position("),
            "this loop cannot write what it walks:\n{body}\n{text}"
        );
    }
}
