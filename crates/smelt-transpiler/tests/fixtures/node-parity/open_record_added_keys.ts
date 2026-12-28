interface Full { [key: string]: number; first: number; second: number }
interface Part { [key: string]: number | undefined; first: number; later?: number }
class Bag { [key: string]: number; size = 0; }

const list = (value: object): string => JSON.stringify(value) + " " + Object.keys(value).join();
const names = ["b", "first", "a", "10", "2", "second"];

function fill(target: { [key: string]: number }, from: number): void {
  names.forEach((name, at) => { target[name] = from + at; });
}

const full: Full = { first: 0, second: 0 };
for (const [at, name] of names.entries()) full[name] = (full[name] ?? 0) + at;
console.log(list(full), full.first, full.second, full["zz"], full["b"]);
delete full["b"];
full["c"] = 1;
full["b"] = 2;
console.log(list(full), "b" in full, "q" in full);

const written: Full = { z: 1, second: 2, first: 3 };
written["y"] = 4;
console.log(list(written));
const natural: Full = { first: 1, second: 2, z: 3 };
natural["y"] = 4;
fill(natural, 5);
console.log(list(natural), natural.first);

const part: Part = { first: 1 };
part["x"] = 2;
part.later = 3;
part["w"] = 4;
console.log(list(part));
const ready: Part = { first: 1, later: 2 };
ready["x"] = 3;
delete ready.later;
ready["w"] = 4;
ready.later = 5;
console.log(list(ready), ready["later"], ready["x"]);

const bag = new Bag();
const key = (at: number): string => ["size", "n", "m"][at % 3] ?? "n";
for (let at = 0; at < 9; at++) bag[key(at)] = (bag[key(at)] ?? 100) + at;
bag.last = 7;
console.log(list(bag), bag.size, bag.last, bag["gone"]);

const wide: Record<string, unknown> = bag as Record<string, unknown>;
wide["odd"] = "text";
bag["n"] = 1;
bag["fresh"] = 2;
console.log(list(bag), bag["n"], bag["fresh"]);
const other = new Bag();
other["n"] = 5;
other["n"] = (other["n"] ?? 0) + 1;
console.log(list(other), other["n"], other["fresh"], list(bag));
