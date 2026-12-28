/** An untyped object read as a typed dictionary is that object: each name sees what the other does. */
type N = Record<string, number>; type S = Record<string, number | string>;
class Box { constructor(public d: N) {} }
class Three { constructor(public d: N, public e: S, public f: N) {} }
class Nest { constructor(public d: Record<string, N>) {} }
const src: any = { a: 1 }, box = new Box(src);
src.b = 2; console.log(box.d["b"], Object.keys(box.d)); box.d["c"] = 3; console.log(src.c, src); delete src.a; console.log(box.d); delete box.d["b"]; console.log(src, box.d === src);
src.b = 7; console.log(Object.keys(box.d), Object.keys(src));
const gone = (o: N): number => { delete o["a"]; return Object.keys(o).length; };
console.log(gone({ a: 1, b: 2 })); const g: any = { a: 1, b: 2 }; console.log(gone(g), g, "a" in g);
// Two dictionary types over one object, and one type twice.
const one: any = { a: 1 }, three = new Three(one, one, one);
console.log(three.d === three.f, (three.d as unknown) === three.e); three.d["b"] = 2; console.log(three.e["b"], three.f["b"], one.b);
three.e["c"] = 5; console.log(three.d["c"], one); one.d = 1; console.log(three.d, three.e, three.f);
// Dictionaries in it, with a name taken before.
const outer: any = { x: { a: 1 } }, x = outer.x, nest = new Nest(outer);
x.b = 2; nest.d["x"]["c"] = 3; console.log(x, nest.d, outer.x === x); outer.y = { z: 9 }; console.log(nest.d["y"]["z"]); nest.d["w"] = { k: 1 }; outer.w.l = 2; console.log(outer, nest.d["w"]["l"]);
// The order of the keys: after the conversion, after a delete, after adding the key again.
const order: any = { b: 1, a: 2, 10: 3, 2: 4 }, kept = new Box(order); console.log(Object.keys(kept.d), Object.keys(order));
delete order.b; console.log(Object.keys(kept.d)); order.b = 5; console.log(Object.keys(kept.d), JSON.stringify(order));
delete kept.d["a"]; kept.d["a"] = 6; kept.d["1"] = 7; console.log(Object.keys(order), kept.d, { ...order }, Object.entries(kept.d).length);
let count = 0; for (const k in order) if (k in kept.d) count++; console.log(count, Object.assign({}, kept.d));
export {};
