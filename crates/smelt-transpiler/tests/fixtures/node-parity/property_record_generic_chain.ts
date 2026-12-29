export {};
// A recursive generic record seen with fewer properties.
interface Node2<T> { value: T; tag: string; next: Node2<T> | null }
interface Link<T> { value: T; next: Link<T> | null }
const b: Node2<number> = { value: 2, tag: "b", next: null };
const a: Node2<number> = { value: 1, tag: "a", next: b };
const c: Node2<number> = { value: 3, tag: "c", next: null };
function relink(l: Link<number>, end: Link<number>): void { l.next = end; end.value += 10; }
relink(a, c);
console.log(a.next === c, a.next!.tag, c.value, b.value);
