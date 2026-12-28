// A class with no fields read back from `any` is the instance that went in.
class Token {}
class Verb { say() { return "verb"; } }
class Secret { #x = 4; read() { return this.#x; } bump() { this.#x++; } }
class Counted { static made = 0; static make() { Counted.made++; return new Counted(); } }
class Tag<T> { same(value: T) { return value; } }
const t = new Token(), u = new Token();
const verb = new Verb(), secret = new Secret(), counted = Counted.make(), tag = new Tag<number>();
const box: any = { t, u, verb, secret, counted, tag };
const back: Token = box.t;
const other: Token = box.u;
console.log("field", back === t, back === u, other === u, back === other);
const list: any[] = [t, u];
const first: Token = list[0], second: Token = list[1];
console.log("list", first === t, second === u, first === second);
const map = new Map<string, any>([["t", t], ["u", u]]);
const held: Token = map.get("t"), kept: Token = map.get("u");
console.log("map", held === t, kept === u, held === kept);
function through(value: any): Token { return value; }
function given(value: Token) { return value === t; }
console.log("parameter", through(t) === t, given(list[0]), given(list[1]));
const v: Verb = box.verb;
console.log("methods", v === verb, v.say(), v instanceof Verb);
const s: Secret = box.secret;
s.bump();
console.log("private", s === secret, s.read(), secret.read());
const c: Counted = box.counted;
console.log("statics", c === counted, Counted.made, c instanceof Counted);
const g: Tag<number> = box.tag;
console.log("generic", g === tag, g.same(3), g instanceof Tag);
