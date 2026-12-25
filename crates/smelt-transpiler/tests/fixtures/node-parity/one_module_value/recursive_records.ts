type Node1 = { name: string; kids: Node1[] };
const root: Node1 = { name: 'r', kids: [] };
const ops = { add: (n: string) => { const k: Node1 = { name: n, kids: [] }; root.kids.push(k); return k; }, root: () => root, size: () => root.kids.length };
class Tree { grow(n: string) { return ops.add(n); } get top() { return ops.root(); } static base = root; }
const t = new Tree();
t.grow('a').kids.push({ name: 'aa', kids: [] });
ops.add('b'); t.top.name = 'R'; Tree.base.kids[0].name = 'A';
console.log(JSON.stringify(root), ops.size(), t.top === Tree.base, Tree.base === root);
const deep = { a: { b: { fn: () => counter.n++, peek: () => counter } } };
const counter = { n: 0 };
function bump() { deep.a.b.fn(); return deep.a.b.peek(); }
bump(); deep.a.b.fn();
console.log(counter.n, bump() === counter, counter.n);
