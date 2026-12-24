interface Item { id: number; peers: Item[]; byName: Record<string, Item>; }
const a: any = { id: 1, peers: [], byName: {} };
const b: any = { id: 2, peers: [a], byName: {} };
a.peers.push(b, a); a.byName.b = b; b.byName.a = a;
const x = a as Item;
x.byName["b"].id = 20; x.peers[0].peers[0].id = 10;
console.log(a.id, b.id, x.id, x.peers[0].id);
a.id = 5; console.log(x.id, x.byName["b"].byName["a"].id, x.peers[1] === x);
const seen = new Set<Item>(); let count = 0;
const walk = (i: Item): void => { if (seen.has(i)) return; seen.add(i); count += i.id; i.peers.forEach(walk); };
walk(x); console.log(seen.size, count);
