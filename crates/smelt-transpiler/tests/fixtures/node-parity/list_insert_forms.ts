// Lists written through `unshift` and `splice` with every argument and receiver
// form `push` takes: a cast list, spreads of any iterable, a wider element type.
function show(label: string, xs: unknown[]): void {
  console.log(label, xs.length, xs.map((x) => String(x)).join("|"));
}

// Through a cast: the elements reach the typed list.
function castUnshift(): void {
  const nums: number[] = [1, 2, 3];
  const length = (nums as unknown[]).unshift(9);
  const two = (nums as unknown[]).unshift(7, 8);
  console.log(length, two, nums.join(), nums[0] + 1);
}

function castUnshiftSpread(): void {
  const nums: number[] = [1, 2];
  const more: number[] = [5, 6];
  (nums as unknown[]).unshift(...more);
  (nums as unknown[]).unshift(0, ...more, 4);
  (nums as unknown[]).unshift(...nums);
  console.log(nums.length, nums.join());
}

function unshiftSpread(): void {
  const nums: number[] = [1, 2];
  const n = nums.unshift(...[3, 4], 5, ...nums);
  const none = nums.unshift(...[]);
  const zero = nums.unshift();
  console.log(n, none, zero, nums.join());
  const letters: string[] = ["z"];
  letters.unshift(..."ab");
  letters.unshift(...new Set(["s", "s", "t"]));
  console.log(letters.join());
}

function spliceWider(values: unknown[]): void {
  const nums: number[] = [1, 2, 3];
  const words: string[] = ["a", "b"];
  const removed = values.splice(1, 1, ...nums);
  values.splice(0, 0, ...words, 42, ...nums);
  show("splice", values);
  show("removed", removed);
  values.splice(1, 2, 8);
  values.splice(0, 1, 7, "x", true);
  values.unshift(5);
  values.unshift(6, "y");
  values.unshift(...nums, ...words);
  show("plain", values);
  show("toSpliced", values.toSpliced(0, 9, 3, ...nums));
}

function castSplice(): void {
  const nums: number[] = [1, 2, 3];
  (nums as unknown[]).splice(1, 1, 20, 30);
  const other: number[] = [4, 5];
  (nums as unknown[]).splice(0, 0, ...other);
  (nums as unknown[]).splice(0, 1, ...nums);
  console.log(nums.length, nums.join(), nums[0] + nums[1]);
}

// The inserted list is the caller's list.
function insertedLists(): void {
  const inner: number[] = [1];
  const rows: unknown[] = [];
  rows.splice(0, 0, inner);
  rows.unshift(inner);
  (rows[0] as number[]).push(2);
  (rows[1] as number[]).push(3);
  console.log(inner.join(), rows[0] === rows[1]);
}

class Shelf {
  items: string[] = ["a"];
  add(...names: string[]): number {
    return this.items.unshift(...names);
  }
  first(name: string): number {
    return this.items.unshift(name);
  }
}

function receivers(): void {
  const shelf = new Shelf();
  console.log(shelf.add("x", "y"), shelf.first("w"), shelf.items.join());
  const grid: number[][] = [[1], [2]];
  grid[1].unshift(0, 9);
  console.log(grid.map((row) => row.join("-")).join());
  const box: { list: number[] } = { list: [3] };
  box.list.unshift(1, ...[2]);
  console.log(box.list.join());
  const shared: number[] = [1];
  const same = (): number[] => shared;
  console.log(same().unshift(0, ...[5]), shared.join());
}

function wider(): void {
  const mixed: (number | string)[] = ["m"];
  const nums: number[] = [1, 2];
  mixed.unshift(...nums);
  mixed.splice(1, 0, ...nums, "k");
  console.log(mixed.join());
}

class Range {
  end: number;
  constructor(end: number) {
    this.end = end;
  }
  *[Symbol.iterator](): Generator<number> {
    for (let i = 0; i < this.end; i++) yield i;
  }
}

function* evens(): Generator<number> {
  yield 2;
  yield 4;
}

// Every method takes a spread of any iterable.
function iterables(): void {
  const nums: number[] = [];
  nums.push(...new Set([1, 1, 3]));
  nums.unshift(...evens());
  nums.splice(1, 0, ...new Uint8Array([7, 8]), ...new Range(2));
  nums.push(...new Range(1), ...evens());
  console.log(nums.join());
  const pairs: [string, number][] = [];
  pairs.unshift(...new Map([["a", 1]]));
  pairs.push(...new Map([["b", 2]]));
  console.log(pairs.map(([key, value]) => key + value).join());
  const any: unknown[] = [];
  any.push(..."hi");
  any.unshift(...new Set([5]), ...evens());
  any.splice(1, 0, ...new Map([["k", 1]]).keys());
  show("any", any);
}

iterables();
castUnshift();
castUnshiftSpread();
unshiftSpread();
spliceWider(["p", 0, null]);
castSplice();
insertedLists();
receivers();
wider();
