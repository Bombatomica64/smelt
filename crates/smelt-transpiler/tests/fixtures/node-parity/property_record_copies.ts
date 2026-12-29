// Copies of the view are copies of the object, and shallow ones share what it holds.
interface In { n: number }
interface InB { n: number }
interface Own { one?: In; two: In }
interface Seen { one?: InB; two: InB }

const o: Own = { two: { n: 2 } }; const s: Seen = o;
const c = structuredClone(s); c.two.n = 9; console.log(o.two.n, c.two.n, c === s);
const d = { ...s }; d.two.n = 3; console.log(o.two.n, d.two === o.two);
const a = Object.assign({}, s, { x: 1 }); a.two.n = 4; console.log(o.two.n, a.x);
export {};
