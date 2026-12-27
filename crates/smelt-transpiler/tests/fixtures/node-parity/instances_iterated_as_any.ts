class Range implements Iterable<number> { constructor(private from: number, private to: number) {} *[Symbol.iterator](): Iterator<number> { for (let at = this.from; at < this.to; at++) yield at; } }
class Far extends Range { constructor() { super(5, 8); } }
class Steps { private at = 0; [Symbol.iterator]() { return this; } next(): { value: number; done: boolean } { this.at += 1; return { value: this.at, done: this.at > 2 }; } }
const a: any = new Range(0, 3); let n = 0; for (const x of a) n += x; console.log("any", n, [...a], Array.from(a), new Set(a as Iterable<number>).size);
const held: { items: Iterable<unknown> } = { items: new Range(0, 3) }; console.log("held", [...held.items].length, [...held.items].length);
const far: unknown = new Far(); console.log("inherited", [...(far as Iterable<number>)]);
const [p, q] = a; console.log("taken", p, q);
const steps: any = new Steps(); console.log("own iterator", [...steps]);

export {};
