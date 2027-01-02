// A draw keeps its place among the draws and the seeds around it, and a field read
// before it keeps its value.
const o = { n: 1, state: 5 };
function seed(state: number): number { o.state = state; return state; }
function draw(): number { o.n++; o.state = (o.state * 16807) % 2147483647; return o.state; }
function pick<T>(items: T[]): T { return items[draw() % items.length]; }
function show(...parts: unknown[]): void { console.log(...parts, o.n); }
show(o.n, draw(), seed(5), draw(), o.n);
show([draw(), seed(7), draw(), pick(["a", "b", "c"])].join());
draw();
const unread = draw();
show(o.state, pick([1, 2, 3, 4, 5]), o.state);
show({ first: draw(), again: seed(5), last: draw() });
// The language's own generator and clock, by what every answer of theirs has.
const draws = [Math.random(), Math.random(), Math.random()];
show(new Set(draws).size, draws.every((value) => value >= 0 && value < 1));
const before = Date.now();
show(before <= Date.now(), typeof unread);
export {};
