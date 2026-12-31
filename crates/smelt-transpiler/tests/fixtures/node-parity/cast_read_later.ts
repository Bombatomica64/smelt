// A `const` that holds a cast. The cast does nothing, so a value of another type
// matters only when a read of the variable that needs the type runs.
type Row = Record<string, any>;
const shown: string[] = [];
const take = (text: string): number => { shown.push("took"); return text.length; };

function label(row: Row): string {
  const name = row.name as string;
  const size = row.size as number;
  if (row.name === null || row.name === undefined) return "none";
  return name.toUpperCase() + ":" + size * 2;
}

function pick(row: Row, wanted: boolean): string {
  const text = row.text as string;
  const show = () => text + "!";
  if (!wanted) return "skipped";
  return show();
}

function later(row: Row): number {
  const text = row.text as string;
  if (typeof row.text !== "string") return -1;
  return take(text) + take(text);
}

function looped(row: Row, times: number): number {
  const text = row.text as string;
  const size = row.size as number;
  let sum = 0;
  for (let i = 0; i < times; i++) sum += take(text) + twice(size);
  return sum;
}
function twice(value: number): number { return value * 2; }

function tried(row: Row): string {
  const text = row.text as string;
  try {
    shown.push("before");
    return text.trim();
  } catch {
    return "caught";
  } finally {
    shown.push("after");
  }
}

// `check` throws before anything reads `text`.
function checked(row: Row): string {
  const text = row.text as string;
  check(row);
  return text.trim();
}
function check(row: Row): void { if (row.text === null) throw new Error("no text"); }

function chosen(row: Row, first: boolean): string {
  const text = row.text as string;
  if (first) return text.slice(1);
  else if (row.text === null) return "null";
  return text.slice(2);
}

const attempt = (run: () => unknown): void => {
  try { console.log(run()); } catch (error) { console.log((error as Error).message); }
};
const rows: Row[] = [{ name: "a", text: " abc", size: 3 }, { name: null, text: null, size: null }, {}];
for (const row of rows) {
  attempt(() => label(row));
  attempt(() => pick(row, false));
  attempt(() => later(row));
  attempt(() => looped(row, 0));
  attempt(() => tried(row));
  attempt(() => chosen(row, false));
}
attempt(() => pick(rows[0], true));
attempt(() => looped(rows[0], 3));
attempt(() => checked(rows[0]));
attempt(() => checked(rows[1]));
attempt(() => chosen(rows[0], true));
const held = rows[1].text as string;
if (rows[1].text !== null) console.log(held.trim());
console.log(shown.join());

// The same off a value of type `any`, and an element of a list of them.
function labelAny(row: any): string {
  const name = row.name as string;
  const size = row.size as number;
  if (row.name === null || row.name === undefined) return "none";
  return name.toUpperCase() + ":" + (size * 2);
}
function pickAny(row: any, wanted: boolean): string {
  const text = row.text as string;
  const show = () => text + "!";
  if (!wanted) return "skipped";
  return show();
}
function laterAny(row: any): number {
  const s = row.s as string;
  if (typeof row.s !== "string") return -1;
  return take(s) + take(s);
}
console.log(labelAny({ name: "a", size: 3 }), labelAny({ name: null }), labelAny({}));
console.log(pickAny({ text: null }, false), pickAny({}, false), pickAny({ text: "t" }, true));
console.log(laterAny({ s: "abc" }), laterAny({ s: null }), laterAny({}), laterAny({ s: 5 }));
function first(rows: any[]): string {
  const text = rows[0] as string;
  if (rows.length === 0) return "empty";
  return text.trim();
}
console.log(first([]), first([" a "]));
