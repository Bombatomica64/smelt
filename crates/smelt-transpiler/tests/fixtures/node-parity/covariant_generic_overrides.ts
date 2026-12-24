// An override with a narrower parameter and result, called through the generic base type; a union arm asserted to a subclass.

class Tree<T> { value: T; kids: Tree<T>[] = []; constructor(v: T) { this.value = v; } add(kid: Tree<T>): Tree<T> { this.kids.push(kid); return this; } }
class Tab<T> extends Tree<T> { open = false; override add(kid: Tab<T>): Tab<T> { super.add(kid); kid.open = true; this.open = true; return this; } }
const t = new Tab("x"), k = new Tab("k");
const base: Tree<string> = t;
console.log(base.add(k) === t, t.open, k.open, t.kids[0] === k);

class Twig<T> { value: T; constructor(v: T) { this.value = v; } get me(): Twig<T> { return this; } }
class Leaf<T> extends Twig<T> { open = false; show(): Leaf<T> { this.open = true; return this; } }
const leaf = new Leaf("x");
console.log((leaf.me as Leaf<string>).show() === leaf, leaf.open);
class G { hits = 0; either(ok: boolean): G | string { return ok ? this : "no"; } }
class D extends G { knob = 1; turn(): D { this.knob++; return this; } }
const d = new D();
const e = d.either(true) as D | string;
if (typeof e !== "string") { e.turn(); }
console.log(d.knob, e === d);
