// One use that tells a tuple from its copy for each tuple type.
const s1: [string, boolean] = ["s", true], s2: [string, boolean] = ["s", true], s3 = s1;
switch (s3) { case s2: console.log("copy"); break; case s1: console.log("itself"); break; default: console.log("none"); }

const i1: [number, boolean] = [1, true], i2: [number, boolean] = [1, true];
console.log([i1, i2].indexOf(i2));

const j1: [boolean, number] = [true, 1], j2: [boolean, number] = [true, 1];
console.log([j1].includes(j2));

const m1: [string, string] = ["m", "k"], m2: [string, string] = ["m", "k"];
console.log(new Map<[string, string], number>([[m1, 1], [m2, 2], [m1, 3]]).size);

const n1: [string, number] = ["n", 1], n2: [string, number] = ["n", 1];
console.log(new Set<[string, number]>([n1, n2, n1]).size);

const held: [number, number, number] = [1, 2, 3];
const erased: unknown = held;
const again = erased;
(again as number[])[0] = 9;
console.log(held[0]);

const passed: [boolean, boolean] = [true, true];
function clear(value: any): void { const inner = value; inner[1] = false; }
clear(passed);
console.log(passed[1]);

const read: [number, string] = [7, "seven"];
let at = 0;
at += 1;
console.log(read[at], read[1 - at]);
