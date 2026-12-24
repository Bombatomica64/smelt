interface Node1 { id: number; kids: Node1[]; }
interface Node2 { id: number; next: Node2 | null; }
interface Node3 { id: number; by: Record<string, Node3>; }
interface Node4 { id: number; m: Map<string, Node4>; s: Set<Node4>; }
interface Man { name: string; boss: Dog; }
interface Dog { tag: number; owner: Man; pals?: Dog[]; }
type Leaf = { kind: "leaf"; v: number };
type Tree = { kind: "tree"; kids: (Tree | Leaf)[]; up?: Tree };
interface Tup { id: number; pair: [number, Tup]; }
function one(): string {
  const a: any = { id: 1 }; a.kids = [a, { id: 2, kids: [a] }];
  const n = a as Node1;
  return `${n.kids[0].kids[1].kids[0].id} ${n.kids[0] === n} ${n.kids[1].kids[0] === n}`;
}
function two(): string {
  const a: any = { id: 1 }; const b: any = { id: 2, next: a }; a.next = b;
  const n = a as Node2;
  return `${n.next!.next!.next!.id} ${n.next!.next === n}`;
}
function three(): string {
  const a: any = { id: 3 }; a.by = { x: a };
  const n = a as Node3; return `${n.by["x"].by["x"].id} ${n.by["x"] === n}`;
}
function four(): string {
  const a: any = { id: 4 }; a.m = new Map([["x", a]]); a.s = new Set([a]);
  const n = a as Node4; return `${n.m.get("x")!.m.get("x")!.id} ${n.m.get("x") === n} ${n.s.has(n)}`;
}
function five(): string {
  const m: any = { name: "ann" }; const d: any = { tag: 7, owner: m }; m.boss = d; d.pals = [d];
  const n = m as Man; return `${n.boss.owner.boss.tag} ${n.boss.owner === n} ${n.boss.pals![0] === n.boss}`;
}
function six(): string {
  const t: any = { kind: "tree", kids: [{ kind: "leaf", v: 5 }] }; t.kids.push(t); t.up = t;
  const n = t as Tree; const k = n.kids[1];
  return k.kind === "tree" ? `${k.kids.length} ${k === n} ${n.up === n}` : "leaf";
}
function seven(): string {
  const t: any = { id: 7 }; t.pair = [1, t];
  const n = t as Tup; return `${n.pair[1].pair[1].id} ${n.pair[1] === n}`;
}
for (const f of [one, two, three, four, five, six, seven]) console.log(f());
