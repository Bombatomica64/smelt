// An arrow-valued class field nothing in the program writes lowers as a
// method (decision F, docs/design/decisions-2026-12.md); one something
// writes, or might write through an erased view, stays a field. Each block
// checks one guarantee against Node.

interface SetHeader {
  (name: string, value?: string): void;
}
type Respond = <T>(object: T, status?: number) => string;

class Ctx {
  name: string;
  status = 200;
  headers: string[] = [];
  constructor(name: string) {
    this.name = name;
  }
  // Generic: a method keeps `T` (a stored closure could not).
  json = <T>(value: T, code?: number): string => {
    return this.name + ":" + JSON.stringify(value) + ":" + (code ?? this.status);
  };
  text = (s: string) => this.name + "/" + s;
  // Contextually typed by its annotation.
  header: SetHeader = (name, value): void => {
    this.headers.push(name + "=" + (value ?? "-"));
  };
}

class Sub extends Ctx {
  extra = 1;
  shout = (s: string) => s.toUpperCase() + this.extra;
}

// Written through a typed alias: stays a field.
class Patched {
  tag: string;
  constructor(tag: string) {
    this.tag = tag;
  }
  greet = (who: string) => this.tag + " hi " + who;
}
function patch(p: Patched): void {
  p.greet = (who: string) => "patched " + who;
}

// Written through `any`: stays a field.
class ViaAny {
  run = () => 1;
}
function poke(x: any): void {
  x.run = () => 2;
}

// Written by a computed key whose type names it: stays a field.
class ViaKey {
  go = () => "go";
}
function setKey(x: ViaKey, key: keyof ViaKey): void {
  x[key] = () => "set";
}

// Typed by a GENERIC contextual signature: stays a field.
class Generic {
  json: Respond = (object, status) => JSON.stringify(object) + "@" + (status ?? 200);
}

// Calls.
const c = new Ctx("a");
const d = new Ctx("b");
console.log(c.json({ id: 1 }), c.json([1, 2], 201), c.text("x"));
c.header("h", "1");
c.header("g");
console.log(c.headers.join(";"));

// Value reads keep `this` = the instance, as the arrow did.
const f = c.json;
console.log(f("free"));
const g = c.text.bind(d);
console.log(g("bound"));
const fns: Array<(s: string) => string> = [c.text, d.text];
console.log(fns.map((h) => h("m")).join(","));
const holder = { fn: c.text };
console.log(holder.fn("stored"));
const h = c.header;
h("late");
console.log(c.headers.join(";"));
function apply(fn: (s: string) => string, s: string): string {
  return fn(s);
}
console.log(apply(d.text, "passed"));

// Identity: stable per instance, distinct across instances.
console.log(c.json === c.json, c.text === c.text, c.text === d.text, f === c.json);
const sub = new Sub("s");
console.log(sub.shout === sub.shout, sub.text === sub.text, sub.text === c.text);

// The erased view: own enumerable keys in declaration order.
console.log(Object.keys(sub).join(","));
console.log(Object.entries(c).map(([key, value]) => key + ":" + typeof value).join(","));
console.log(JSON.stringify(sub));
console.log("json" in c, Object.prototype.hasOwnProperty.call(c, "text"), c.hasOwnProperty("shout"));
const spread = { ...sub };
console.log(Object.keys(spread).join(","), spread.shout === sub.shout, spread.text("spread"));
const anyC: any = c;
console.log(anyC.json === c.json, typeof anyC.text, anyC.text("any"));

// Fields that something writes keep the field's behaviour.
const p = new Patched("p");
console.log(p.greet("q"));
patch(p);
console.log(p.greet("q"));
const v = new ViaAny();
console.log(v.run());
poke(v);
console.log(v.run());
const k = new ViaKey();
setKey(k, "go");
console.log(k.go());
const gen = new Generic();
console.log(gen.json({ ok: true }), gen.json([1], 201));
