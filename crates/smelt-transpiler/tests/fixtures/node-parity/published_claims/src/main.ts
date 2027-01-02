// Declarations that say something else than the code does. A use that takes any value
// reads what Node reads, and one that needs the declared type throws.
import { Box, count, later, laterRows, limit, maybe, names, pair, rows, wide } from "claims";

function tried(name: string, read: () => unknown): void {
  try {
    console.log(name, read());
  } catch (error) {
    console.log(name, error instanceof TypeError, String(error));
  }
}

const good: any = { rows: [1, 2], width: 3, made: "m" };
const bad: any = { rows: "abc", width: "w", made: 5 };

console.log("any use", count(true), wide(bad), typeof maybe(true), wide({}) ?? "none", limit);
tried("count right", () => count(false) + 1);
tried("count", () => count(true) + 1);
tried("names right", () => names(false).length);
tried("names", () => names(true).length);
tried("maybe right", () => maybe(false).length);
tried("maybe", () => maybe(true).length);
tried("limit", () => limit * 2);
tried("rows right", () => rows(good).length);
tried("rows", () => rows(bad).length);
tried("wide right", () => wide(good) + 1);
tried("wide", () => wide(bad) + 1);
tried("made right", () => Box.made(good).length);
tried("made", () => Box.made(bad).length);
tried("width right", () => new Box(good).width + 1);
tried("width", () => new Box(bad).width + 1);
tried("text", () => new Box(good).text() + 1);

rows(good).push(3);
console.log(good.rows);

// The object is the package's own, and what it holds is what it holds.
const first = pair();
console.log(first.left + 1, first.right + 1, first.items[0] + 1, first.items[1] + 1);
first.left = 7;
first.items.push(9);
console.log(pair() === first, JSON.stringify(pair()));

async function run(): Promise<void> {
  console.log((await later(good)) + 1, (await laterRows(good)).length);
  for (const read of [async () => (await later(bad)) + 1, async () => (await laterRows(bad)).length]) {
    try {
      console.log(await read());
    } catch (error) {
      console.log(error instanceof TypeError, String(error));
    }
  }
}
void run();
