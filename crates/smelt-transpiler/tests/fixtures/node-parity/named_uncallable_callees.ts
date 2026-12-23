export {};
function m(run: () => unknown): string { try { run(); return "no throw"; } catch (e) { return `${(e as Error).name}: ${(e as Error).message}`; } }
interface Host { bag: { items: any }; run?: any }
function probe(v: any, host: Host, key: string, list: any[]): void {
  console.log(m(() => v(1)));
  console.log(m(() => v.run()));
  console.log(m(() => v.run(...list)));
  console.log(m(() => v.a.b()));
  console.log(m(() => v.toFixed(1)));
  console.log(m(() => v.has(1)));
  console.log(m(() => v.get(1)));
  console.log(m(() => v.test("a")));
  console.log(m(() => v.then(1)));
  console.log(m(() => v.at(1)));
  console.log(m(() => v.slice(1)));
  console.log(m(() => v.split(",")));
  console.log(m(() => v.replace("a", "b")));
  console.log(m(() => v.getTime()));
  console.log(m(() => v[key]()));
  console.log(m(() => v["run"]()));
  console.log(m(() => list[0]()));
  console.log(m(() => host.bag.items.at(1)));
  console.log(m(() => host.bag.items.map((x: any) => x)));
  console.log(m(() => host.run(1)));
  const local = v.run;
  console.log(m(() => local(1)));
}
probe({ a: {} }, { bag: { items: 3 } }, "zip", [1]);
class Box { inner: any = {}; go(): unknown { return this.inner.go(1); } }
console.log(m(() => new Box().go()));
class Hidden {
  #inner: any = {};
  #run: any = undefined;
  member(): unknown { return this.#inner.go(1); }
  field(): unknown { return this.#run(1); }
}
console.log(m(() => new Hidden().member()));
console.log(m(() => new Hidden().field()));
// A module variable, called itself and through a member.
let shared: any = { bag: {} };
const swap = (next: any): void => { shared = next; };
console.log(m(() => shared(1)));
console.log(m(() => shared.run(1)));
console.log(m(() => shared.bag.run(1)));
swap({ bag: { run: () => "ran" } });
console.log(m(() => shared.bag.run(1)));
