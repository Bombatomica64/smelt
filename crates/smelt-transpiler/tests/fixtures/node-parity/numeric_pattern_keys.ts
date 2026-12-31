// A number is a key of an object pattern as `[0]` is: an item of a list or a
// tuple, an entry of a dictionary, a character, a member the type declares.
const xs = ["a", "b"], pair: [string, number] = ["p", 7];
const { 0: first, 1: second } = xs, { 0: name, 1: size } = pair;
console.log(first, second, name, size + 1);
const { 9: missing } = xs;
console.log(missing, missing ? "there" : "none");
const { 5: filled = "d" } = xs;
console.log(filled);
interface Codes { 200: string; 404: string }
const codes: Codes = { 200: "ok", 404: "gone" };
const { 200: ok, 404: gone } = codes;
console.log(ok, gone);
const byId: Record<number, string> = { 1: "one", 2: "two", 3: "three" };
const { 2: two, ...others } = byId;
console.log(two, others);
const { 0: head, ...rest } = ["h", "i", "j"];
console.log(head, rest);
function inner({ 1: b }: string[], { rows: { 0: row } }: { rows: number[][] }): string { return b + row.length; }
console.log(inner(xs, { rows: [[1, 2, 3]] }));
let kept = "";
({ 1: kept } = xs);
console.log(kept);
const { 0x1: hex, 1.0: same, [0]: computed } = pair;
console.log(hex, same, computed.toUpperCase());
const { 0: letter } = "word";
console.log(letter);
