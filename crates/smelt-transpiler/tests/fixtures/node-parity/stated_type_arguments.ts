// What the checker gives each type parameter at a call, whatever today's
// lowering enters it at: explicit, inferred, a default, an overload's, `any`,
// a constructor's and a generic function's used as a value.

function same<T>(value: T): T {
  return value;
}

function either<T>(first: T, others: T[]): T {
  return others.length > 0 ? others[0] : first;
}

function tagged<T, Tag = string>(value: T, tag?: Tag): T {
  return tag === undefined ? value : value;
}

function sized<T>(items: T[]): number;
function sized(text: string): number;
function sized<T>(value: T[] | string): number {
  return value.length;
}

function twice<T>(value: T, step: (value: T) => T): T {
  return step(step(value));
}

class Box<T> {
  held: T;

  constructor(held: T) {
    this.held = held;
  }

  paired<U>(other: U): [T, U] {
    return [this.held, other];
  }
}

function loose(value: any): string {
  return String(same(value));
}

const mixed: (number | string)[] = ["b", 2];
console.log(same("a"), same<number>(1));
console.log(either<number | string>(1, mixed), either<number | string>(1, []));
// No value has the second type.
console.log(tagged<number, boolean | { unheld: number; label: string }>(4));
console.log(tagged(3), sized([1, 2, 3]), sized("four"));
console.log(twice(2, same), twice("c", same<string>), loose(5));
console.log(new Box(2.5).held, new Box("k").paired(true).join(","));
