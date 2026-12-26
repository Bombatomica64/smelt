// `Holder` and `Named` are not imported, and their arguments have no name.
import { counted, name, visit } from "./holders.ts";

const holders = counted();
const before = visit(holders, holder => {
  const old = holder.swap({ n: holder.value.n * 10 });
  holder.value.n += 1;
  return old.n;
});
console.log(before.join(), holders.map(holder => holder.value.n).join());
console.log(name(named => `${named.name} ${named.value.first} ${named.value.last}`));
function sizes(): string {
  const sets = [new Set([{ a: 1 }, { b: 2 }]), new Set([{ b: 2 }, { a: 1 }])];
  return sets.map(set => set.size).join();
}
console.log(sizes());
