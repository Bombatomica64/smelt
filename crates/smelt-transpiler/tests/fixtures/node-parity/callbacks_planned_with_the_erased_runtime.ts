class Bus<T> {
  subs: ((x: T) => void)[] = [];
  last: ((x: T) => void) | undefined;
  on(f: (x: T) => void): this { this.subs.push(f); this.last = f; return this; }
  emit(x: T): void { for (const f of this.subs) f(x); }
}
class Named extends Bus<string> { title = "t"; }
class Wide<T> extends Bus<T[]> { n = 0; }
const b = new Bus<number>().on((x) => console.log("a", x)).on((x) => console.log("b", x + 1)); b.emit(1);
const show = (x: number): void => console.log("show", x); b.on(show); console.log(b.last === show, b.subs.length); b.emit(4);
const n = new Named(); n.on((x) => console.log(x.length)); n.emit("abc");
const w = new Wide<number>(); w.on((xs) => console.log(xs.length)); w.emit([1, 2]);
const r = new Bus<{ id: number }>(); r.on(({ id }) => console.log(id)); r.emit({ id: 8 });
