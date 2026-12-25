class Opts { a?: string = "a"; c = true; b?: number; hello(): string { return "hi " + this.a; } get g(): number { return 5; } }
class Sub extends Opts { d = 4; }
function show(what: string, l: any, from: any): void {
  console.log(what, l);
  console.log(l);
  console.log("x", l, Object.getPrototypeOf(l) === Object.prototype, l === from, l instanceof Opts, typeof l.hello, l.g, "hello" in l, "g" in l, l.constructor === Object);
  console.log(Object.keys(l), JSON.stringify(l), String(l), `${Object.prototype.toString.call(l)}`);
}
const shared = new Opts();
const { a: taken, ...left } = shared;
console.log(taken, left);
console.log(left);
show("rest", left, shared);
const held = new Opts();
held.b = 9;
const same: any = held;
const { a: t2, ...left2 } = held;
show("held", left2, held);
left2.c = false;
console.log(held.c, same.c, t2);
const { c, ...anyLeft } = same;
show("any", anyLeft, same);
anyLeft.b = 1;
console.log(held.b, c);
const { d, ...sub } = new Sub();
show("sub", sub, null);
const spread = { ...held };
show("spread", spread, held);
const spreadAny: any = { ...same };
show("spreadAny", spreadAny, same);
const more: any = { ...same, z: 1 };
show("more", more, same);
const assigned: any = Object.assign({}, same);
show("assign", assigned, same);
function pick({ a, ...others }: Opts): void { console.log(a, others); show("param", others, null); }
pick(held);
const proto = { p: 1 };
const child: any = Object.create(proto);
child.q = 2;
const { ...kid } = child;
console.log("kid", kid, kid.p, "p" in kid, Object.getPrototypeOf(kid) === Object.prototype, kid === child);
const kid2: any = { ...child };
console.log("kid2", kid2, kid2.p, "p" in kid2, Object.getPrototypeOf(kid2) === Object.prototype, kid2 === child);
