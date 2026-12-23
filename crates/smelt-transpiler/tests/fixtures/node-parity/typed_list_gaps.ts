// A write past the end of a typed list. Node leaves empty slots, which read as `undefined`;
// a typed list holds its element type's default there (docs/null-and-undefined.md).
export {};

function put(xs: number[], index: number): string {
  xs[index] = 9;
  return `${xs.length} ${xs.join("|")}`;
}
console.log(put([1, 2], 1), put([1, 2], 2), put([1, 2], 4));

const words: string[] = ["a"];
words[3] = "d";
console.log(words.length, words[0], words[3], words.map((word) => word.length).join("|"));

const rows: number[][] = [];
rows[2] = [5];
console.log(rows.length, rows[2][0], rows.map((row) => row.length).join("|"));

// The list Hono's router builds: slot 0 is never written and never read.
const replacements: number[] = [];
let capture = 0;
for (const handler of [7, 8]) replacements[++capture] = handler;
console.log(replacements.length, replacements[1], replacements[2]);
