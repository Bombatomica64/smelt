// Elements of one type: objects are written in place, a missing one throws when it is needed.
function attempt(label: string, f: () => unknown): void {
  try { console.log(label, f()); } catch (e) { console.log(label, e instanceof TypeError ? "TypeError" : "other"); }
}
interface Point { x: number; tags: string[] }
const line: [Point, Point] = [{ x: 1, tags: [] }, { x: 2, tags: ["b"] }];
const line2 = line;
line[0] = { x: 5, tags: ["n"] };
line[0].x += 1; line[1].tags.push("c"); line[1].x = 9;
console.log(line2[0].x, line2[1].tags.join(), line2);
const grid: [[number, number], [number, number]] = [[1, 2], [3, 4]];
const row = grid[1];
grid[1][0] = 30; grid[0] = [7, 8];
console.log(row[0], grid[0][1], JSON.stringify(grid));
const words: [string, string] = ["a", "b"];
const w2 = words;
words[1] += "!";
words.pop();
console.log(w2[0] + "x", w2.length as number);
attempt("word", () => w2[1]);
attempt("word use", () => w2[1].toUpperCase());
attempt("word len", () => w2[1].length);
attempt("word same", () => w2[1] === undefined);
const nums: [number, number] = [1, 2];
const n2 = nums;
nums.pop();
attempt("num", () => n2[1]);
attempt("num use", () => n2[1].toFixed(1));
attempt("num sum", () => n2[1] + 1);
attempt("num pattern", () => { const [, b] = n2; return b.toFixed(1); });
const flags: [boolean, boolean] = [true, false];
const f2 = flags;
flags[1] = true;
if (f2[1]) console.log("flag", f2[0] && !f2[1]);
const fs: [() => number, () => number] = [() => 1, () => 2];
const fs2 = fs;
fs[0] = () => 10;
console.log(fs2[0]() + fs2[1]());
