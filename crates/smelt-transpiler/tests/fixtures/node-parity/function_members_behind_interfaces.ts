interface Asks { ask(by: number): number }
interface Holds { ask: (by: number) => number }
class ByGetter implements Asks, Holds { base = 10; reads = 0; get ask(): (by: number) => number { this.reads += 1; return (by: number): number => this.base + by; } }
class ByMethod implements Asks, Holds { base = 1; ask(by: number): number { return this.base + by; } }
class ByField implements Holds { base = 2; ask = (by: number): number => this.base * by; }
function asks(asked: Asks, by: number): number { return asked.ask(by); }
function holds(held: Holds, by: number): number { return held.ask(by); }
function kept(asked: Asks): (by: number) => number { const ask = asked.ask; return ask; }
function each(asked: Asks, items: number[]): number[] { return items.map(asked.ask); }
const g = new ByGetter(); const m = new ByMethod(); const f = new ByField();
console.log(asks(g, 1), holds(g, 2), asks(m, 3), holds(m, 6), holds(f, 4), asks({ ask: (by) => by }, 5), g.reads);
g.base = 20; m.base = 5; f.base = 3;
console.log(asks(g, 1), holds(g, 2), asks(m, 3), holds(m, 6), holds(f, 4), g.reads);
const once = kept(g); g.base = 30; console.log(once(1), each(g, [1, 2]).join(), g.reads);
export {};
