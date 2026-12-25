// A `for...of` over a union of iterables reads the member it holds, so it sees what its body adds and removes.
{
  function walk(s: Set<number> | number[]): void {
    let n = 0;
    for (const x of s) {
      n += x;
      if (x < 4) {
        if (Array.isArray(s)) {
          s.push(x + 1);
        } else {
          s.add(x + 1);
        }
      }
    }
    console.log(n);
  }
  walk(new Set([1]));
  walk([1]);
  function del(s: Set<number> | number[]): void {
    const seen: number[] = [];
    for (const x of s) {
      seen.push(x);
      if (!Array.isArray(s)) {
        s.delete(x + 1);
      }
    }
    console.log(seen.join());
  }
  del(new Set([1, 2, 3]));
  del([1, 2, 3]);
}

{
  type Numbers = Set<number> | number[];
  function first(s: Numbers): number {
    for (const x of s) {
      if (x > 1) {
        return x;
      }
    }
    return -1;
  }
  console.log(first(new Set([1, 5, 6])), first([1, 7]), first([]));
  function stop(s: Numbers): number {
    let n = 0;
    for (const x of s) {
      if (x === 2) {
        continue;
      }
      if (x === 4) {
        break;
      }
      n += x;
    }
    return n;
  }
  console.log(stop(new Set([1, 2, 3, 4, 5])), stop([1, 2, 3, 4, 5]));
  function pairs(m: Map<string, number> | [string, number][]): string {
    const seen: string[] = [];
    for (const [key, value] of m) {
      seen.push(`${key}=${value}`);
      if (value < 3) {
        if (Array.isArray(m)) {
          m.push([key + "x", value + 1]);
        } else {
          m.set(key + "x", value + 1);
          m.delete("gone");
        }
      }
    }
    return seen.join();
  }
  console.log(
    pairs(
      new Map([
        ["a", 1],
        ["gone", 9],
      ]),
    ),
    pairs([
      ["a", 1],
      ["b", 5],
    ]),
  );
  function mixed(s: Set<number> | string[]): string {
    const out: string[] = [];
    for (const x of s) {
      if (typeof x === "number") {
        out.push(`n${x + 1}`);
        if (x < 3 && s instanceof Set) {
          s.add(x + 1);
        }
      } else {
        out.push(`s${x.toUpperCase()}`);
        if (x === "a" && Array.isArray(s)) {
          s.push("c");
        }
      }
    }
    return out.join();
  }
  console.log(mixed(new Set([1])), mixed(["a", "b"]));
  function text(s: Set<string> | string): string {
    let out = "";
    for (const x of s) {
      out += `[${x}]`;
    }
    return out;
  }
  console.log(text(new Set(["ab", "c"])), text("hi"));
  function generic<T>(s: Set<T> | T[], extra: T): number {
    let n = 0;
    for (const x of s) {
      n += 1;
      if (n === 1) {
        if (Array.isArray(s)) {
          s.push(extra);
        } else {
          s.add(extra);
        }
      }
      if (x === extra) {
        n += 10;
      }
    }
    return n;
  }
  console.log(generic(new Set(["a"]), "z"), generic([1, 2], 3));
  class Bag {
    items: Set<number> | number[];
    constructor(items: Set<number> | number[]) {
      this.items = items;
    }
    total(): number {
      let n = 0;
      for (const x of this.items) {
        n += x;
        if (n < 3) {
          this.items = [];
        }
      }
      return n;
    }
  }
  console.log(new Bag([1, 2, 3]).total(), new Bag(new Set([1, 2, 3])).total());
  function nested(m: Map<string, number[]> | Set<string>): number {
    let n = 0;
    for (const x of m) {
      if (typeof x === "string") {
        n += x.length;
      } else {
        x[1].push(1);
        n += x[1].length;
      }
    }
    return n;
  }
  const held = new Map([["k", [1, 2]]]);
  console.log(nested(held), held, nested(new Set(["abc"])));
  function lists(s: number[] | string[]): number {
    let n = 0;
    for (const x of s) {
      n += 1;
      if (typeof x === "string") {
        n += 10;
      }
    }
    return n;
  }
  console.log(lists([1, 2]), lists(["a"]));
}

{
  function shapes(s: Set<{ id: number }> | Map<string, { id: number }>): number {
    let n = 0;
    for (const x of s) {
      if (Array.isArray(x)) {
        n += x[1].id * 10;
        if (s instanceof Map) {
          s.delete("b");
        }
      } else {
        n += x.id;
      }
    }
    return n;
  }
  console.log(
    shapes(new Set([{ id: 1 }, { id: 2 }])),
    shapes(
      new Map([
        ["a", { id: 1 }],
        ["b", { id: 2 }],
        ["c", { id: 3 }],
      ]),
    ),
  );
  function maybe(s: Set<number> | number[] | undefined): number {
    let n = 0;
    for (const x of s ?? []) {
      n += x;
    }
    return n;
  }
  console.log(maybe(new Set([1])), maybe([2]), maybe(undefined));
  function labelled(s: Set<number> | number[]): number {
    let n = 0;
    outer: for (const x of s) {
      for (const y of s) {
        if (y > x) {
          continue outer;
        }
        if (y === 9) {
          break outer;
        }
        n += y;
      }
    }
    return n;
  }
  console.log(labelled(new Set([1, 2, 9])), labelled([3, 1]));
  function thrown(s: Set<number> | number[]): string {
    try {
      for (const x of s) {
        if (x === 2) {
          throw new Error("at two");
        }
      }
    } catch (e) {
      return (e as Error).message;
    }
    return "none";
  }
  console.log(thrown(new Set([1, 2])), thrown([1]));
}

{
  function mixed(s: ReadonlySet<number> | readonly number[]): number {
    let n = 0;
    for (const x of s) {
      n += x;
    }
    return n;
  }
  console.log(mixed(new Set([1, 2])), mixed([4]));
  async function later(s: Set<number> | number[]): Promise<number> {
    let n = 0;
    for (const x of s) {
      await null;
      n += x;
      if (x < 3) {
        if (Array.isArray(s)) {
          s.push(x + 1);
        } else {
          s.add(x + 1);
        }
      }
    }
    return n;
  }
  later(new Set([1])).then((n) => console.log(n));
  later([2]).then((n) => console.log(n));
  function* each(s: Set<number> | number[]): Generator<number, void, undefined> {
    for (const x of s) {
      yield x * 2;
    }
  }
  const set = new Set([1, 2]);
  const it = each(set);
  console.log(it.next().value);
  set.add(5);
  console.log([...it]);
}
