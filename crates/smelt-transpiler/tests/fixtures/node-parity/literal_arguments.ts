// An object or list literal passed to each kind of callee is built as the type of the
// parameter it fills.
interface Part { name: string; size: number }
interface Due { at: number; part: Part; note?: string }
interface Box<T> { value: T; count: number }
type Shape = { kind: "dot"; x: number } | { kind: "line"; from: Part; to: Part };

const order: string[] = [];
function seen<T>(label: string, value: T): T { order.push(label); return value; }
function text(due: Due): string { return `${due.at}:${due.part.name}:${due.part.size}:${due.note}`; }
function shape(s: Shape): string { return s.kind === "dot" ? `dot ${s.x}` : `line ${s.from.name}-${s.to.name}`; }

class Base {
  kept: Due[] = [];
  take(due: Due): string { this.kept.push(due); return `base ${text(due)}`; }
  all(first: Due, ...more: Due[]): string { return [first, ...more].map(text).join("|"); }
}
class Heap extends Base {
  onDue: (due: Due) => string = (due) => `field ${text(due)}`;
  take(due: Due): string { return `heap ${super.take({ at: due.at + 1, part: due.part })}`; }
  static of(due: Due): string { return `static ${text(due)}`; }
  #hidden(due: Due): string { return `private ${text(due)}`; }
  hidden(part: Part): string { return this.#hidden({ at: 3, part }); }
  many(dues: Due[]): string { return dues.map(text).join("|"); }
  maybe(due?: Due): string { return due === undefined ? "none" : text(due); }
  draw(s: Shape): string { return shape(s); }
  named(parts: Record<string, Part>): string { return Object.keys(parts).map((key) => `${key}=${parts[key]!.size}`).join(); }
  pair(pair: [Due, number]): string { return `${text(pair[0])}/${pair[1]}`; }
  wrap<T>(box: Box<T>): T { return box.value; }
  first<T>(items: T[]): T | undefined { return items[0]; }
  loose(value: unknown): string { return JSON.stringify(value); }
}
class Store<T> {
  items: Box<T>[] = [];
  add(box: Box<T>): number { return this.items.push(box); }
  put(value: T): number { return this.add({ value, count: this.items.length }); }
}
interface Sink { take(due: Due): string }

const parts: Part[] = [{ name: "a", size: 1 }, { name: "b", size: 2 }];
const heap = new Heap();
const none: Heap | undefined = parts.length > 5 ? heap : undefined;
const some: Heap | undefined = parts.length > 1 ? heap : undefined;
const sink: Sink = heap;
const local = (due: Due): string => `local ${text(due)}`;

const part = parts.pop()!;
part.size++;
console.log(heap.take({ at: 1, part }));
console.log(heap.kept.length, heap.kept[0]!.part === part, heap.kept[0]!.note);
console.log(heap.take({ at: seen("at", 5), part: seen("part", part), note: seen("note", "n") }), order.join());
console.log(heap.take({ part: seen("part first", part), at: seen("then at", 5) }), order.slice(3).join());
console.log(heap.take({ at: 2, part: { name: "inner", size: 9 } }));
console.log(heap.hidden(part), Heap.of({ at: 4, part }), heap.onDue({ at: 5, part }), local({ at: 6, part }));
console.log(none?.take({ at: 7, part }), some?.take({ at: 7, part }), sink.take({ at: 8, part }));
console.log(heap.all({ at: 1, part }), heap.all({ at: 1, part }, { at: 2, part, note: "x" }, { at: 3, part }));
console.log(heap.many([]), heap.many([{ at: 1, part }, { at: 2, part: { name: "c", size: 0 } }]));
console.log(heap.maybe(), heap.maybe(undefined), heap.maybe({ at: 1, part }));
console.log(heap.maybe(part.size > 100 ? undefined : { at: 9, part }), heap.take(part.size > 100 ? { at: 1, part } : { at: 2, part, note: "else" }));
const given: Due | undefined = part.size > 100 ? { at: 0, part } : undefined;
console.log(heap.take(given ?? { at: 10, part }), heap.take(({ at: 11, part })));
console.log(heap.draw({ kind: "dot", x: 3 }), heap.draw({ kind: "line", from: part, to: { name: "z", size: 1 } }));
console.log(heap.named({ one: part, two: { name: "t", size: 4 } }), heap.pair([{ at: 1, part }, 2]));
console.log(heap.wrap({ value: 3, count: 1 }) + 1, heap.wrap({ value: "s", count: 1 }).length, heap.wrap<Part>({ value: part, count: 1 }).name);
console.log(heap.first([{ at: 1, part }])?.at, heap.first([1, 2]), heap.loose({ z: 1, a: [part] }), heap.loose([]));
const store = new Store<number>();
console.log(store.add({ value: 2, count: 0 }), store.put(4), store.items.map((box) => box.value + box.count).join());
// The object that is passed is the one the callee keeps.
const shared: Due = { at: 1, part };
heap.take(shared);
part.name = "renamed";
console.log(heap.kept.map((due) => due.part.name).join());
