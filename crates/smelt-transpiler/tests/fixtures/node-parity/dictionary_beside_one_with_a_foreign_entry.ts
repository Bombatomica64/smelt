// A record seen as a dictionary, and printed without its type, holds what its type says:
// nothing writes another type into it. Each other dictionary of this program has a value of
// another type: written without a type, in an object that never had one, hidden by a narrow
// name of its record, declared by a record that is cast, and written into a record.

type Names = { first: string; last: string };

function join(names: Record<string, string>): string {
  return Object.keys(names)
    .map((key) => `${key}=${names[key]}`)
    .join("&");
}

const names: Names = { first: "Ada", last: "Lovelace" };
console.log(join(names), JSON.stringify(names));

function written(sizes: Record<string, number>, key: string): string {
  return `${key}=${sizes[key]}`;
}

function store(target: any, key: string): void {
  target[key] = "wide";
}

const sizes: Record<string, number> = { width: 1 };
store(sizes, "height");
console.log(written(sizes, "width"), written(sizes, "height"));

function untyped(flags: Record<string, boolean>, key: string): string {
  return `${key}=${flags[key]}`;
}

const parsed: any = JSON.parse('{"on":true,"off":"no"}');
console.log(untyped(parsed, "on"), untyped(parsed, "off"));

function hidden(big: Record<string, bigint>, key: string): string {
  return `${key}=${big[key]}`;
}

type One = { one: bigint };
type Two = { one: bigint; two: string };

function asOne(value: Two): One {
  return value;
}

const narrow = asOne({ one: 1n, two: "b" });
console.log(hidden(narrow, "one"), hidden(narrow, "two"));

function cast(lists: Record<string, string[]>, key: string): string {
  return `${key}=${lists[key]}`;
}

const mixed = { list: ["a", "b"], size: 5 };
const lists = mixed as unknown as Record<string, string[]>;
console.log(cast(lists, "list"), cast(lists, "size"));

type Spot = { at: number | null };

function added(spot: Record<string, number | null>, key: string): string {
  return `${key}=${spot[key]}`;
}

const spot: Spot = { at: 1 };
(spot as any).label = "s";
console.log(added(spot, "at"), added(spot, "label"));

// A new object without a type, which has no other name, has nothing in it yet.
const empty = () => Object.create(null);

class Branch {
  below: Record<string, Branch> = empty();

  leads(key: string): boolean {
    return !!this.below[key];
  }
}

const root = new Branch();
root.below["a"] = new Branch();
console.log(root.leads("a"), root.leads("b"));

// This one is written by its other name after that.
class Leaf {
  kept: Record<string, number[]>;

  constructor(kept: Record<string, number[]>) {
    this.kept = kept;
  }

  shows(key: string): string {
    return `${key}=${this.kept[key]}`;
  }
}

const shared = empty();
const leaf = new Leaf(shared);
shared.late = "text";
console.log(leaf.shows("late"), leaf.shows("none"));

// Written by typed code, through two records of which each is seen as another dictionary.
type Narrow = { a: boolean | null };
type Wide = { a: boolean | null };

function through(own: Record<string, boolean | null>, key: string): string {
  return `${key}=${own[key]}`;
}

const first: Narrow = { a: null };
const second: Wide = first;
const more: Record<string, boolean | string | null> = second;
more["z"] = "t";
const marks: Record<string, boolean | null> = first;
console.log(through(marks, "a"), through(marks, "z"));

// Made as one dictionary, and cast to another. Its type is no other's here: a type is asked
// about once for all its objects.
function other(own: Record<string, bigint | null>, key: string): string {
  return `${key}=${own[key]}`;
}

const texts: Record<string, string | boolean> = { q: "u" };
const made: unknown = texts;
console.log(other(made as Record<string, bigint | null>, "q"));
