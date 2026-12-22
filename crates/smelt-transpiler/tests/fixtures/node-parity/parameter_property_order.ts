// A constructor's parameter properties are an instance's first own keys, ahead of the
// declared ones, and are assigned after the field initializers run.
class A { count = 0; constructor(public tag: string, private n: number) { this.count = n; } }
class B { twice = 0; constructor(public n: number) { this.twice = n * 2; } }
class C extends A { extra = "!"; constructor(public own: number) { super("t", 1); } }
console.log(new A("t", 1));
console.log(new B(3));
console.log(new C(3));
console.log(JSON.stringify(new A("t", 1)), JSON.stringify(new C(2)));
console.log(Object.keys(new A("t", 1)), Object.keys(new C(2)));
console.log(Object.entries(new B(2)));
const spread = { ...new A("u", 2) };
console.log(spread);
for (const k in new C(1)) console.log(k);

let log: string[] = [];
function note(text: string): string { log.push(text); return text; }
class Base { constructor() { note("base"); } }
class Late extends Base {
  first = note("first");
  constructor(public tag: string) { super(); note("body " + this.tag); }
  second = note("second");
}
console.log(new Late(note("arg")));
console.log(log);
