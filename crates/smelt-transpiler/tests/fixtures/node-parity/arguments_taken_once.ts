// An untyped call brings its arguments in one list. What reads the list again, or
// reads past its end, sees what JavaScript binds.

type Row = { name: string; tags: string[] };

function call(f: unknown, ...given: unknown[]): string {
  try {
    return JSON.stringify((f as (...all: unknown[]) => unknown)(...given)) ?? "undefined";
  } catch (error) {
    return `threw ${(error as Error).message}`;
  }
}

const row: Row = { name: "a", tags: ["x"] };

// A rest parameter after two others, which are given or not.
function rest(first: unknown, second: unknown, ...more: unknown[]): unknown {
  return [first === undefined, second === undefined, more.length, more, first];
}
console.log(call(rest), call(rest, row), call(rest, row, row, row, 1, "z"));

// `arguments` holds what the parameters hold too.
function counted(first: unknown, second?: unknown): unknown {
  return [arguments.length, arguments[0] === first, arguments[1] === second, arguments[2] ?? null];
}
console.log(call(counted), call(counted, row), call(counted, row, undefined), call(counted, 1, 2, row));

// Typed parameters, a default and one left out.
const typed = (r: Row, times = 2, label?: string): string => `${r.name.repeat(times)}:${label ?? "-"}:${r.tags.length}`;
console.log(call(typed, row), call(typed, row, 3), call(typed, row, undefined, "l"));

// One function called again, also after it threw, with the same objects.
let calls = 0;
const twice = (r: Row, fail: boolean): number => {
  calls++;
  r.tags.push(`t${calls}`);
  if (fail) throw new Error(`call ${calls} of ${r.tags.length}`);
  return r.tags.length;
};
const kept: unknown = twice;
console.log(call(kept, row, false), call(kept, row, true), call(kept, row, false), row.tags.join());

// The caller still holds the list it spread.
const list: unknown[] = [row, "s", 3];
console.log(call(rest, ...list), call(counted, ...list), list.length, list[0] === row, list[1]);

// Methods and constructors reached without a type.
class Shelf {
  rows: Row[];
  label: string;
  constructor(first: Row, label: string = "none") {
    this.rows = [first];
    this.label = label;
  }
  add(r: Row, ...others: Row[]): number {
    this.rows.push(r, ...others);
    return this.rows.length;
  }
  each(visit: (r: Row, index: number) => string, from?: number): string[] {
    return this.rows.slice(from ?? 0).map((r, index) => visit(r, index));
  }
  static of(r: Row, label?: string): Shelf {
    return new Shelf(r, label);
  }
}
const shelf = new Shelf(row);
const loose: any = JSON.parse("1") === 1 ? shelf : null;
console.log(loose.add(row), loose.add(row, row, row), shelf.rows.length);
console.log(JSON.stringify(loose.each((r: Row, index: number) => `${r.name}${index}`)), JSON.stringify(loose.each((r: Row) => r.name, 3)));
const bound: unknown = shelf.add.bind(shelf);
console.log(call(bound, row), call(bound, row, row), shelf.rows.every((r) => r === row));
const make: unknown = Shelf.of;
console.log((((make as (...all: unknown[]) => unknown)(row)) as Shelf).label, (((make as (...all: unknown[]) => unknown)(row, "top")) as Shelf).label);

// A function kept in a record that is read without its type.
interface Hooks { before: (r: Row, step: number) => string; after?: (...all: string[]) => number }
const hooks: Hooks = { before: (r, step) => `${r.name}${step}`, after: (...all) => all.length };
const untyped = hooks as unknown as Record<string, unknown>;
console.log(call(untyped["before"], row, 4), call(untyped["after"], "p", "q", "r"), call(untyped["after"]));
