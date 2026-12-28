export {};
// The `try` a conversion is written in catches its TypeError: no call stands between the two.
interface Row {
  name: string;
}
class Box {
  text = "";
}
const nul = (): any => JSON.parse("null");
const rows: Row[] = [];
const texts: string[] = ["a"];
const byName = new Map<string, number>();
const names = new Map<string, string>();
const record: Record<string, string> = {};
const box = new Box();
let held: string = "held";

try {
  const value: string = nul();
  console.log(value.length);
} catch (error) {
  console.log("local", error instanceof TypeError);
}
try {
  held = nul();
  console.log(held.length);
} catch (error) {
  console.log("assigned", error instanceof TypeError);
}
try {
  rows.push(nul());
  console.log(rows[0].name);
} catch (error) {
  console.log("pushed", error instanceof TypeError);
}
try {
  texts[0] = nul();
  console.log(texts[0].length);
} catch (error) {
  console.log("element", error instanceof TypeError);
}
try {
  names.set("k", nul());
  console.log(names.get("k")!.length);
} catch (error) {
  console.log("map value", error instanceof TypeError);
}
try {
  byName.set(nul(), 1);
  console.log([...byName.keys()][0].length);
} catch (error) {
  console.log("map key", error instanceof TypeError);
}
try {
  record.k = nul();
  console.log(record.k.length);
} catch (error) {
  console.log("entry", error instanceof TypeError);
}
try {
  box.text = nul();
  console.log(box.text.length);
} catch (error) {
  console.log("class field", error instanceof TypeError);
}
try {
  const value: string | number[] = nul();
  console.log(value.length);
} catch (error) {
  console.log("union", error instanceof TypeError);
}
try {
  console.log((nul() as Row).name);
} catch (error) {
  console.log("assertion", error instanceof TypeError);
}

let total = 0;
for (const item of ["1", null, "345"] as any[]) {
  try {
    const value: string = item;
    total += value.length;
  } catch {
    total += 100;
  }
}
console.log("loop", total);

const log: string[] = [];
try {
  try {
    const value: string = nul();
    log.push(value.trim());
  } finally {
    log.push("finally");
  }
} catch {
  log.push("caught");
}
console.log(log.join());
