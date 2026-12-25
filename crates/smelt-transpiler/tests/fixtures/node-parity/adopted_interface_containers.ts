// Functions in the containers of an interface inside an untyped argument, nested ones included.
type Hook = (n: number) => string;
interface Inner { byName: Record<string, Hook>; m?: Map<string, Hook> }
interface Outer { inner: Inner; groups: Hook[][]; maybe?: Hook[] }
class Host { kept: Outer | null = null;
  take(o: Outer): string { this.kept = o; o.inner.byName["z"] = (n) => "z" + n; o.groups[0]!.push((n) => "g" + n); return Object.keys(o.inner.byName).join() + o.groups.length; }
  again(): string { const o = this.kept!; return o.groups[0]!.map((f) => f(1)).join() + (o.maybe ? o.maybe.length : "none"); }
}
const h: any = new Host();
const o: any = { inner: { byName: { a: (n: number) => "a" + n } }, groups: [[(n: number) => "f" + n]] };
console.log(h.take(o));
console.log(Object.keys(o.inner.byName).join(), o.inner.byName.z(4), o.groups[0].length, o.groups[0][1](7));
o.groups[0].push((n: number) => "late" + n);
console.log(h.again());
