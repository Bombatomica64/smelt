// The order in which the decorators of every kind of member are evaluated, called and run.
const log: string[] = [];
function d(tag: string) {
  log.push(`eval ${tag}`);
  return function (value: unknown, c: any): any {
    log.push(`call ${tag} ${c.kind} ${String(c.name)} ${c.static} ${c.private} ${typeof value} ${Object.keys(c.access).join("/")}`);
    c.addInitializer(function (this: any) { log.push(`extra ${tag}`); });
    if (c.kind === "field") return function (this: any, v: any) { log.push(`init ${tag} ${v}`); return v; };
    if (c.kind === "accessor") return { init(this: any, v: any) { log.push(`ainit ${tag} ${v}`); return v; } };
  };
}
class C {
  @d("f1") @d("f2") x = (log.push("x value"), 1);
  @d("m") run() {}
  @d("sf") static s = 2;
  @d("g") get g() { return 1; }
  @d("st") set g(v: number) {}
  @d("a1") @d("a2") accessor a = 3;
  @d("sa") static accessor sa = 4;
  @d("sm") static sm() {}
  @d("p") #p = 5;
  y = (log.push("y value"), 1);
  @d("u") u?: number;
  static { log.push("static block"); }
  static last = (log.push("last"), 0);
  constructor() { log.push("ctor"); }
}
log.push("made"); new C();
console.log(log.join("\n"));
