/** A typed dictionary given a value of another type through an untyped name of it. */
type N = Record<string, number>;
function put(o: any, k: string, v: unknown): void { o[k] = v; }
const fresh: N = { a: 1 }; put(fresh, "label", "text");
console.log("new key", JSON.stringify(fresh), Object.keys(fresh).join(), Object.keys(fresh).length, fresh);
const over: N = { a: 1, b: 2 }; put(over, "a", "text"); console.log("existing key", JSON.stringify(over), Object.keys(over).join(), over, over.b);
let sum = 0; for (const k in fresh) sum += k.length; console.log("for in", sum, "label" in fresh, "none" in fresh);
// Both names go on as one object: writes, deletes and a value of the right type again.
const name: any = over; over.c = 3; name.d = 4; put(over, "a", 9); delete over.b; console.log(over.a + over.c + over.d, name, over, name === over);
put(over, "gone", null); delete name.gone; name.none = undefined; console.log(JSON.stringify(over), "none" in over, Object.keys(name).join());
// An untyped object behind two typed dictionaries, and one that has such a value already.
class Box { constructor(public d: N) {} } class Texts { constructor(public d: Record<string, string>) {} }
const none: any = {}, texts = new Texts(none), box = new Box(none); box.d["n"] = 1; texts.d["t"] = "t"; console.log(none, box.d["n"], texts.d["t"], box.d, texts.d, JSON.stringify([box.d, texts.d]));
const mixed: any = { a: 1, b: "x" }, held = new Box(mixed); held.d["c"] = 3; mixed.b = "y"; mixed.a = [1]; console.log(mixed, Object.keys(held.d), held.d["c"], held.d);
// Records and lists among the entries stay the objects they are.
interface Point { x: number; y: number }
const points: Record<string, Point> = { a: { x: 1, y: 2 } }, first = points.a, any: any = points;
put(points, "b", { x: 3, y: 4 }); put(points, "s", "text"); put(points, "c", { x: 5, y: 6 }); points.a.x = 10; points.c.x = 50; any.b.y = 40; points.b.x = 30;
console.log(JSON.stringify(points), first.x, first === points.a, any.c.x, points.b.x + points.b.y);
const lists: Record<string, number[]> = { a: [1] }, rows: any = lists; rows.a.push(2); rows.t = [1, "x"]; rows.b = [7]; lists.a.push(3); lists.b.push(8); rows.b.push(9); console.log(JSON.stringify(lists), lists.a.length, lists.b.length);
// Assigned, spread and frozen through the untyped name.
const target: N = { a: 1 }; Object.assign(target as any, { b: "x", c: 3 }); console.log(target, target.c, { ...(target as any) });
const frozen: N = { a: 1 }; Object.freeze(frozen); try { put(frozen, "a", "x"); } catch (e) { console.log((e as Error).name, frozen); }
put(target, "z", "z"); Object.freeze(target); try { target.a = 5; } catch (e) { console.log((e as Error).name, target.a, Object.isFrozen(target)); }
export {};
