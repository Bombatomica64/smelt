// Written by scripts/list_view_cases.py.
import { EventEmitter } from "node:events";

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

function start(): Item[] {
  return [
    { name: "a", tags: [] },
    { name: "bbb", tags: ["x"] },
    { name: "cc", tags: ["y", "z"] },
  ];
}

function by_any_store(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any store", by_any_store(xs, xs), xs.length);
}

function by_any_length(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    b.length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any length", by_any_length(xs, xs), xs.length);
}

function by_any_assign(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign(b, [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign(b, [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any assign", by_any_assign(xs, xs), xs.length);
}

function by_any_reflect(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any reflect", by_any_reflect(xs, xs), xs.length);
}

function by_any_define(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any define", by_any_define(xs, xs), xs.length);
}

function by_any_swap(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b[0], b[1]] = [b[1], b[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b[0], b[1]] = [b[1], b[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any swap", by_any_swap(xs, xs), xs.length);
}

function by_any_given(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any given", by_any_given(xs, xs), xs.length);
}

function by_any_given_this(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any given_this", by_any_given_this(xs, xs), xs.length);
}

function by_any_closure(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any closure", by_any_closure(xs, xs), xs.length);
}

function by_unknown_store(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { b[i] = fresh(i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { b[i] = fresh(i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown store", by_unknown_store(xs, xs), xs.length);
}

function by_unknown_length(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { b.length = 3; }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { b.length = 3; }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown length", by_unknown_length(xs, xs), xs.length);
}

function by_unknown_reflect(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { Reflect.set(b, String(i), fresh(i)); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { Reflect.set(b, String(i), fresh(i)); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown reflect", by_unknown_reflect(xs, xs), xs.length);
}

function by_unknown_define(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true }); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true }); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown define", by_unknown_define(xs, xs), xs.length);
}

function by_unknown_swap(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { [b[0], b[1]] = [b[1], b[0]]; }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { [b[0], b[1]] = [b[1], b[0]]; }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown swap", by_unknown_swap(xs, xs), xs.length);
}

function by_unknown_given(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { putLoose(b, i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { putLoose(b, i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown given", by_unknown_given(xs, xs), xs.length);
}

function by_unknown_given_this(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { putThis.call(b, i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { putThis.call(b, i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown given_this", by_unknown_given_this(xs, xs), xs.length);
}

function by_unknown_closure(xs: Item[], b: unknown): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (Array.isArray(b)) { (() => { b[i] = fresh(i); })(); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (Array.isArray(b)) { (() => { b[i] = fresh(i); })(); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by unknown closure", by_unknown_closure(xs, xs), xs.length);
}

function by_cast_store(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (b as any)[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    (b as any)[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast store", by_cast_store(xs, xs), xs.length);
}

function by_cast_length(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (b as any).length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    (b as any).length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast length", by_cast_length(xs, xs), xs.length);
}

function by_cast_assign(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign((b as any), [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign((b as any), [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast assign", by_cast_assign(xs, xs), xs.length);
}

function by_cast_reflect(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set((b as any), String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set((b as any), String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast reflect", by_cast_reflect(xs, xs), xs.length);
}

function by_cast_define(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty((b as any), String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty((b as any), String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast define", by_cast_define(xs, xs), xs.length);
}

function by_cast_swap(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [(b as any)[0], (b as any)[1]] = [(b as any)[1], (b as any)[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [(b as any)[0], (b as any)[1]] = [(b as any)[1], (b as any)[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast swap", by_cast_swap(xs, xs), xs.length);
}

function by_cast_given(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose((b as any), i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose((b as any), i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast given", by_cast_given(xs, xs), xs.length);
}

function by_cast_given_this(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call((b as any), i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call((b as any), i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast given_this", by_cast_given_this(xs, xs), xs.length);
}

function by_cast_closure(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { (b as any)[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { (b as any)[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by cast closure", by_cast_closure(xs, xs), xs.length);
}

function by_union_store(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { b[i] = fresh(i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { b[i] = fresh(i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union store", by_union_store(xs, xs), xs.length);
}

function by_union_length(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { b.length = 3; }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { b.length = 3; }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union length", by_union_length(xs, xs), xs.length);
}

function by_union_reflect(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { Reflect.set(b, String(i), fresh(i)); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { Reflect.set(b, String(i), fresh(i)); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union reflect", by_union_reflect(xs, xs), xs.length);
}

function by_union_define(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true }); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true }); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union define", by_union_define(xs, xs), xs.length);
}

function by_union_swap(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { [b[0], b[1]] = [b[1], b[0]]; }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { [b[0], b[1]] = [b[1], b[0]]; }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union swap", by_union_swap(xs, xs), xs.length);
}

function by_union_given(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { putLoose(b, i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { putLoose(b, i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union given", by_union_given(xs, xs), xs.length);
}

function by_union_given_this(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { putThis.call(b, i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { putThis.call(b, i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union given_this", by_union_given_this(xs, xs), xs.length);
}

function by_union_closure(xs: Item[], b: Item[] | number): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (typeof b !== "number") { (() => { b[i] = fresh(i); })(); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (typeof b !== "number") { (() => { b[i] = fresh(i); })(); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by union closure", by_union_closure(xs, xs), xs.length);
}

function by_optional_store(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { b[i] = fresh(i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { b[i] = fresh(i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional store", by_optional_store(xs, xs), xs.length);
}

function by_optional_length(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { b.length = 3; }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { b.length = 3; }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional length", by_optional_length(xs, xs), xs.length);
}

function by_optional_reflect(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { Reflect.set(b, String(i), fresh(i)); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { Reflect.set(b, String(i), fresh(i)); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional reflect", by_optional_reflect(xs, xs), xs.length);
}

function by_optional_define(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true }); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true }); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional define", by_optional_define(xs, xs), xs.length);
}

function by_optional_swap(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { [b[0], b[1]] = [b[1], b[0]]; }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { [b[0], b[1]] = [b[1], b[0]]; }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional swap", by_optional_swap(xs, xs), xs.length);
}

function by_optional_given(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { putLoose(b, i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { putLoose(b, i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional given", by_optional_given(xs, xs), xs.length);
}

function by_optional_given_this(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { putThis.call(b, i); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { putThis.call(b, i); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional given_this", by_optional_given_this(xs, xs), xs.length);
}

function by_optional_closure(xs: Item[], b: Item[] | undefined): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    if (b) { (() => { b[i] = fresh(i); })(); }
    }
    const second = xs[i];
    out += show(second);
    {
    if (b) { (() => { b[i] = fresh(i); })(); }
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by optional closure", by_optional_closure(xs, xs), xs.length);
}

function by_any_field_store(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.list[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b.list[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field store", by_any_field_store(xs, { list: xs }), xs.length);
}

function by_any_field_length(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.list.length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    b.list.length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field length", by_any_field_length(xs, { list: xs }), xs.length);
}

function by_any_field_assign(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign(b.list, [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign(b.list, [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field assign", by_any_field_assign(xs, { list: xs }), xs.length);
}

function by_any_field_reflect(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b.list, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b.list, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field reflect", by_any_field_reflect(xs, { list: xs }), xs.length);
}

function by_any_field_define(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b.list, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b.list, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field define", by_any_field_define(xs, { list: xs }), xs.length);
}

function by_any_field_swap(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b.list[0], b.list[1]] = [b.list[1], b.list[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b.list[0], b.list[1]] = [b.list[1], b.list[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field swap", by_any_field_swap(xs, { list: xs }), xs.length);
}

function by_any_field_given(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b.list, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b.list, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field given", by_any_field_given(xs, { list: xs }), xs.length);
}

function by_any_field_given_this(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b.list, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b.list, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field given_this", by_any_field_given_this(xs, { list: xs }), xs.length);
}

function by_any_field_closure(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b.list[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b.list[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by any_field closure", by_any_field_closure(xs, { list: xs }), xs.length);
}

function by_field_any_store(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.list[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b.list[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any store", by_field_any_store(xs, { list: xs }), xs.length);
}

function by_field_any_length(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.list.length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    b.list.length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any length", by_field_any_length(xs, { list: xs }), xs.length);
}

function by_field_any_assign(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign(b.list, [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign(b.list, [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any assign", by_field_any_assign(xs, { list: xs }), xs.length);
}

function by_field_any_reflect(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b.list, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b.list, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any reflect", by_field_any_reflect(xs, { list: xs }), xs.length);
}

function by_field_any_define(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b.list, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b.list, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any define", by_field_any_define(xs, { list: xs }), xs.length);
}

function by_field_any_swap(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b.list[0], b.list[1]] = [b.list[1], b.list[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b.list[0], b.list[1]] = [b.list[1], b.list[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any swap", by_field_any_swap(xs, { list: xs }), xs.length);
}

function by_field_any_given(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b.list, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b.list, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any given", by_field_any_given(xs, { list: xs }), xs.length);
}

function by_field_any_given_this(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b.list, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b.list, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any given_this", by_field_any_given_this(xs, { list: xs }), xs.length);
}

function by_field_any_closure(xs: Item[], b: { list: any }): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b.list[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b.list[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by field_any closure", by_field_any_closure(xs, { list: xs }), xs.length);
}

function by_deep_store(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.a[0].list[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b.a[0].list[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep store", by_deep_store(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_length(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.a[0].list.length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    b.a[0].list.length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep length", by_deep_length(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_assign(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign(b.a[0].list, [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign(b.a[0].list, [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep assign", by_deep_assign(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_reflect(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b.a[0].list, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b.a[0].list, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep reflect", by_deep_reflect(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_define(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b.a[0].list, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b.a[0].list, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep define", by_deep_define(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_swap(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b.a[0].list[0], b.a[0].list[1]] = [b.a[0].list[1], b.a[0].list[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b.a[0].list[0], b.a[0].list[1]] = [b.a[0].list[1], b.a[0].list[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep swap", by_deep_swap(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_given(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b.a[0].list, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b.a[0].list, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep given", by_deep_given(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_given_this(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b.a[0].list, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b.a[0].list, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep given_this", by_deep_given_this(xs, { a: [{ list: xs }] }), xs.length);
}

function by_deep_closure(xs: Item[], b: any): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b.a[0].list[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b.a[0].list[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by deep closure", by_deep_closure(xs, { a: [{ list: xs }] }), xs.length);
}

function by_indexed_store(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed store", by_indexed_store(xs, xs), xs.length);
}

function by_indexed_assign(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign(b, [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign(b, [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed assign", by_indexed_assign(xs, xs), xs.length);
}

function by_indexed_reflect(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed reflect", by_indexed_reflect(xs, xs), xs.length);
}

function by_indexed_define(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed define", by_indexed_define(xs, xs), xs.length);
}

function by_indexed_swap(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b[0], b[1]] = [b[1], b[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b[0], b[1]] = [b[1], b[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed swap", by_indexed_swap(xs, xs), xs.length);
}

function by_indexed_given(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed given", by_indexed_given(xs, xs), xs.length);
}

function by_indexed_given_this(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed given_this", by_indexed_given_this(xs, xs), xs.length);
}

function by_indexed_closure(xs: Item[], b: Like): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by indexed closure", by_indexed_closure(xs, xs), xs.length);
}

function by_bounded_store<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded store", by_bounded_store(xs, xs), xs.length);
}

function by_bounded_length<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    b.length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded length", by_bounded_length(xs, xs), xs.length);
}

function by_bounded_reflect<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded reflect", by_bounded_reflect(xs, xs), xs.length);
}

function by_bounded_define<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded define", by_bounded_define(xs, xs), xs.length);
}

function by_bounded_swap<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b[0], b[1]] = [b[1], b[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b[0], b[1]] = [b[1], b[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded swap", by_bounded_swap(xs, xs), xs.length);
}

function by_bounded_given<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded given", by_bounded_given(xs, xs), xs.length);
}

function by_bounded_given_this<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded given_this", by_bounded_given_this(xs, xs), xs.length);
}

function by_bounded_closure<B extends Item[]>(xs: Item[], b: B): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by bounded closure", by_bounded_closure(xs, xs), xs.length);
}

function by_rest_store(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b[0][i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b[0][i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest store", by_rest_store(xs, xs), xs.length);
}

function by_rest_length(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b[0].length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    b[0].length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest length", by_rest_length(xs, xs), xs.length);
}

function by_rest_assign(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign(b[0], [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign(b[0], [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest assign", by_rest_assign(xs, xs), xs.length);
}

function by_rest_reflect(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b[0], String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b[0], String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest reflect", by_rest_reflect(xs, xs), xs.length);
}

function by_rest_define(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b[0], String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b[0], String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest define", by_rest_define(xs, xs), xs.length);
}

function by_rest_swap(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b[0][0], b[0][1]] = [b[0][1], b[0][0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b[0][0], b[0][1]] = [b[0][1], b[0][0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest swap", by_rest_swap(xs, xs), xs.length);
}

function by_rest_given(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b[0], i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b[0], i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest given", by_rest_given(xs, xs), xs.length);
}

function by_rest_given_this(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b[0], i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b[0], i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest given_this", by_rest_given_this(xs, xs), xs.length);
}

function by_rest_closure(xs: Item[], ...b: any[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b[0][i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b[0][i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by rest closure", by_rest_closure(xs, xs), xs.length);
}

function by_local_store(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    l[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    l[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local store", by_local_store(xs, xs), xs.length);
}

function by_local_length(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    l.length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    l.length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local length", by_local_length(xs, xs), xs.length);
}

function by_local_assign(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    Object.assign(l, [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    Object.assign(l, [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local assign", by_local_assign(xs, xs), xs.length);
}

function by_local_reflect(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    Reflect.set(l, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    Reflect.set(l, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local reflect", by_local_reflect(xs, xs), xs.length);
}

function by_local_define(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    Object.defineProperty(l, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    Object.defineProperty(l, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local define", by_local_define(xs, xs), xs.length);
}

function by_local_swap(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    [l[0], l[1]] = [l[1], l[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    [l[0], l[1]] = [l[1], l[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local swap", by_local_swap(xs, xs), xs.length);
}

function by_local_given(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    putLoose(l, i);
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    putLoose(l, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local given", by_local_given(xs, xs), xs.length);
}

function by_local_given_this(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    putThis.call(l, i);
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    putThis.call(l, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local given_this", by_local_given_this(xs, xs), xs.length);
}

function by_local_closure(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    const l: any = b;
    (() => { l[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    const l: any = b;
    (() => { l[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by local closure", by_local_closure(xs, xs), xs.length);
}

function by_global_store(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    loose[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    loose[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global store", by_global_store(xs, xs), xs.length);
}

function by_global_length(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    loose.length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    loose.length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global length", by_global_length(xs, xs), xs.length);
}

function by_global_assign(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.assign(loose, [fresh(i)]);
    }
    const second = xs[i];
    out += show(second);
    {
    Object.assign(loose, [fresh(i)]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global assign", by_global_assign(xs, xs), xs.length);
}

function by_global_reflect(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(loose, String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(loose, String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global reflect", by_global_reflect(xs, xs), xs.length);
}

function by_global_define(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(loose, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(loose, String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global define", by_global_define(xs, xs), xs.length);
}

function by_global_swap(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [loose[0], loose[1]] = [loose[1], loose[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [loose[0], loose[1]] = [loose[1], loose[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global swap", by_global_swap(xs, xs), xs.length);
}

function by_global_given(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(loose, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(loose, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global given", by_global_given(xs, xs), xs.length);
}

function by_global_given_this(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(loose, i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(loose, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global given_this", by_global_given_this(xs, xs), xs.length);
}

function by_global_closure(xs: Item[], b: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { loose[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { loose[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by global closure", by_global_closure(xs, xs), xs.length);
}

function by_map_value_store(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.get("k")[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    b.get("k")[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value store", by_map_value_store(xs, new Map([["k", xs]])), xs.length);
}

function by_map_value_length(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    b.get("k").length = 3;
    }
    const second = xs[i];
    out += show(second);
    {
    b.get("k").length = 3;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value length", by_map_value_length(xs, new Map([["k", xs]])), xs.length);
}

function by_map_value_reflect(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Reflect.set(b.get("k"), String(i), fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    Reflect.set(b.get("k"), String(i), fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value reflect", by_map_value_reflect(xs, new Map([["k", xs]])), xs.length);
}

function by_map_value_define(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    Object.defineProperty(b.get("k"), String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    const second = xs[i];
    out += show(second);
    {
    Object.defineProperty(b.get("k"), String(i), { value: fresh(i), writable: true, enumerable: true, configurable: true });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value define", by_map_value_define(xs, new Map([["k", xs]])), xs.length);
}

function by_map_value_swap(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [b.get("k")[0], b.get("k")[1]] = [b.get("k")[1], b.get("k")[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [b.get("k")[0], b.get("k")[1]] = [b.get("k")[1], b.get("k")[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value swap", by_map_value_swap(xs, new Map([["k", xs]])), xs.length);
}

function by_map_value_given(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putLoose(b.get("k"), i);
    }
    const second = xs[i];
    out += show(second);
    {
    putLoose(b.get("k"), i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value given", by_map_value_given(xs, new Map([["k", xs]])), xs.length);
}

function by_map_value_given_this(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    putThis.call(b.get("k"), i);
    }
    const second = xs[i];
    out += show(second);
    {
    putThis.call(b.get("k"), i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value given_this", by_map_value_given_this(xs, new Map([["k", xs]])), xs.length);
}

function by_map_value_closure(xs: Item[], b: Map<string, any>): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { b.get("k")[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { b.get("k")[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  const xs = start();
  loose = xs;
  console.log("by map_value closure", by_map_value_closure(xs, new Map([["k", xs]])), xs.length);
}

function runs_next(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = sharedSteps(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += Number(g.next().value);
    }
    const second = xs[i];
    out += show(second);
    {
    n += Number(g.next().value);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs next", runs_next(shared), shared.length);
}

function runs_spread(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = sharedSteps(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += [...g].length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += [...g].length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs spread", runs_spread(shared), shared.length);
}

function runs_array_from(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = sharedSteps(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += Array.from(g).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += Array.from(g).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs array_from", runs_array_from(shared), shared.length);
}

function runs_taken(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = [sharedSteps(i), sharedSteps(i)];
    const first = xs[i];
    out += show(first) + show(first);
    {
    const [a, b] = g.pop()!;
    n += a + b;
    }
    const second = xs[i];
    out += show(second);
    {
    const [a, b] = g.pop()!;
    n += a + b;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs taken", runs_taken(shared), shared.length);
}

function runs_stepped(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = sharedSteps(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    for (const one of g) n += one;
    }
    const second = xs[i];
    out += show(second);
    {
    for (const one of g) n += one;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs stepped", runs_stepped(shared), shared.length);
}

function runs_own_iterator(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = new Walk(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    for (const one of g) n += one;
    }
    const second = xs[i];
    out += show(second);
    {
    for (const one of g) n += one;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs own_iterator", runs_own_iterator(shared), shared.length);
}

function runs_replaced_text(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += "a1".replace(/[0-9]/, (d) => d + putShared(i)).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += "a1".replace(/[0-9]/, (d) => d + putShared(i)).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs replaced_text", runs_replaced_text(shared), shared.length);
}

function runs_replaced_word(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += "a1".replace("1", (d) => d + putShared(i)).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += "a1".replace("1", (d) => d + putShared(i)).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs replaced_word", runs_replaced_word(shared), shared.length);
}

function runs_own_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += g.at;
    }
    const second = xs[i];
    out += show(second);
    {
    n += g.at;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs own_getter", runs_own_getter(shared), shared.length);
}

function runs_spread_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += { ...g }.at;
    }
    const second = xs[i];
    out += show(second);
    {
    n += { ...g }.at;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs spread_getter", runs_spread_getter(shared), shared.length);
}

function runs_assigned_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += (Object.assign({}, g) as any).at;
    }
    const second = xs[i];
    out += show(second);
    {
    n += (Object.assign({}, g) as any).at;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs assigned_getter", runs_assigned_getter(shared), shared.length);
}

function runs_value_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += Object.values(g).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += Object.values(g).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs value_getter", runs_value_getter(shared), shared.length);
}

function runs_entry_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += Object.entries(g).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += Object.entries(g).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs entry_getter", runs_entry_getter(shared), shared.length);
}

function runs_json_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += JSON.stringify(g).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += JSON.stringify(g).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs json_getter", runs_json_getter(shared), shared.length);
}

function runs_cloned_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += structuredClone(g as any).at;
    }
    const second = xs[i];
    out += show(second);
    {
    n += structuredClone(g as any).at;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs cloned_getter", runs_cloned_getter(shared), shared.length);
}

function runs_reflected_getter(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = computed(i);
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += Number(Reflect.get(g, "at"));
    }
    const second = xs[i];
    out += show(second);
    {
    n += Number(Reflect.get(g, "at"));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs reflected_getter", runs_reflected_getter(shared), shared.length);
}

function runs_json_replacer(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += JSON.stringify({ a: 1 }, (_, held) => { putShared(i); return held; }).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += JSON.stringify({ a: 1 }, (_, held) => { putShared(i); return held; }).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs json_replacer", runs_json_replacer(shared), shared.length);
}

function runs_key(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g: any = {};
    const first = xs[i];
    out += show(first) + show(first);
    {
    g[named(i)] = 1;
    n += Object.keys(g).length;
    }
    const second = xs[i];
    out += show(second);
    {
    g[named(i)] = 1;
    n += Object.keys(g).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs key", runs_key(shared), shared.length);
}

function runs_emitted(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = new EventEmitter();
    g.on("go", () => { putShared(i); });
    const first = xs[i];
    out += show(first) + show(first);
    {
    g.emit("go");
    }
    const second = xs[i];
    out += show(second);
    {
    g.emit("go");
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs emitted", runs_emitted(shared), shared.length);
}

function runs_aborted(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g = new AbortController();
    g.signal.addEventListener("abort", () => { putShared(i); });
    const first = xs[i];
    out += show(first) + show(first);
    {
    g.abort();
    }
    const second = xs[i];
    out += show(second);
    {
    g.abort();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs aborted", runs_aborted(shared), shared.length);
}

function runs_flat_map(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += [1, 2].flatMap(() => [putShared(i)]).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += [1, 2].flatMap(() => [putShared(i)]).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs flat_map", runs_flat_map(shared), shared.length);
}

function runs_made(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += Array.from({ length: 2 }, () => putShared(i)).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += Array.from({ length: 2 }, () => putShared(i)).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs made", runs_made(shared), shared.length);
}

function runs_map_each(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    new Map([[1, 2]]).forEach(() => { putShared(i); });
    }
    const second = xs[i];
    out += show(second);
    {
    new Map([[1, 2]]).forEach(() => { putShared(i); });
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs map_each", runs_map_each(shared), shared.length);
}

function runs_applied(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += putShared.apply(undefined, [i]);
    }
    const second = xs[i];
    out += show(second);
    {
    n += putShared.apply(undefined, [i]);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs applied", runs_applied(shared), shared.length);
}

function runs_reflect_applied(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += Number(Reflect.apply(putShared, undefined, [i]));
    }
    const second = xs[i];
    out += show(second);
    {
    n += Number(Reflect.apply(putShared, undefined, [i]));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs reflect_applied", runs_reflect_applied(shared), shared.length);
}

function runs_sorted_by_text(xs: Item[]): string {
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const g: any[] = [named(i), named(i)];
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += g.sort().length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += g.sort().length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

{
  shared = start();
  console.log("runs sorted_by_text", runs_sorted_by_text(shared), shared.length);
}

function own_read_second_store(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    ws[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second store", own_read_second_store());

function own_read_second_push(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += ws.push(fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    n += ws.push(fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second push", own_read_second_push());

function own_read_second_swap(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second swap", own_read_second_swap());

function own_read_second_sort(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    const second = xs[i];
    out += show(second);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second sort", own_read_second_sort());

function own_read_second_given(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += put(ws, i);
    }
    const second = xs[i];
    out += show(second);
    {
    n += put(ws, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second given", own_read_second_given());

function own_read_second_closure(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { ws[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { ws[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second closure", own_read_second_closure());

function own_read_second_beside(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    out += both(xs[i], put(ws, i));
    }
    const second = xs[i];
    out += show(second);
    {
    out += both(xs[i], put(ws, i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second beside", own_read_second_beside());

function own_read_second_seed(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own read_second seed", own_read_second_seed());

function own_written_second_store(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    ws[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second store", own_written_second_store());

function own_written_second_push(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += ws.push(fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    n += ws.push(fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second push", own_written_second_push());

function own_written_second_swap(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second swap", own_written_second_swap());

function own_written_second_sort(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    const second = xs[i];
    out += show(second);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second sort", own_written_second_sort());

function own_written_second_given(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += put(ws, i);
    }
    const second = xs[i];
    out += show(second);
    {
    n += put(ws, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second given", own_written_second_given());

function own_written_second_closure(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { ws[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { ws[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second closure", own_written_second_closure());

function own_written_second_beside(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    out += both(xs[i], put(ws, i));
    }
    const second = xs[i];
    out += show(second);
    {
    out += both(xs[i], put(ws, i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second beside", own_written_second_beside());

function own_written_second_seed(): string {
  const xs: Item[] = [fresh(10), fresh(200), fresh(3)];
  const ws = xs;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own written_second seed", own_written_second_seed());

function own_both_second_store(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    ws[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second store", own_both_second_store());

function own_both_second_push(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += ws.push(fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    n += ws.push(fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second push", own_both_second_push());

function own_both_second_swap(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second swap", own_both_second_swap());

function own_both_second_sort(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    const second = xs[i];
    out += show(second);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second sort", own_both_second_sort());

function own_both_second_given(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += put(ws, i);
    }
    const second = xs[i];
    out += show(second);
    {
    n += put(ws, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second given", own_both_second_given());

function own_both_second_closure(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { ws[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { ws[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second closure", own_both_second_closure());

function own_both_second_beside(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    out += both(xs[i], put(ws, i));
    }
    const second = xs[i];
    out += show(second);
    {
    out += both(xs[i], put(ws, i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second beside", own_both_second_beside());

function own_both_second_seed(): string {
  const made: Item[] = [fresh(10), fresh(200), fresh(3)];
  const xs = made;
  const ws = made;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own both_second seed", own_both_second_seed());

function own_tuple_store(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    ws[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple store", own_tuple_store());

function own_tuple_push(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += ws.push(fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    n += ws.push(fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple push", own_tuple_push());

function own_tuple_swap(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple swap", own_tuple_swap());

function own_tuple_sort(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    const second = xs[i];
    out += show(second);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple sort", own_tuple_sort());

function own_tuple_given(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += put(ws, i);
    }
    const second = xs[i];
    out += show(second);
    {
    n += put(ws, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple given", own_tuple_given());

function own_tuple_closure(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { ws[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { ws[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple closure", own_tuple_closure());

function own_tuple_beside(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    out += both(xs[i], put(ws, i));
    }
    const second = xs[i];
    out += show(second);
    {
    out += both(xs[i], put(ws, i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple beside", own_tuple_beside());

function own_tuple_seed(): string {
  const ws: [Item, Item, Item] = [fresh(10), fresh(200), fresh(3)];
  const xs: Item[] = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own tuple seed", own_tuple_seed());

function own_assigned_store(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    ws[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned store", own_assigned_store());

function own_assigned_push(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += ws.push(fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    n += ws.push(fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned push", own_assigned_push());

function own_assigned_swap(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned swap", own_assigned_swap());

function own_assigned_sort(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    const second = xs[i];
    out += show(second);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned sort", own_assigned_sort());

function own_assigned_given(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += put(ws, i);
    }
    const second = xs[i];
    out += show(second);
    {
    n += put(ws, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned given", own_assigned_given());

function own_assigned_closure(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { ws[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { ws[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned closure", own_assigned_closure());

function own_assigned_beside(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    out += both(xs[i], put(ws, i));
    }
    const second = xs[i];
    out += show(second);
    {
    out += both(xs[i], put(ws, i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned beside", own_assigned_beside());

function own_assigned_seed(): string {
  const ws: Item[] = [fresh(10), fresh(200), fresh(3)];
  let xs: Item[] = [fresh(4)];
  xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own assigned seed", own_assigned_seed());

function own_mapped_store(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws[i] = fresh(i);
    }
    const second = xs[i];
    out += show(second);
    {
    ws[i] = fresh(i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped store", own_mapped_store());

function own_mapped_push(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += ws.push(fresh(i));
    }
    const second = xs[i];
    out += show(second);
    {
    n += ws.push(fresh(i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped push", own_mapped_push());

function own_mapped_swap(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    const second = xs[i];
    out += show(second);
    {
    [ws[0], ws[1]] = [ws[1], ws[0]];
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped swap", own_mapped_swap());

function own_mapped_sort(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    const second = xs[i];
    out += show(second);
    {
    ws.sort((a, b) => b.name.length - a.name.length);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped sort", own_mapped_sort());

function own_mapped_given(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += put(ws, i);
    }
    const second = xs[i];
    out += show(second);
    {
    n += put(ws, i);
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped given", own_mapped_given());

function own_mapped_closure(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    (() => { ws[i] = fresh(i); })();
    }
    const second = xs[i];
    out += show(second);
    {
    (() => { ws[i] = fresh(i); })();
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped closure", own_mapped_closure());

function own_mapped_beside(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    out += both(xs[i], put(ws, i));
    }
    const second = xs[i];
    out += show(second);
    {
    out += both(xs[i], put(ws, i));
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped beside", own_mapped_beside());

function own_mapped_seed(): string {
  const ws = [fresh(10), fresh(200), fresh(3)].map((it) => it);
  const xs = ws;
  let out = "";
  let n = 0;
  for (let i = 0; i < 3; i++) {
    const first = xs[i];
    out += show(first) + show(first);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    const second = xs[i];
    out += show(second);
    {
    n += xs.reduce((held, it) => { held[0] = fresh(i); return held; }, ws).length;
    }
    out += show(second) + show(xs[i]);
  }
  return out + n;
}

console.log("own mapped seed", own_mapped_seed());
