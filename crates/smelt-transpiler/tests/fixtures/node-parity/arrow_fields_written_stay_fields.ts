// An arrow-valued class field that something writes, or might write through
// a view the analysis cannot follow, stays a field (decision F,
// docs/design/decisions-2026-12.md): each write below lands, as in Node.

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

// Typed by a GENERIC contextual signature, whose type parameter the method
// could not declare: stays a field.
type Respond = <T>(object: T, status?: number) => string;
class Generic {
  respond: Respond = (object, status) => JSON.stringify(object) + "@" + (status ?? 200);
}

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
console.log(gen.respond({ ok: true }), gen.respond([1], 201));


// An instance that escapes to an untyped value can be written through it:
// every write below keeps its field. These three writes do not reach a
// typed instance in Smelt today (a limitation of kept fields that predates
// decision F), so the fixture prints only that the member is still a
// function; the parity test checks that each stays a field.
class Laundered {
  emit = () => "emit";
}
function launder<T>(x: T): T {
  const u: unknown = x;
  (u as Record<string, unknown>)["emit"] = () => "laundered";
  return x;
}
const laundered = new Laundered();
launder(laundered);
console.log(typeof laundered.emit);

// A callback typed `(c: Loose) => ..` whose own parameter is `any` writes
// through it.
class Loose {
  act = () => "act";
}
type LooseHandler = (c: Loose) => void;
function register(handler: LooseHandler, target: Loose): void {
  handler(target);
}
const anyHandler = (c: any): void => {
  c.act = () => "rewritten";
};
const loose = new Loose();
register(anyHandler, loose);
console.log(typeof loose.act);

// A call through a `Function` reaches whichever function was stored as one.
class ViaFunction {
  fire = () => "fire";
}
const stored: Function[] = [
  (target: Record<string, () => string>) => {
    target["fire"] = () => "erased";
  },
];
const viaFunction = new ViaFunction();
stored[0](viaFunction);
console.log(typeof viaFunction.fire);
