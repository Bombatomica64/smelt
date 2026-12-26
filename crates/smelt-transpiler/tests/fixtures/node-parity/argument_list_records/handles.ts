type Handle<A extends any[]> = { call: (...args: A) => void; tag: string };
function make<A extends any[]>(cb: (...args: A) => void): Handle<A> {
  return { call: (...args) => { cb(...args); }, tag: "t" };
}
const h = make((a: number, b: string) => { console.log(a + 1, b.length); });
h.call(1, "xy"); h.call(2, "z"); console.log(h.tag);
const k = make(() => { console.log("none"); });
k.call();
export {};
