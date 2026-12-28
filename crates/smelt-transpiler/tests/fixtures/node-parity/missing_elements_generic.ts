// A list read past its end, a key that is not there, an empty list taken from: the value is `undefined`,
// whatever the type parameter is where the function is called. A typed body has no such value of its own.
function firstOr<R>(items: R[], at: number, other: R): R extends Promise<any> ? string : [R, string] {
  const found = items[at];
  if (!found) return [other, "missing"] as any;
  return [found, "found"] as any;
}
function isPromise(value: any): value is Promise<any> {
  if (!value) return false;
  if (!value.then) return false;
  return typeof value.then === "function";
}
function kindAt<R>(items: R[], at: number): R extends Promise<any> ? [string, R] : [number, R] {
  const found = items[at];
  if (isPromise(found)) return ["promise", found] as any;
  return [found ? 1 : 0, found] as any;
}
function given<R>(items: R[], at: number): R extends Promise<any> ? string : [R, string] {
  const found = items[at];
  return [found, typeof found] as any;
}
function direct<R>(items: R[], at: number): R extends Promise<any> ? string : R { return items[at] as any; }
function viaMap<R>(table: Map<string, R>, key: string): R extends Promise<any> ? string : [R, string] {
  const row = table.get(key) as R;
  if (row) return [row, "row"] as any;
  return [row, "none"] as any;
}
function head<R>(items: R[]): R extends Promise<any> ? string : [R, string] {
  const [first] = items;
  if (!first) return [first, "empty"] as any;
  return [first, "head"] as any;
}
function late<R>(items: R[], wanted: number): R extends Promise<any> ? string : [R, string] {
  let last: R;
  for (let i = 0; i < items.length; i++) { if (i === wanted) last = items[i]; }
  return [last!, last! ? "set" : "unset"] as any;
}
function passed<R>(items: R[], at: number): R extends Promise<any> ? string : [R, string] { return head([items[at]]) as any; }
function popped<R>(items: R[]): R extends Promise<any> ? string : [R, string] { const last = items.pop() as R; return [last, last ? "one" : "nothing"] as any; }
function first<R>(items: R[]): R { return items[0]; }
function relayed<R>(items: R[]): R extends Promise<any> ? string : [R, string] {
  const found = first(items);
  return [found, found ? "one" : "nothing"] as any;
}
function captured<R>(items: R[], at: number): R extends Promise<any> ? string : [R, string] {
  const found = items[at];
  const ask = () => (found ? "there" : "not there");
  return [found, ask()] as any;
}
function throughClosure<R>(items: R[], at: number): R extends Promise<any> ? string : [R, string] {
  const get = (index: number): R => items[index];
  const found = get(at);
  return [found, typeof found] as any;
}
function keptAnywhere<R>(items: R[], at: number): R extends Promise<any> ? string : R {
  const found = items[at];
  const kept: any = found;
  return kept;
}
function guarded<R>(items: R[]): R extends Promise<any> ? string : number {
  let count = 0;
  for (const item of items) if (item) count++;
  return count as any;
}
const lists: number[][] = [[1], [2, 3]];
console.log(firstOr(lists, 0, [9]), firstOr(lists, 5, [9]));
console.log(kindAt(lists, 1), kindAt(lists, 7));
const jobs = [Promise.resolve(1)];
console.log(typeof firstOr(jobs, 3, jobs[0]), kindAt(jobs, 3)[0], kindAt(jobs, 0)[0]);
const calls: (() => number)[] = [() => 4];
console.log(kindAt(calls, 0)[0], kindAt(calls, 2)[0]);
console.log(given([4, 5], 1), given([4, 5], 9), given(["a"], 0), given(["a"], 9));
console.log(direct([4], 0), direct([4], 9), direct(["a"], 9), direct(lists, 9));
console.log(viaMap(new Map([["a", [1]]]), "a"), viaMap(new Map([["a", [1]]]), "z"));
console.log(head(lists), head([] as number[][]), head([] as string[]));
console.log(late(lists, 1), late(lists, 8), passed(lists, 0), passed(lists, 6));
console.log(popped([[1]]), popped([] as number[][]));

console.log(relayed(lists), relayed([] as number[][]), relayed([] as string[]));
console.log(captured(lists, 0), captured(lists, 4), throughClosure(lists, 0), throughClosure(lists, 4));
console.log(guarded([[], [1]] as number[][]), guarded([0, 1, 2]));
console.log(typeof firstOr(calls, 1, calls[0]), firstOr([7], 9, 8), firstOr(["x"], 9, "y"));
console.log(keptAnywhere(lists, 1), keptAnywhere(lists, 3), keptAnywhere(["x"], 2));
