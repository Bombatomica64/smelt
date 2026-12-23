// Erased member calls inside a `try`: the receiver each one gets, and the name in the message when there is no such method.
export {};
function box(value: any): any { return { value }; }
const o = box({ n: 5, get() { return (this as any).n; }, set(this: any, v: number) { this.n = v; return this; }, inner: { n: 9, get(this: any) { return this.n; } } });
const xs = box([3, 1, 2]);
function inTry(): string {
  let out = "";
  try {
    out += o.value.get();
    out += o.value.inner.get();
    const r = o.value.set(6).get(); out += r;
    out += xs.value.map((x: number) => x * 2).join("-");
    const loose = o.value.get; try { out += loose(); } catch (e) { out += (e as Error).name; }
    const m = xs.value.map; try { out += m((x: number) => x); } catch (e) { out += (e as Error).name; }
    for (const k of ["get"]) out += o.value[k]();
    let cur = o.value; out += cur.set((cur = xs.value).length).get();
    out += o.value.get.call({ n: "called" });
  } catch (e) { out += "caught " + (e as Error).message; }
  return out;
}
console.log(inTry(), o.value.n);
class Host { n = 1; bag: any = { n: 2, get(this: any) { return this.n; } }; read(): string { try { return String(this.bag.get()) + this.n; } catch (e) { return "caught"; } } }
console.log(new Host().read());
function at(x: any): string { try { return String(x.at(0)); } catch (e) { return (e as Error).message; } }
function mapped(host: { bag: any }): string { try { return String(host.bag.items.map((n: number) => n + 1)); } catch (e) { return (e as Error).message; } }
console.log(at(5), at([7]), at(undefined), at(null));
console.log(mapped({ bag: { items: 3 } }), mapped({ bag: { items: [1, 2] } }), mapped({ bag: {} }), mapped({ bag: null }));
