#!/usr/bin/env python3
"""Writes the parity fixtures `lists_written_while_viewed.ts` and
`lists_written_by_any_name.ts`.

Each way to write a list (`WRITERS`: one for each source of `Ends` in
`crates/smelt-mir/src/list_borrow/list_writes.rs`) is put in each place where an
element of the list is in use or no longer is (`SHAPES`). In the second file, each way to
name the list that is written (`NAMES`) with each store that needs no typed list
(`STORES`), each operation that runs program code (`RUNS`), and each way to give a list
that the function makes a second name (`OWN`). A source that the
compiler leaves out stops the generated program with "already borrowed".

    python3 scripts/list_view_cases.py          # write it
    python3 scripts/list_view_cases.py --check  # fail if it is not up to date
"""

import sys
from pathlib import Path

FIXTURES = (
    Path(__file__).resolve().parent.parent
    / "crates/smelt-transpiler/tests/fixtures/node-parity"
)

# How the list `xs` is written at `i`: an expression that is a number.
WRITERS = {
    "store": "size((xs[i] = fresh(i)))",
    "push": "xs.push(fresh(i))",
    "splice": "xs.splice(0, 1, fresh(i)).length",
    "sort": "xs.sort((a, b) => b.name.length - a.name.length).length",
    "alias": "ys.push(fresh(i))",
    "called": "put(xs, i)",
    "through": "putThrough(xs, i)",
    "shared": "putShared(i)",
    "closure": "own(i)",
    "callback": "given(i)",
    "untyped": "Number(loose(i))",
    "method": "box.put(i)",
    "getter": "box.next",
    "setter": "(box.at = i)",
    "to_string": "`${box}`.length",
    "value_of": "Number(box)",
    "to_json": "JSON.stringify(box).length",
    "comparator": "[2, 1].sort((a, b) => a - b + 0 * given(i)).length",
    "walk": "[1].map((one) => one + put(xs, i)).length",
    "iterator": "drain(steps(xs, i))",
    "given_element": "putBeside(xs, item)",
    "union_method": "boxOrCrate(xs, i).put(i)",
    "optional_method": "(maybePuts(box).put?.(i) ?? 0)",
    "bound_method": "box.put.bind(box)(i)",
    "replaced": "(xs = [fresh(5), fresh(6), fresh(7)]).length",
}

# The same for an element reached through objects: what a called function does to
# them meanwhile, and the element that is read.
REACHED = {
    "list_written": ("writeList(rack, i)", "rack.box.items[i]"),
    "list_replaced": ("replaceList(rack)", "rack.box.items[i]"),
    "object_replaced": ("replaceBox(rack)", "rack.box.items[i]"),
    "row_written": ("writeRow(rack, i)", "rack.rows[0][i]"),
    "row_replaced": ("replaceRow(rack)", "rack.rows[0][i]"),
    "rows_emptied": ("emptyRows(rack)", "rack.rows[0][i]"),
}

# How the list that is written is named: the parameter, what `xs` is passed as, and
# the statement around the store `STORE`, in which the list is called what is last.
NAMES = {
    "any": ("b: any", "xs", "STORE", "b"),
    "unknown": ("b: unknown", "xs", "if (Array.isArray(b)) { STORE }", "b"),
    "cast": ("b: Item[]", "xs", "STORE", "(b as any)"),
    "union": ("b: Item[] | number", "xs", 'if (typeof b !== "number") { STORE }', "b"),
    "optional": ("b: Item[] | undefined", "xs", "if (b) { STORE }", "b"),
    "any_field": ("b: any", "{ list: xs }", "STORE", "b.list"),
    "field_any": ("b: { list: any }", "{ list: xs }", "STORE", "b.list"),
    "deep": ("b: any", "{ a: [{ list: xs }] }", "STORE", "b.a[0].list"),
    "indexed": ("b: Like", "xs", "STORE", "b"),
    "bounded": ("b: B", "xs", "STORE", "b"),
    "rest": ("...b: any[]", "xs", "STORE", "b[0]"),
    "local": ("b: Item[]", "xs", "const l: any = b;\n    STORE", "l"),
    "global": ("b: Item[]", "xs", "STORE", "loose"),
    "map_value": ("b: Map<string, any>", 'new Map([["k", xs]])', "STORE", 'b.get("k")'),
}

# The stores.
STORES = {
    "store": "LIST[i] = fresh(i);",
    "length": "LIST.length = 3;",
    "assign": "Object.assign(LIST, [fresh(i)]);",
    "reflect": "Reflect.set(LIST, String(i), fresh(i));",
    "define": "Object.defineProperty(LIST, String(i), "
    "{ value: fresh(i), writable: true, enumerable: true, configurable: true });",
    "swap": "[LIST[0], LIST[1]] = [LIST[1], LIST[0]];",
    "given": "putLoose(LIST, i);",
    "given_this": "putThis.call(LIST, i);",
    "closure": "(() => { LIST[i] = fresh(i); })();",
}

# The stores that a name does not have: an interface says which members there are,
# and Smelt does not take `Object.assign` of a list to a typed list yet.
NOT_STORED = {
    ("indexed", "length"),
    *(
        (name, "assign")
        for name in ("unknown", "union", "optional", "bounded", "map_value")
    ),
}

# How a list that the function makes gets two names: it is read as `xs` and written
# as `ws`.
MADE = "[fresh(10), fresh(200), fresh(3)]"
OWN = {
    "read_second": f"const ws: Item[] = {MADE};\n  const xs = ws;",
    "written_second": f"const xs: Item[] = {MADE};\n  const ws = xs;",
    "both_second": f"const made: Item[] = {MADE};\n  const xs = made;\n  const ws = made;",
    "tuple": f"const ws: [Item, Item, Item] = {MADE};\n  const xs: Item[] = ws;",
    "assigned": f"const ws: Item[] = {MADE};\n  let xs: Item[] = [fresh(4)];\n  xs = ws;",
    "mapped": f"const ws = {MADE}.map((it) => it);\n  const xs = ws;",
}

# What is done to `ws`.
OWN_STORES = {
    "store": "ws[i] = fresh(i);",
    "push": "n += ws.push(fresh(i));",
    "swap": "[ws[0], ws[1]] = [ws[1], ws[0]];",
    "sort": "ws.sort((a, b) => b.name.length - a.name.length);",
    "given": "n += put(ws, i);",
    "closure": "(() => { ws[i] = fresh(i); })();",
    "beside": "out += both(xs[i], put(ws, i));",
    "seed": "n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;",
}

# What runs `putShared`: the statement before the element is read, and the one that
# runs it.
RUNS = {
    "next": ("const g = sharedSteps(i);", "n += Number(g.next().value);"),
    "spread": ("const g = sharedSteps(i);", "n += [...g].length;"),
    "array_from": ("const g = sharedSteps(i);", "n += Array.from(g).length;"),
    "taken": (
        "const g = [sharedSteps(i), sharedSteps(i)];",
        "const [a, b] = g.pop()!;\n    n += a + b;",
    ),
    "stepped": ("const g = sharedSteps(i);", "for (const one of g) n += one;"),
    "own_iterator": ("const g = new Walk(i);", "for (const one of g) n += one;"),
    "replaced_text": (
        "",
        'n += "a1".replace(/[0-9]/, (d) => d + putShared(i)).length;',
    ),
    "replaced_word": ("", 'n += "a1".replace("1", (d) => d + putShared(i)).length;'),
    "own_getter": ("const g = computed(i);", "n += g.at;"),
    "spread_getter": ("const g = computed(i);", "n += { ...g }.at;"),
    "assigned_getter": (
        "const g = computed(i);",
        "n += (Object.assign({}, g) as any).at;",
    ),
    "value_getter": ("const g = computed(i);", "n += Object.values(g).length;"),
    "entry_getter": ("const g = computed(i);", "n += Object.entries(g).length;"),
    "json_getter": ("const g = computed(i);", "n += JSON.stringify(g).length;"),
    "cloned_getter": ("const g = computed(i);", "n += structuredClone(g as any).at;"),
    "reflected_getter": (
        "const g = computed(i);",
        'n += Number(Reflect.get(g, "at"));',
    ),
    "json_replacer": (
        "",
        "n += JSON.stringify({ a: 1 }, (_, held) => { putShared(i); return held; }).length;",
    ),
    "key": ("const g: any = {};", "g[named(i)] = 1;\n    n += Object.keys(g).length;"),
    "emitted": (
        'const g = new EventEmitter();\n    g.on("go", () => { putShared(i); });',
        'g.emit("go");',
    ),
    "aborted": (
        (
            "const g = new AbortController();\n"
            '    g.signal.addEventListener("abort", () => { putShared(i); });'
        ),
        "g.abort();",
    ),
    "flat_map": ("", "n += [1, 2].flatMap(() => [putShared(i)]).length;"),
    "made": ("", "n += Array.from({ length: 2 }, () => putShared(i)).length;"),
    "map_each": ("", "new Map([[1, 2]]).forEach(() => { putShared(i); });"),
    "applied": ("", "n += putShared.apply(undefined, [i]);"),
    "reflect_applied": ("", "n += Number(Reflect.apply(putShared, undefined, [i]));"),
    "sorted_by_text": (
        "const g: any[] = [named(i), named(i)];",
        "n += g.sort().length;",
    ),
}

# Where that is. `W` is the write.
SHAPES = {
    "before": "out += show(item) + show(item);\n    n += W;",
    "after": "out += show(item);\n    n += W;\n    out += show(item);",
    "argument": "out += both(item, W);",
    "returned": "out += show(item);\n    if (item.name.length > 2) {\n      n += W;\n      return out + n;\n    }",
    "broken": "out += show(item);\n    if (item.name.length > 2) {\n      n += W;\n      break;\n    }",
    "caught": "try {\n      out += check(item);\n    } catch {\n      n += W;\n    }",
    "caught_after": "try {\n      out += check(item);\n    } catch {\n      n += W;\n      out += show(item);\n    }",
}

HEAD = """\
// Written by scripts/list_view_cases.py.

type Item = { name: string; tags: string[] };

function fresh(i: number): Item {
  return { name: "new" + i, tags: ["n" + i] };
}

function size(item: Item): number {
  return item.name.length + item.tags.length;
}

function show(item: Item): string {
  return item.name + ":" + item.tags.join("+") + " ";
}

function both(item: Item, n: number): string {
  return show(item) + n + " ";
}

function check(item: Item): string {
  if (item.name.length > 2) throw new Error(item.name);
  return show(item);
}

function put(list: Item[], i: number): number {
  list[i] = fresh(i);
  return list.length;
}

function putThrough(list: Item[], i: number): number {
  const again = [list];
  return put(again[0], i);
}

let shared: Item[] = [];

function putShared(i: number): number {
  return put(shared, i);
}

function* steps(list: Item[], i: number): Generator<number> {
  yield put(list, i);
  yield list.push(fresh(i));
}

function drain(numbers: Generator<number>): number {
  let sum = 0;
  for (const one of numbers) sum += one;
  return sum;
}

class Box {
  items: Item[];
  constructor(items: Item[]) {
    this.items = items;
  }
  put(i: number): number {
    return put(this.items, i);
  }
  get next(): number {
    return put(this.items, 0);
  }
  set at(i: number) {
    put(this.items, i);
  }
  toString(): string {
    return "box" + put(this.items, 0);
  }
  valueOf(): number {
    return put(this.items, 1);
  }
  toJSON(): number {
    return put(this.items, 0);
  }
}

function putBeside(list: Item[], item: Item): number {
  list[0] = fresh(0);
  list.push(item);
  return size(item);
}

class Rack {
  box: Box = new Box(start());
  rows: Item[][] = [start(), start()];
}

function writeList(rack: Rack, i: number): number {
  rack.box.items[i] = fresh(i);
  return rack.box.items.push(fresh(i));
}

function replaceList(rack: Rack): number {
  rack.box.items = [fresh(5), fresh(6), fresh(7)];
  return rack.box.items.length;
}

function replaceBox(rack: Rack): number {
  rack.box = new Box([fresh(5), fresh(6), fresh(7)]);
  return rack.box.items.length;
}

function writeRow(rack: Rack, i: number): number {
  rack.rows[0][i] = fresh(i);
  return rack.rows[0].push(fresh(i));
}

function replaceRow(rack: Rack): number {
  rack.rows[0] = [fresh(5), fresh(6), fresh(7)];
  return rack.rows.length;
}

function emptyRows(rack: Rack): number {
  rack.rows.splice(0, 1);
  return rack.rows.push(start());
}

class Crate {
  list: Item[];
  constructor(list: Item[]) {
    this.list = list;
  }
  put(i: number): number {
    return this.list.push(fresh(i));
  }
}

function boxOrCrate(list: Item[], i: number): Box | Crate {
  return i % 2 === 0 ? new Box(list) : new Crate(list);
}

interface Puts {
  put?: (i: number) => number;
}

function maybePuts(box: Box): Puts {
  return { put: (i: number): number => box.put(i) };
}

function start(): Item[] {
  return [
    { name: "a", tags: [] },
    { name: "bbb", tags: ["x"] },
    { name: "cc", tags: ["y", "z"] },
  ];
}
"""

# What the second file adds.
LOOSE_HEAD = """\
let loose: any = shared;

interface Like {
  length: number;
  [i: number]: Item;
}

function putLoose(b: any, i: number): void {
  b[i] = fresh(i);
}

function putThis(this: any, i: number): void {
  this[i] = fresh(i);
}

function* sharedSteps(i: number): Generator<number> {
  yield putShared(i);
  yield putShared(i);
}

class Walk {
  i: number;
  constructor(i: number) {
    this.i = i;
  }
  *[Symbol.iterator](): Generator<number> {
    yield putShared(this.i);
  }
}

function computed(i: number): { readonly at: number } {
  return {
    get at(): number {
      return putShared(i);
    },
  };
}

function named(i: number): any {
  return { toString: (): string => "k" + putShared(i) };
}
"""

TAIL = """
async function later(list: Item[], i: number): Promise<number> {
  await Promise.resolve();
  return put(list, i);
}

async function awaited(xs: Item[]): Promise<string> {
  let out = "";
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    out += await later(xs, i);
    out += show(item);
  }
  return out;
}

async function awaitedLast(xs: Item[]): Promise<string> {
  let out = "";
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    out += await later(xs, i);
  }
  return out;
}

function* yielded(xs: Item[]): Generator<string> {
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    yield show(item);
    yield show(item);
  }
}

function nested(rows: Item[][], i: number): string {
  let out = "";
  const row = rows[i];
  const item = row[i];
  out += show(item) + show(item) + row.length;
  row.push(fresh(i));
  out += row.length;
  rows.pop();
  return out + rows.length;
}

function either(xs: Item[], ys: Item[], first: boolean): string {
  let item = xs[0];
  if (first) item = ys[1];
  let out = show(item);
  xs.push(fresh(7));
  out += show(item) + xs.length;
  ys.push(fresh(8));
  return out + ys.length;
}

function chosen(xs: Item[], ys: Item[], first: boolean): string {
  const item = first ? xs[0] : ys[1];
  const out = show(item) + show(item);
  xs.push(fresh(7));
  return out + ys.push(fresh(8));
}

function chosenAndUsed(xs: Item[], ys: Item[], first: boolean): string {
  const item = first ? xs[0] : ys[ys.push(fresh(6)) - 1];
  xs.push(fresh(7));
  return show(item) + xs.length + ys.length;
}

function renamed(xs: Item[]): string {
  let list = xs;
  const item = list[0];
  let out = show(item);
  list = [fresh(1)];
  out += show(item) + list.length;
  list.push(fresh(2));
  return out + list.length;
}

function* values(xs: Item[]): Generator<string> {
  const walk = yielded(xs);
  let i = 0;
  for (const text of walk) {
    put(xs, i++);
    yield text;
  }
}

async function main(): Promise<void> {
  console.log("awaited", await awaited(start()));
  console.log("awaitedLast", await awaitedLast(start()));
  console.log("yielded", [...values(start())].join("|"));
  console.log("nested", nested([start(), start()], 1));
  console.log("either", either(start(), start(), true), either(start(), start(), false));
  const one = start();
  console.log("either, one list", either(one, one, true));
  console.log("chosen", chosen(start(), start(), true), chosen(one, one, false));
  console.log("chosenAndUsed", chosenAndUsed(one, one, true), chosenAndUsed(start(), start(), false));
  console.log("renamed", renamed(start()));
}

main();
"""


def function(writer: str, shape: str) -> str:
    """One case."""
    write = WRITERS[writer]
    body = SHAPES[shape].replace("W", write)
    own = (
        "  const own = (i: number): number => put(xs, i);\n"
        if writer == "closure"
        else ""
    )
    return f"""
function {writer}_{shape}(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {{
  let out = "";
  let n = 0;
{own}  for (let i = 0; i < xs.length && i < 3; i++) {{
    const item = xs[i];
    {body}
  }}
  return out + n;
}}

{{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = {writer}_{shape}(xs, xs, new Box(xs), put_it, put_it);
  console.log("{writer} {shape}", out, xs.map((it) => it.name).join());
}}
"""


# An element that is not used again when `STATEMENT` runs, and one that is.
AROUND = """\
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    BEFORE
    const first = xs[i];
    out += show(first) + show(first);
    STATEMENT
    const second = xs[i];
    out += show(second);
    STATEMENT
    out += show(second) + show(xs[i]);
  }
  return out + n;
"""


def around(before: str, statement: str) -> str:
    """The body of a case with `statement` in it twice."""
    body = (
        AROUND.replace("BEFORE", before)
        if before
        else AROUND.replace("    BEFORE\n", "")
    )
    return body.replace("STATEMENT", "{\n    " + statement + "\n    }")


def stored(name: str, store: str) -> str:
    """One store through one name."""
    parameter, argument, statement, called = NAMES[name]
    body = around("", statement.replace("STORE", STORES[store].replace("LIST", called)))
    bound = "<B extends Item[]>" if name == "bounded" else ""
    return f"""
function by_{name}_{store}{bound}(xs: Item[], {parameter}): string {{
{body}}}

{{
  const xs = start();
  loose = xs;
  console.log("by {name} {store}", by_{name}_{store}(xs, {argument}), xs.length);
}}
"""


def own(name: str, store: str) -> str:
    """One write through one of two names of a list that the function makes."""
    body = around("", OWN_STORES[store])
    return f"""
function own_{name}_{store}(): string {{
  {OWN[name]}
{body}}}

console.log("own {name} {store}", own_{name}_{store}());
"""


def run(name: str) -> str:
    """One operation that runs program code."""
    before, statement = RUNS[name]
    return f"""
function runs_{name}(xs: Item[]): string {{
{around(before, statement)}}}

{{
  shared = start();
  console.log("runs {name}", runs_{name}(shared), shared.length);
}}
"""


def reached(writer: str, shape: str) -> str:
    """One case of an element reached through objects."""
    write, element = REACHED[writer]
    body = SHAPES[shape].replace("W", write)
    return f"""
function {writer}_{shape}(rack: Rack): string {{
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {{
    const item = {element};
    {body}
  }}
  return out + n;
}}

{{
  const rack = new Rack();
  const out = {writer}_{shape}(rack);
  const left = rack.rows.map((row) => row.map((it) => it.name).join("+")).join();
  console.log("{writer} {shape}", out, rack.box.items.map((it) => it.name).join(), left);
}}
"""


def fixtures() -> dict[str, str]:
    """Each program, by the name of its file."""
    cases = [function(writer, shape) for writer in WRITERS for shape in SHAPES]
    cases += [reached(writer, shape) for writer in REACHED for shape in SHAPES]
    loose = [
        stored(name, store)
        for name in NAMES
        for store in STORES
        if (name, store) not in NOT_STORED
    ]
    loose += [run(name) for name in RUNS]
    loose += [own(name, store) for name in OWN for store in OWN_STORES]
    shared_head = HEAD[: HEAD.index("function* steps")].replace(
        "\n\n", '\nimport { EventEmitter } from "node:events";\n\n', 1
    )
    start = HEAD[HEAD.index("function start()") :]
    return {
        "lists_written_while_viewed": HEAD + "".join(cases) + TAIL,
        "lists_written_by_any_name": shared_head
        + LOOSE_HEAD
        + "\n"
        + start
        + "".join(loose),
    }


if __name__ == "__main__":
    for name, text in fixtures().items():
        path = FIXTURES / f"{name}.ts"
        if "--check" not in sys.argv:
            path.write_text(text)
        elif path.read_text() != text:
            sys.exit(f"{path} is not up to date")
