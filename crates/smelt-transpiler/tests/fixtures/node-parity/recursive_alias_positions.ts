// A recursive alias whose object types are written in place, met everywhere a type can stand.
type E =
  | { k: "n"; v: number }
  | { k: "g"; o: E }
  | { k: "l"; items: E[]; byName: Map<string, E>; maybe?: E; pair: [E, E] };
type P = { k: "p"; q: Q } | { k: "stop" };
type Q = { k: "q"; p: P } | { k: "halt" };

function sum(e: E): number {
  if (e.k === "n") return e.v;
  if (e.k === "g") return sum(e.o);
  let total = sum(e.pair[0]) + sum(e.pair[1]);
  for (const item of e.items) total += sum(item);
  for (const item of e.byName.values()) total += sum(item);
  return e.maybe ? total + sum(e.maybe) : total;
}
function negated(e: E): number {
  return e.k === "n" ? e.v : e.k === "g" ? -negated(e.o) : 0;
}
function wrap(e: E): E {
  return { k: "g", o: e };
}
function innermost(e: E): E {
  let at = e;
  while (at.k === "g") at = at.o;
  return at;
}
function hops(p: P): number {
  return p.k === "stop" ? 0 : p.q.k === "halt" ? 1 : 2 + hops(p.q.p);
}

console.log(negated({ k: "g", o: { k: "g", o: { k: "n", v: 3 } } }));
const e: E = {
  k: "l",
  items: [{ k: "n", v: 1 }, { k: "g", o: { k: "n", v: 2 } }],
  byName: new Map<string, E>([["a", { k: "n", v: 3 }]]),
  maybe: { k: "n", v: 4 },
  pair: [{ k: "n", v: 5 }, { k: "g", o: { k: "n", v: 6 } }],
};
console.log(sum(e), JSON.stringify(e));

const leaf: E = { k: "n", v: 1 };
const nested = wrap(wrap(leaf));
const found = innermost(nested);
if (found.k === "n") found.v = 40;
console.log(sum(nested), sum(leaf), found === leaf, JSON.stringify(nested));
if (nested.k === "g") {
  nested.o = { k: "n", v: 8 };
  console.log(sum(nested), Object.keys(nested).join());
}
console.log(hops({ k: "p", q: { k: "q", p: { k: "p", q: { k: "halt" } } } }));
