// Each level is another instantiation, so the type has no finite expansion.
type N<X> = { k: "e"; v: X } | { k: "c"; o: N<X[]> };

function top(e: N<number>): number {
  return e.k === "e" ? e.v : 1;
}

console.log(top({ k: "e", v: 3 }), top({ k: "c", o: { k: "e", v: [1] } }));
