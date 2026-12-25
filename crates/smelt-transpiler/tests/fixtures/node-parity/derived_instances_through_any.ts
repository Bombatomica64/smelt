// Generic, derived and abstract classes behind `any` and `unknown`.
class Stack<T> { items: T[] = []; size = 0; push(x: T): this { this.items.push(x); this.size++; return this; } reset(xs: T[]): void { this.items = xs; this.size = xs.length; } get top(): T | undefined { return this.items[this.size - 1]; } }
class Named extends Stack<string> { label = "l"; rename(l: string): void { this.label = l; } }
const s: any = new Stack<number>(); console.log(s.size); s.push(1).push(2); console.log(s.size, s.items.length, s.top); s.reset([7]); console.log(s.size, s.items[0], s.top);
const n: any = new Named(); console.log(n.label, n.size); n.push("a"); n.rename("m"); n.items.push("z"); n.size = 2; console.log(n.label, n.size, n.top, n.items.length, JSON.stringify(n));
abstract class Shape { name = "s"; abstract area(): number; grow(): void { this.name += "+"; } }
class Sq extends Shape { side = 2; area(): number { return this.side ** 2; } override grow(): void { super.grow(); this.side++; } }
class Ci extends Shape { r = 1; area(): number { return this.r; } }
const shapes: Shape[] = [new Sq(), new Ci()]; const any: any[] = shapes; console.log(any[0].side, any[0].name); for (const x of shapes) x.grow(); console.log(any[0].side, any[0].area(), any[0].name, any[1].name, any[1].r);
any[0].side = 10; console.log(shapes[0]!.area()); any[0].area = () => 1; console.log(any[0].area());
function read(o: unknown): string { const p = o as { side: number; name: string }; return p.name + p.side; }
const sq = new Sq(); const held: { v: unknown } = { v: sq }; console.log(read(held.v)); sq.grow(); console.log(read(held.v), (held.v as Sq).side, held.v === sq);
const node: any = new (class Node1 { next: any = null; v = 1; link(): void { this.next = this; } })(); console.log(node.v); node.link(); console.log(node.next === node, node.next.next.v);
