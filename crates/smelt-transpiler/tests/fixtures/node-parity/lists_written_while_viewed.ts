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

function start(): Item[] {
  return [
    { name: "a", tags: [] },
    { name: "bbb", tags: ["x"] },
    { name: "cc", tags: ["y", "z"] },
  ];
}

function store_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += size((xs[i] = fresh(i)));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = store_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("store before", out, xs.map((it) => it.name).join());
}

function store_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += size((xs[i] = fresh(i)));
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = store_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("store after", out, xs.map((it) => it.name).join());
}

function store_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, size((xs[i] = fresh(i))));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = store_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("store argument", out, xs.map((it) => it.name).join());
}

function store_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += size((xs[i] = fresh(i)));
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = store_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("store returned", out, xs.map((it) => it.name).join());
}

function store_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += size((xs[i] = fresh(i)));
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = store_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("store broken", out, xs.map((it) => it.name).join());
}

function store_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += size((xs[i] = fresh(i)));
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = store_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("store caught", out, xs.map((it) => it.name).join());
}

function store_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += size((xs[i] = fresh(i)));
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = store_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("store caught_after", out, xs.map((it) => it.name).join());
}

function push_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += xs.push(fresh(i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = push_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("push before", out, xs.map((it) => it.name).join());
}

function push_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += xs.push(fresh(i));
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = push_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("push after", out, xs.map((it) => it.name).join());
}

function push_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, xs.push(fresh(i)));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = push_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("push argument", out, xs.map((it) => it.name).join());
}

function push_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += xs.push(fresh(i));
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = push_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("push returned", out, xs.map((it) => it.name).join());
}

function push_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += xs.push(fresh(i));
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = push_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("push broken", out, xs.map((it) => it.name).join());
}

function push_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += xs.push(fresh(i));
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = push_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("push caught", out, xs.map((it) => it.name).join());
}

function push_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += xs.push(fresh(i));
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = push_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("push caught_after", out, xs.map((it) => it.name).join());
}

function splice_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += xs.splice(0, 1, fresh(i)).length;
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = splice_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("splice before", out, xs.map((it) => it.name).join());
}

function splice_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += xs.splice(0, 1, fresh(i)).length;
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = splice_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("splice after", out, xs.map((it) => it.name).join());
}

function splice_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, xs.splice(0, 1, fresh(i)).length);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = splice_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("splice argument", out, xs.map((it) => it.name).join());
}

function splice_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += xs.splice(0, 1, fresh(i)).length;
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = splice_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("splice returned", out, xs.map((it) => it.name).join());
}

function splice_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += xs.splice(0, 1, fresh(i)).length;
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = splice_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("splice broken", out, xs.map((it) => it.name).join());
}

function splice_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += xs.splice(0, 1, fresh(i)).length;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = splice_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("splice caught", out, xs.map((it) => it.name).join());
}

function splice_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += xs.splice(0, 1, fresh(i)).length;
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = splice_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("splice caught_after", out, xs.map((it) => it.name).join());
}

function sort_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += xs.sort((a, b) => b.name.length - a.name.length).length;
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = sort_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("sort before", out, xs.map((it) => it.name).join());
}

function sort_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += xs.sort((a, b) => b.name.length - a.name.length).length;
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = sort_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("sort after", out, xs.map((it) => it.name).join());
}

function sort_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, xs.sort((a, b) => b.name.length - a.name.length).length);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = sort_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("sort argument", out, xs.map((it) => it.name).join());
}

function sort_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += xs.sort((a, b) => b.name.length - a.name.length).length;
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = sort_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("sort returned", out, xs.map((it) => it.name).join());
}

function sort_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += xs.sort((a, b) => b.name.length - a.name.length).length;
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = sort_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("sort broken", out, xs.map((it) => it.name).join());
}

function sort_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += xs.sort((a, b) => b.name.length - a.name.length).length;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = sort_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("sort caught", out, xs.map((it) => it.name).join());
}

function sort_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += xs.sort((a, b) => b.name.length - a.name.length).length;
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = sort_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("sort caught_after", out, xs.map((it) => it.name).join());
}

function alias_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += ys.push(fresh(i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = alias_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("alias before", out, xs.map((it) => it.name).join());
}

function alias_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += ys.push(fresh(i));
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = alias_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("alias after", out, xs.map((it) => it.name).join());
}

function alias_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, ys.push(fresh(i)));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = alias_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("alias argument", out, xs.map((it) => it.name).join());
}

function alias_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += ys.push(fresh(i));
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = alias_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("alias returned", out, xs.map((it) => it.name).join());
}

function alias_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += ys.push(fresh(i));
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = alias_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("alias broken", out, xs.map((it) => it.name).join());
}

function alias_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += ys.push(fresh(i));
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = alias_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("alias caught", out, xs.map((it) => it.name).join());
}

function alias_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += ys.push(fresh(i));
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = alias_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("alias caught_after", out, xs.map((it) => it.name).join());
}

function called_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += put(xs, i);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = called_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("called before", out, xs.map((it) => it.name).join());
}

function called_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += put(xs, i);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = called_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("called after", out, xs.map((it) => it.name).join());
}

function called_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, put(xs, i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = called_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("called argument", out, xs.map((it) => it.name).join());
}

function called_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += put(xs, i);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = called_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("called returned", out, xs.map((it) => it.name).join());
}

function called_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += put(xs, i);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = called_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("called broken", out, xs.map((it) => it.name).join());
}

function called_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += put(xs, i);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = called_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("called caught", out, xs.map((it) => it.name).join());
}

function called_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += put(xs, i);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = called_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("called caught_after", out, xs.map((it) => it.name).join());
}

function through_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += putThrough(xs, i);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = through_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("through before", out, xs.map((it) => it.name).join());
}

function through_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += putThrough(xs, i);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = through_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("through after", out, xs.map((it) => it.name).join());
}

function through_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, putThrough(xs, i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = through_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("through argument", out, xs.map((it) => it.name).join());
}

function through_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += putThrough(xs, i);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = through_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("through returned", out, xs.map((it) => it.name).join());
}

function through_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += putThrough(xs, i);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = through_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("through broken", out, xs.map((it) => it.name).join());
}

function through_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += putThrough(xs, i);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = through_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("through caught", out, xs.map((it) => it.name).join());
}

function through_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += putThrough(xs, i);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = through_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("through caught_after", out, xs.map((it) => it.name).join());
}

function shared_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += putShared(i);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = shared_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("shared before", out, xs.map((it) => it.name).join());
}

function shared_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += putShared(i);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = shared_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("shared after", out, xs.map((it) => it.name).join());
}

function shared_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, putShared(i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = shared_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("shared argument", out, xs.map((it) => it.name).join());
}

function shared_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += putShared(i);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = shared_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("shared returned", out, xs.map((it) => it.name).join());
}

function shared_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += putShared(i);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = shared_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("shared broken", out, xs.map((it) => it.name).join());
}

function shared_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += putShared(i);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = shared_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("shared caught", out, xs.map((it) => it.name).join());
}

function shared_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += putShared(i);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = shared_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("shared caught_after", out, xs.map((it) => it.name).join());
}

function closure_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  const own = (i: number): number => put(xs, i);
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += own(i);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = closure_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("closure before", out, xs.map((it) => it.name).join());
}

function closure_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  const own = (i: number): number => put(xs, i);
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += own(i);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = closure_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("closure after", out, xs.map((it) => it.name).join());
}

function closure_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  const own = (i: number): number => put(xs, i);
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, own(i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = closure_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("closure argument", out, xs.map((it) => it.name).join());
}

function closure_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  const own = (i: number): number => put(xs, i);
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += own(i);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = closure_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("closure returned", out, xs.map((it) => it.name).join());
}

function closure_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  const own = (i: number): number => put(xs, i);
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += own(i);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = closure_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("closure broken", out, xs.map((it) => it.name).join());
}

function closure_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  const own = (i: number): number => put(xs, i);
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += own(i);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = closure_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("closure caught", out, xs.map((it) => it.name).join());
}

function closure_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  const own = (i: number): number => put(xs, i);
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += own(i);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = closure_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("closure caught_after", out, xs.map((it) => it.name).join());
}

function callback_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += given(i);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = callback_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("callback before", out, xs.map((it) => it.name).join());
}

function callback_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += given(i);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = callback_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("callback after", out, xs.map((it) => it.name).join());
}

function callback_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, given(i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = callback_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("callback argument", out, xs.map((it) => it.name).join());
}

function callback_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += given(i);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = callback_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("callback returned", out, xs.map((it) => it.name).join());
}

function callback_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += given(i);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = callback_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("callback broken", out, xs.map((it) => it.name).join());
}

function callback_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += given(i);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = callback_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("callback caught", out, xs.map((it) => it.name).join());
}

function callback_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += given(i);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = callback_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("callback caught_after", out, xs.map((it) => it.name).join());
}

function untyped_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += Number(loose(i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = untyped_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("untyped before", out, xs.map((it) => it.name).join());
}

function untyped_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += Number(loose(i));
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = untyped_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("untyped after", out, xs.map((it) => it.name).join());
}

function untyped_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, Number(loose(i)));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = untyped_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("untyped argument", out, xs.map((it) => it.name).join());
}

function untyped_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += Number(loose(i));
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = untyped_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("untyped returned", out, xs.map((it) => it.name).join());
}

function untyped_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += Number(loose(i));
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = untyped_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("untyped broken", out, xs.map((it) => it.name).join());
}

function untyped_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += Number(loose(i));
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = untyped_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("untyped caught", out, xs.map((it) => it.name).join());
}

function untyped_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += Number(loose(i));
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = untyped_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("untyped caught_after", out, xs.map((it) => it.name).join());
}

function method_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += box.put(i);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = method_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("method before", out, xs.map((it) => it.name).join());
}

function method_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += box.put(i);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = method_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("method after", out, xs.map((it) => it.name).join());
}

function method_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, box.put(i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = method_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("method argument", out, xs.map((it) => it.name).join());
}

function method_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += box.put(i);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = method_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("method returned", out, xs.map((it) => it.name).join());
}

function method_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += box.put(i);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = method_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("method broken", out, xs.map((it) => it.name).join());
}

function method_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += box.put(i);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = method_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("method caught", out, xs.map((it) => it.name).join());
}

function method_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += box.put(i);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = method_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("method caught_after", out, xs.map((it) => it.name).join());
}

function getter_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += box.next;
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = getter_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("getter before", out, xs.map((it) => it.name).join());
}

function getter_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += box.next;
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = getter_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("getter after", out, xs.map((it) => it.name).join());
}

function getter_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, box.next);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = getter_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("getter argument", out, xs.map((it) => it.name).join());
}

function getter_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += box.next;
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = getter_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("getter returned", out, xs.map((it) => it.name).join());
}

function getter_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += box.next;
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = getter_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("getter broken", out, xs.map((it) => it.name).join());
}

function getter_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += box.next;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = getter_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("getter caught", out, xs.map((it) => it.name).join());
}

function getter_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += box.next;
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = getter_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("getter caught_after", out, xs.map((it) => it.name).join());
}

function setter_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += (box.at = i);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = setter_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("setter before", out, xs.map((it) => it.name).join());
}

function setter_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += (box.at = i);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = setter_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("setter after", out, xs.map((it) => it.name).join());
}

function setter_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, (box.at = i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = setter_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("setter argument", out, xs.map((it) => it.name).join());
}

function setter_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += (box.at = i);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = setter_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("setter returned", out, xs.map((it) => it.name).join());
}

function setter_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += (box.at = i);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = setter_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("setter broken", out, xs.map((it) => it.name).join());
}

function setter_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += (box.at = i);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = setter_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("setter caught", out, xs.map((it) => it.name).join());
}

function setter_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += (box.at = i);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = setter_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("setter caught_after", out, xs.map((it) => it.name).join());
}

function to_string_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += `${box}`.length;
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_string_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_string before", out, xs.map((it) => it.name).join());
}

function to_string_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += `${box}`.length;
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_string_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_string after", out, xs.map((it) => it.name).join());
}

function to_string_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, `${box}`.length);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_string_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_string argument", out, xs.map((it) => it.name).join());
}

function to_string_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += `${box}`.length;
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_string_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_string returned", out, xs.map((it) => it.name).join());
}

function to_string_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += `${box}`.length;
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_string_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_string broken", out, xs.map((it) => it.name).join());
}

function to_string_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += `${box}`.length;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_string_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_string caught", out, xs.map((it) => it.name).join());
}

function to_string_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += `${box}`.length;
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_string_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_string caught_after", out, xs.map((it) => it.name).join());
}

function value_of_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += Number(box);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = value_of_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("value_of before", out, xs.map((it) => it.name).join());
}

function value_of_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += Number(box);
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = value_of_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("value_of after", out, xs.map((it) => it.name).join());
}

function value_of_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, Number(box));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = value_of_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("value_of argument", out, xs.map((it) => it.name).join());
}

function value_of_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += Number(box);
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = value_of_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("value_of returned", out, xs.map((it) => it.name).join());
}

function value_of_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += Number(box);
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = value_of_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("value_of broken", out, xs.map((it) => it.name).join());
}

function value_of_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += Number(box);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = value_of_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("value_of caught", out, xs.map((it) => it.name).join());
}

function value_of_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += Number(box);
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = value_of_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("value_of caught_after", out, xs.map((it) => it.name).join());
}

function to_json_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += JSON.stringify(box).length;
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_json_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_json before", out, xs.map((it) => it.name).join());
}

function to_json_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += JSON.stringify(box).length;
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_json_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_json after", out, xs.map((it) => it.name).join());
}

function to_json_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, JSON.stringify(box).length);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_json_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_json argument", out, xs.map((it) => it.name).join());
}

function to_json_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += JSON.stringify(box).length;
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_json_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_json returned", out, xs.map((it) => it.name).join());
}

function to_json_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += JSON.stringify(box).length;
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_json_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_json broken", out, xs.map((it) => it.name).join());
}

function to_json_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += JSON.stringify(box).length;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_json_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_json caught", out, xs.map((it) => it.name).join());
}

function to_json_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += JSON.stringify(box).length;
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = to_json_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("to_json caught_after", out, xs.map((it) => it.name).join());
}

function comparator_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += [2, 1].sort((a, b) => a - b + 0 * given(i)).length;
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = comparator_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("comparator before", out, xs.map((it) => it.name).join());
}

function comparator_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += [2, 1].sort((a, b) => a - b + 0 * given(i)).length;
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = comparator_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("comparator after", out, xs.map((it) => it.name).join());
}

function comparator_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, [2, 1].sort((a, b) => a - b + 0 * given(i)).length);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = comparator_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("comparator argument", out, xs.map((it) => it.name).join());
}

function comparator_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += [2, 1].sort((a, b) => a - b + 0 * given(i)).length;
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = comparator_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("comparator returned", out, xs.map((it) => it.name).join());
}

function comparator_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += [2, 1].sort((a, b) => a - b + 0 * given(i)).length;
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = comparator_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("comparator broken", out, xs.map((it) => it.name).join());
}

function comparator_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += [2, 1].sort((a, b) => a - b + 0 * given(i)).length;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = comparator_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("comparator caught", out, xs.map((it) => it.name).join());
}

function comparator_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += [2, 1].sort((a, b) => a - b + 0 * given(i)).length;
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = comparator_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("comparator caught_after", out, xs.map((it) => it.name).join());
}

function walk_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += [1].map((one) => one + put(xs, i)).length;
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = walk_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("walk before", out, xs.map((it) => it.name).join());
}

function walk_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += [1].map((one) => one + put(xs, i)).length;
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = walk_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("walk after", out, xs.map((it) => it.name).join());
}

function walk_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, [1].map((one) => one + put(xs, i)).length);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = walk_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("walk argument", out, xs.map((it) => it.name).join());
}

function walk_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += [1].map((one) => one + put(xs, i)).length;
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = walk_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("walk returned", out, xs.map((it) => it.name).join());
}

function walk_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += [1].map((one) => one + put(xs, i)).length;
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = walk_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("walk broken", out, xs.map((it) => it.name).join());
}

function walk_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += [1].map((one) => one + put(xs, i)).length;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = walk_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("walk caught", out, xs.map((it) => it.name).join());
}

function walk_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += [1].map((one) => one + put(xs, i)).length;
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = walk_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("walk caught_after", out, xs.map((it) => it.name).join());
}

function iterator_before(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item) + show(item);
    n += drain(steps(xs, i));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = iterator_before(xs, xs, new Box(xs), put_it, put_it);
  console.log("iterator before", out, xs.map((it) => it.name).join());
}

function iterator_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    n += drain(steps(xs, i));
    out += show(item);
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = iterator_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("iterator after", out, xs.map((it) => it.name).join());
}

function iterator_argument(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += both(item, drain(steps(xs, i)));
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = iterator_argument(xs, xs, new Box(xs), put_it, put_it);
  console.log("iterator argument", out, xs.map((it) => it.name).join());
}

function iterator_returned(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += drain(steps(xs, i));
      return out + n;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = iterator_returned(xs, xs, new Box(xs), put_it, put_it);
  console.log("iterator returned", out, xs.map((it) => it.name).join());
}

function iterator_broken(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    out += show(item);
    if (item.name.length > 2) {
      n += drain(steps(xs, i));
      break;
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = iterator_broken(xs, xs, new Box(xs), put_it, put_it);
  console.log("iterator broken", out, xs.map((it) => it.name).join());
}

function iterator_caught(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += drain(steps(xs, i));
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = iterator_caught(xs, xs, new Box(xs), put_it, put_it);
  console.log("iterator caught", out, xs.map((it) => it.name).join());
}

function iterator_caught_after(xs: Item[], ys: Item[], box: Box, given: (i: number) => number, loose: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < xs.length && i < 3; i++) {
    const item = xs[i];
    try {
      out += check(item);
    } catch {
      n += drain(steps(xs, i));
      out += show(item);
    }
  }
  return out + n;
}

{
  const xs = start();
  shared = xs;
  const put_it = (i: number): number => put(xs, i);
  const out = iterator_caught_after(xs, xs, new Box(xs), put_it, put_it);
  console.log("iterator caught_after", out, xs.map((it) => it.name).join());
}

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
  console.log("renamed", renamed(start()));
}

main();
