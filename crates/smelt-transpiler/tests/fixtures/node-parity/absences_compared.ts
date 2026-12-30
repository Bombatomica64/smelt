// Every pair of absences two compared values may have, under each equality: a
// value that is always there, one that may be `undefined`, one that may be
// `null`, and one that may be either.
type U = number | undefined;
type N = number | null;
type B = number | null | undefined;
type Text = string | null | undefined;
interface Row { id: number }
type Rows = Row | null | undefined;

function show(name: string, answers: boolean[]): void {
  console.log(name, answers.map((answer) => (answer ? "T" : "-")).join(""));
}

function uu(a: U, b: U): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function un(a: U, b: N): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function nn(a: N, b: N): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function bu(a: B, b: U): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function ub(a: U, b: B): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function bn(a: B, b: N): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function nb(a: N, b: B): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function bb(a: B, b: B): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function bp(a: B, b: number): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }
function pb(a: number, b: B): boolean[] { return [a === b, a !== b, a == b, a != b, Object.is(a, b)]; }

const undefinedOr: U[] = [undefined, 0, NaN];
const nullOr: N[] = [null, 0, NaN];
const either: B[] = [undefined, null, 0, NaN];
const present: number[] = [0, NaN];

for (const a of undefinedOr) for (const b of undefinedOr) show(`uu ${a} ${b}`, uu(a, b));
for (const a of undefinedOr) for (const b of nullOr) show(`un ${a} ${b}`, un(a, b));
for (const a of nullOr) for (const b of nullOr) show(`nn ${a} ${b}`, nn(a, b));
for (const a of either) for (const b of undefinedOr) show(`bu ${a} ${b}`, bu(a, b).concat(ub(b, a)));
for (const a of either) for (const b of nullOr) show(`bn ${a} ${b}`, bn(a, b).concat(nb(b, a)));
for (const a of either) for (const b of either) show(`bb ${a} ${b}`, bb(a, b));
for (const a of either) for (const b of present) show(`bp ${a} ${b}`, bp(a, b).concat(pb(b, a)));

// The same where the values are text, and where they are objects.
function texts(a: Text, b: string | null, c: string): boolean[] {
  return [a === b, a == b, Object.is(a, b), b === a, a === c, a == c, Object.is(a, c), c === a];
}
for (const a of [undefined, null, "", "x"] as Text[]) {
  for (const b of [null, "x"] as (string | null)[]) show(`text ${a} ${b}`, texts(a, b, "x"));
}
function rows(a: Rows, b: Row | null, c: Row): boolean[] {
  return [a === b, a == b, Object.is(a, b), b === a, a === c, a == c, Object.is(a, c), c === a];
}
const row: Row = { id: 1 };
for (const a of [undefined, null, row, { id: 1 }] as Rows[]) {
  for (const b of [null, row] as (Row | null)[]) show(`row ${a?.id} ${b?.id}`, rows(a, b, row));
}
export {};
