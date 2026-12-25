// An inherited `this` method runs the override of the object, at whatever type the object is held.

class Base {
  log: string[] = [];
  step(): this { this.log.push("base"); return this; }
  plain(): this { this.log.push("plain"); return this; }
  equals(other: this): boolean { return other === this; }
  tap(visit: (self: this) => void): this { visit(this); return this; }
  isSub(): this is Sub { return this instanceof Sub; }
}
class Sub extends Base {
  marks = 0;
  override step(): this { super.step(); this.log.push("sub"); return this; }
  mark(): this { this.marks++; return this; }
}
const s = new Sub().plain().mark().step().mark();
console.log(s.log.join(), s.marks);
const b: Base = new Sub();
console.log(b.step() === b, b.log.join(), b.equals(b), b.plain().step() === b);
if (b.isSub()) { console.log(b.mark().marks, b.step().mark().marks); }
console.log(new Base().isSub(), s.equals(s), s.equals(new Sub()));
const seen: Sub[] = [];
s.tap((self) => { seen.push(self.mark()); }).mark();
console.log(seen[0] === s, seen[0]?.marks, s.log.length);

class Emitter {
  handlers: string[] = [];
  on(name: string): this { this.handlers.push(name); return this; }
  clone(): Emitter { return new Emitter(); }
  each(visit: (at: this) => void): this { visit(this); return this; }
  static make(): Emitter { return new Emitter(); }
}
class Socket extends Emitter { state = "idle"; dial(): this { this.state = "open"; return this; } }
class Secure extends Socket { key = 1; rekey(): this { this.key++; return this; } }
const secure = new Secure().on("a").dial().rekey().on("b");
console.log(secure.handlers.join(), secure.state, secure.key);
secure.each((at) => { at.rekey(); }).dial();
console.log(secure.key, secure.clone().on("z").handlers.length, Emitter.make().on("q").handlers[0]);
let link: Socket | undefined = secure;
console.log(link?.on("c") === secure, link?.on("d").dial().state);
function wire<E extends Emitter>(e: E): E { e.on("w"); return e.on("x"); }
console.log(wire(secure) === secure, wire(secure).rekey().key, secure.handlers.length);
const on = secure.on.bind(secure);
console.log(on("y").rekey().key);
const sockets: Socket[] = [new Socket(), secure];
console.log(sockets.map((x) => x.on("m").dial().state).join(), secure.handlers.at(-1));
