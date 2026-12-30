// An optional record over a required one, and three record types of one object.
interface Leaf { n: number }
interface LeafA { n: number }
interface LeafB { n: number | string }
interface P { leaf: Leaf; more?: Leaf }
interface Q { leaf?: LeafA; more?: LeafA }
interface R { leaf?: LeafB; more?: LeafB }
function q(o: Q): void { if (o.leaf) o.leaf.n += 1; o.more = { n: 100 }; }
function rr(o: R): void { if (o.leaf) o.leaf.n = 7; if (o.more) o.more.n = 8; }
function via(o: Q): void { rr(o); }
const p: P = { leaf: { n: 1 } }; const leaf = p.leaf;
q(p); console.log(p.leaf.n, leaf.n, p.more?.n, p.leaf === leaf);
via(p); console.log(p.leaf.n, p.more?.n, JSON.stringify(p), p);
const direct: R = p; direct.leaf = { n: "s" }; console.log(JSON.stringify(p), Object.keys(p).join());
export {};
