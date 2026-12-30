// Through callbacks, closures and an await.
interface In { n: number }
interface InB { n: number }
interface Own { one?: In; two: In }
interface Seen { one?: InB; two: InB }

const each = (o: Seen, f: (i: InB) => void): void => { if (o.one) f(o.one); f(o.two); };
const o: Own = { one: { n: 1 }, two: { n: 2 } };
each(o, (i) => { i.n *= 10; }); console.log(o.one?.n, o.two.n);
const read = (get: () => Seen): number => { const g = get(); g.two = { n: 77 }; return g.two.n; };
console.log(read(() => o), o.two.n);
async function later(v: Seen): Promise<void> { await Promise.resolve(); v.two.n++; }
await later(o); console.log(o.two.n);
export {};
