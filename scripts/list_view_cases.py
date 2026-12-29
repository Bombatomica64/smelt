#!/usr/bin/env python3
"""Writes the parity fixture `lists_written_while_viewed.ts`.

Each way to write a list (`WRITERS`: one for each source of `Ends` in
`crates/smelt-mir/src/list_borrow/list_writes.rs`) is put in each place where an
element of the list is in use or no longer is (`SHAPES`). A source that the compiler
leaves out stops the generated program with "already borrowed".

    python3 scripts/list_view_cases.py          # write it
    python3 scripts/list_view_cases.py --check  # fail if it is not up to date
"""

import sys
from pathlib import Path

FIXTURE = (
    Path(__file__).resolve().parent.parent
    / "crates/smelt-transpiler/tests/fixtures/node-parity/lists_written_while_viewed.ts"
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

# Where that is. `W` is the write.
SHAPES = {
    "before": "out += show(item) + show(item);\n    n += W;",
    "after": "out += show(item);\n    n += W;\n    out += show(item);",
    "argument": "out += both(item, W);",
    "returned": 'out += show(item);\n    if (item.name.length > 2) {\n      n += W;\n      return out + n;\n    }',
    "broken": 'out += show(item);\n    if (item.name.length > 2) {\n      n += W;\n      break;\n    }',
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
        "  const own = (i: number): number => put(xs, i);\n" if writer == "closure" else ""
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


def fixture() -> str:
    """The whole program."""
    cases = [function(writer, shape) for writer in WRITERS for shape in SHAPES]
    cases += [reached(writer, shape) for writer in REACHED for shape in SHAPES]
    return HEAD + "".join(cases) + TAIL


if __name__ == "__main__":
    text = fixture()
    if "--check" in sys.argv:
        sys.exit(0 if FIXTURE.read_text() == text else f"{FIXTURE} is not up to date")
    FIXTURE.write_text(text)
