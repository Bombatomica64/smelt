// `String.fromCharCode` / `fromCodePoint` with any number of arguments, spread
// or not, and strings built from them one unit at a time.
function units(text: string): string {
  const shown: string[] = [];
  for (let i = 0; i < text.length; i++) shown.push(text.charCodeAt(i).toString(16));
  return shown.join(" ") + "|" + text.length;
}
const code = (n: number): string => String.fromCharCode(n);

console.log(units(String.fromCharCode()), units(code(65)), units(String.fromCharCode(65, 66, 67)));
// ToUint16: wraps, truncates toward zero, and has no NaN or infinity.
for (const n of [65536 + 65, 131071, -1, -65535, 65.9, -0.5, -1.5, NaN, Infinity, -Infinity, 2 ** 40 + 7, 1e300, 65536])
  console.log(n, units(code(n)));
console.log(units(String.fromCharCode(65537, 65.5, -1)));

// Halves of a pair, alone and joined by two appends.
const high = code(0xd83d);
const low = code(0xde00);
console.log(units(high), units(low), units(high + low), high + low === "😀");
let built = "";
built += String.fromCharCode(0xd83d);
const half = built;
built += String.fromCharCode(0xde00);
console.log(units(half), units(built), built);
built += low;
built += high;
console.log(units(built), built.isWellFormed(), built.toWellFormed().length);

class Buffer {
  text = "";
  push(n: number): void {
    this.text += String.fromCharCode(n);
  }
}
const buffer = new Buffer();
for (const n of [0xd83d, 0xde00, 0x41, 0x1f600]) buffer.push(n);
console.log(units(buffer.text));

// Spreads: alone, beside other arguments, twice, and empty.
const xs = [72, 105];
const none: number[] = [];
console.log(String.fromCharCode(...xs), String.fromCharCode(...none) === "");
console.log(String.fromCharCode(33, ...xs, 63), String.fromCharCode(...xs, ...xs), String.fromCharCode(...none, 65));
console.log(String.fromCharCode(...new Uint8Array([79, 75])), units(String.fromCharCode(0xd83d, ...[0xde00])));
console.log(String.fromCodePoint(0x1f600, 65), String.fromCodePoint(65, ...[0x1f601, 66]), String.fromCodePoint() === "");

// Arguments run once, in order, and are read as numbers.
let calls = "";
const next = (n: number): number => {
  calls += n + ",";
  return 64 + n;
};
console.log(String.fromCharCode(next(1), ...[next(2)], next(3)), calls);
const loose: any = "66";
console.log(String.fromCharCode(loose, true as any));

// Codes appended wherever a text can live, and codes at the front.
let trail = "";
function hop(n: number): void {
  trail += String.fromCharCode(n, n + 1);
}
hop(97);
hop(65535);
function catches(): string {
  let caught = "";
  const catchUnit = (n: number): void => {
    caught += String.fromCharCode(n);
    caught = String.fromCharCode(n + 1) + caught;
  };
  catchUnit(98);
  catchUnit(0xddff);
  return caught;
}
let both = "";
for (let i = 0; i < 3; i++) both = String.fromCharCode(48 + i) + both + String.fromCharCode(65 + i) + String.fromCharCode(97 + i);
console.log(units(trail), units(catches()), both);
