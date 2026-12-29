// A test of what a call answers sees a missing element whatever way the
// function reaches the call. `row` is tested where its type says it is there.
type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
function alias<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const get = reads;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(alias(rows, 0, [7], false, two), alias(rows, 5, [7], false, two), alias(rows, 5, [7], true, two));

function applied<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const apply = (f: (at: number) => T): T => f(i);
  const row = apply(reads);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(applied(rows, 0, [7], false, two), applied(rows, 5, [7], false, two), applied(rows, 5, [7], true, two));

function assigned<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  let get = reads;
  if (c) get = plain;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(assigned(rows, 0, [7], false, two), assigned(rows, 5, [7], false, two), assigned(rows, 5, [7], true, two));

function assignedReader<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  let get = plain;
  if (c) get = reads;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(assignedReader(rows, 0, [7], false, two), assignedReader(rows, 5, [7], false, two), assignedReader(rows, 5, [7], true, two));

function choice<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const get = (at: number): T => c ? items[at] : first;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(choice(rows, 0, [7], false, two), choice(rows, 5, [7], false, two), choice(rows, 5, [7], true, two));

function defaulted<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>, get: (at: number) => T = (at) => items[at]): S | string {
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(defaulted(rows, 0, [7], false, two), defaulted(rows, 5, [7], false, two), defaulted(rows, 5, [7], true, two));

function destructured<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const get = (at: number): T => { const [it] = items.slice(at); return it; };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(destructured(rows, 0, [7], false, two), destructured(rows, 5, [7], false, two), destructured(rows, 5, [7], true, two));

function inlineTernary<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const row = (c ? reads : plain)(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(inlineTernary(rows, 0, [7], false, two), inlineTernary(rows, 5, [7], false, two), inlineTernary(rows, 5, [7], true, two));

function later<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  let get: (at: number) => T = plain;
  const set = () => { get = reads; };
  set();
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(later(rows, 0, [7], false, two), later(rows, 5, [7], false, two), later(rows, 5, [7], true, two));

function list<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const all = [reads];
  const row = all[0](i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(list(rows, 0, [7], false, two), list(rows, 5, [7], false, two), list(rows, 5, [7], true, two));

function method<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  class Box { at(j: number): T { return items[j]; } }
  const row = new Box().at(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(method(rows, 0, [7], false, two), method(rows, 5, [7], false, two), method(rows, 5, [7], true, two));

function mutual<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const even = (at: number): T => at > 9 ? odd(at - 1) : first;
  const odd = (at: number): T => at > 9 ? even(at - 1) : items[at];
  const row = odd(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(mutual(rows, 0, [7], false, two), mutual(rows, 5, [7], false, two), mutual(rows, 5, [7], true, two));

function nested<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const get = (at: number): T => { const inner = () => reads(at); return inner(); };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(nested(rows, 0, [7], false, two), nested(rows, 5, [7], false, two), nested(rows, 5, [7], true, two));

function object<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const held = { get: reads };
  const row = held.get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(object(rows, 0, [7], false, two), object(rows, 5, [7], false, two), object(rows, 5, [7], true, two));

function recursive<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const get = (at: number): T => at > 9 ? get(at - 1) : items[at];
  const row = get(i + 9);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(recursive(rows, 0, [7], false, two), recursive(rows, 5, [7], false, two), recursive(rows, 5, [7], true, two));

function computed<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const get = (at: number): T => { const { [at]: it } = items; return it; };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(computed(rows, 0, [7], false, two), computed(rows, 5, [7], false, two), computed(rows, 5, [7], true, two));

function ternary<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const get = c ? reads : plain;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(ternary(rows, 0, [7], false, two), ternary(rows, 5, [7], false, two), ternary(rows, 5, [7], true, two));

function ternaryLast<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const reads = (at: number): T => items[at];
  const plain = (at: number): T => first;
  const get = c ? plain : reads;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log(ternaryLast(rows, 0, [7], false, two), ternaryLast(rows, 5, [7], false, two), ternaryLast(rows, 5, [7], true, two));
// A row that was read before, and one a test found: neither is asked for again.
function capturedRow<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): S | string {
  const read = items[i];
  const get = () => read;
  const row = get();
  return row ? (keep(row) ? row : "refused") : "none";
}
console.log(capturedRow(rows, 0, two), capturedRow(rows, 5, two));
// Nothing here is ever missing: these bodies keep their types.
function present<T, S extends T>(first: T, second: T, c: boolean, keep: Keep<T, S>): S | string {
  let get = () => first;
  if (c) get = () => second;
  const row = get();
  if (!row) return "none";
  return keep(row) ? row : "refused";
}
function narrowed<T, S extends T>(items: Map<number, T>, i: number, first: T, keep: Keep<T, S>): S | string {
  const get = (at: number): T => { const it = items.get(at); if (it === undefined) return first; return it; };
  const row = get(i);
  if (!row) return "none";
  return keep(row) ? row : "refused";
}
console.log(present([1], [1, 2], false, two), present([1], [1, 2], true, two));
const held = new Map([[0, [1, 2]]]);
console.log(narrowed(held, 0, [7], two), narrowed(held, 5, [7], two));
