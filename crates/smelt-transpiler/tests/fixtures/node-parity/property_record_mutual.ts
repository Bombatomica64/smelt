// Records that hold each other, and one that holds its parent.
interface Tree { name: string; parent?: Tree; child?: Tree }
interface Node2 { name: string; parent?: Node2; child?: Node2 }
interface Ping { pong?: Pong; n: number }
interface Pong { ping?: Ping; n: number }
interface Pi { pong?: Po; n: number }
interface Po { ping?: Pi; n: number }
const root: Tree = { name: "root" }; const kid: Tree = { name: "kid", parent: root }; root.child = kid;
function rename(t: Node2): void { t.name += "!"; if (t.child) { t.child.name += "?"; t.child.child = { name: "new", parent: t.child }; } }
rename(root);
console.log(root.name, kid.name, kid.child?.name, kid.child?.parent === kid, root.child === kid);
const a: Ping = { pong: { ping: { n: 3 }, n: 2 }, n: 1 };
const b: Pi = a; b.pong!.ping!.n = 33; b.pong!.n = 22;
console.log(JSON.stringify(a), a.pong!.ping!.n);
const copy = { ...b, n: 5 }; copy.pong!.n = 23; console.log(a.n, a.pong!.n);
const { pong } = b; pong!.n = 24; console.log(a.pong!.n);
export {};
