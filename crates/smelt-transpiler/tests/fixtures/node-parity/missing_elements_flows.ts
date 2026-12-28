// Every way a missing element can go before something is asked of it.
interface Slot<T> { value: T; label: string }
function test<T>(value: T): string { return value ? "there" : "none"; }
function viaCall<T>(make: () => T): string { const value = make(); return value ? "there" : "none"; }
function viaSlot<T>(slot: Slot<T>): string { return slot.value ? "there" : "none"; }
function viaTable<T>(table: Map<string, T>): string { const value = table.get("a") as T; return value ? "there" : "none"; }
function viaList<T>(list: T[]): string { return list[0] ? "there" : "none"; }
function field<R>(items: R[], at: number, other: R): string {
  const slot: Slot<R> = { value: other, label: "s" };
  slot.value = items[at];
  return slot.value ? "there" : "none";
}
function table<R>(items: R[], at: number): string {
  const held = new Map<string, R>();
  held.set("a", items[at]);
  const value = held.get("a") as R;
  return value ? "there" : "none";
}
function later<R>(items: R[], at: number, other: R): string {
  let kept = other;
  const load = () => { kept = items[at]; };
  const ask = () => (kept ? "there" : "none");
  load();
  return ask();
}
function reader<R>(items: R[]): (at: number) => R { return (at) => items[at]; }
function returned<R>(items: R[], at: number): string {
  const read = reader(items);
  const value = read(at);
  return value ? "there" : "none";
}
function handedClosure<R>(items: R[], at: number): string { return viaCall(() => items[at]); }
function handedField<R>(items: R[], at: number, other: R): string {
  const slot: Slot<R> = { value: other, label: "s" };
  slot.value = items[at];
  return viaSlot(slot);
}
function handedTable<R>(items: R[], at: number): string {
  const held = new Map<string, R>();
  held.set("a", items[at]);
  return viaTable(held);
}
function handedList<R>(items: R[], at: number): string {
  const held: R[] = [];
  held.push(items[at]);
  return viaList(held);
}
function handedCopy<R>(items: R[], at: number): string {
  const held: R[] = [];
  const found = items[at];
  held.push(found);
  return viaList(held);
}
function handedValue<R>(items: R[], at: number): string { return test(items[at]); }
function visited<R>(items: R[], at: number): string {
  const held: R[] = [];
  held.push(items[at]);
  for (const found of held) if (!found) return "none";
  return "there";
}
function mapped<R>(items: R[], at: number): string {
  const held = [items[at]];
  return held.map((found) => (found ? "there" : "none")).join();
}
const rows = [[1], [2]];
for (const at of [0, 7]) {
  console.log("field", field(rows, at, [9]));
  console.log("table", table(rows, at));
  console.log("later", later(rows, at, [9]));
  console.log("returned", returned(rows, at));
  console.log("handedClosure", handedClosure(rows, at));
  console.log("handedField", handedField(rows, at, [9]));
  console.log("handedTable", handedTable(rows, at));
  console.log("handedList", handedList(rows, at));
  console.log("handedCopy", handedCopy(rows, at));
  console.log("visited", visited(rows, at), "mapped", mapped(rows, at));
  console.log("handedValue", handedValue(rows, at));
}
