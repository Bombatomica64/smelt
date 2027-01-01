interface Leaf { kind: "leaf"; value: number }
interface Node { kind: "node"; children: Tree[]; label?: string }
type Tree = Leaf | Node;
type Lazy = string | (() => Lazy) | Lazy[];
const force = (l: Lazy): string => (typeof l === "string" ? l : typeof l === "function" ? force(l()) : l.map(force).join("-"));
console.log(force(["a", () => "b", () => ["c", () => () => "d"]]));
const sum = (t: Tree): number => (t.kind === "leaf" ? t.value : t.children.reduce((s, c) => s + sum(c), 0));
const tree: Tree = { kind: "node", children: [{ kind: "leaf", value: 1 }, { kind: "node", children: [{ kind: "leaf", value: 2 }] }], label: "r" };
console.log(sum(tree), tree);
type Graph = Map<string, Graph> | null | Set<Graph>;
const g: Graph = new Map<string, Graph>([["x", null], ["y", new Map([["z", null]])], ["s", new Set<Graph>([null])]]);
const size = (v: Graph): number => { if (v === null) return 0; let n = v.size; for (const c of v.values()) n += size(c); return n; };
console.log(size(g), g);
