// A list made for one operation only: a write between the two is seen, whoever makes it.
const o: any = { xs: [1, 2, 3], rows: [[1], [2]] };
function grow(by: number): number { o.xs.push(by); return by; }

console.log((o.xs as number[]).indexOf(o.xs.push(4)));
console.log((o.xs as number[]).includes(grow(9)));
console.log((o.xs as number[]).join(String(o.xs.push(7))));
console.log((o.xs as number[]).lastIndexOf(o.xs.pop()));
console.log((o.rows as number[][]).join(String(o.rows[0].push(5))));
console.log((o.xs as number[]).join(' '), (o.rows as number[][]).join(' '));

// read again on every turn, with a write in each
let text = '';
for (let i = 0; i < 3; i++) {
  text += (o.xs as number[]).join('') + ';';
  o.xs.shift();
}
console.log(text, JSON.stringify(o));

// the objects of a list outlive it: what is inside them is the same as before
type Row = { tags: string[]; n: number };
type Marks = Record<string, number[]>;
const p: any = { rows: [{ tags: ['a'], n: 1 }], marks: [{ x: [1] }] };
function isRows(): boolean { const rows = p.rows as Row[]; return rows.includes({ tags: [], n: 0 }); }
function isMarks(): boolean { const marks = p.marks as Marks[]; return marks.includes({ x: [0] }); }
console.log(isRows(), isMarks());
const row = p.rows[0] as Row;
const marks = p.marks[0] as Marks;
row.tags.push('b');
marks.x.push(2);
p.rows[0].tags.push('c');
p.marks[0].x.push(3);
console.log(isRows(), isMarks(), row.tags.length, marks.x.length, JSON.stringify(p));

// a name between the list and its one use
function named(by: number): number {
  const xs = o.xs as number[];
  const at = o.xs.push(by);
  return xs.indexOf(at);
}
function quiet(): string {
  const xs = o.xs as number[];
  const sep = '-';
  return xs.join(sep);
}
o.xs = [1, 2, 3];
console.log(named(4), named(8), quiet());

// maps, unions, dictionaries and tuples that are compared, then read for good
type Either = { kind: 'l'; xs: number[] } | { kind: 'n'; n: number };
const held: any = { maps: [new Map([['k', [1]]])], opts: [[1], 'w'], eithers: [{ kind: 'l', xs: [1] }], sets: [new Set([1])], nest: [{ a: { x: [1] } }], pair: [[[1], 'p']] };
function maps(): boolean { const l = held.maps as Map<string, number[]>[]; return l.includes(new Map()); }
function opts(): boolean { const l = held.opts as (number[] | string)[]; return l.includes('w'); }
function eithers(): boolean { const l = held.eithers as Either[]; return l.includes({ kind: 'n', n: 1 }); }
function nest(): boolean { const l = held.nest as Record<string, Marks>[]; return l.includes({}); }
function pair(): boolean { const l = held.pair as [number[], string][]; return l.join() === ''; }
console.log(maps(), opts(), eithers(), nest(), pair());
const map = held.maps[0] as Map<string, number[]>; map.get('k')!.push(2); held.maps[0].get('k').push(3);
const w = held.opts[0] as number[] | string; if (typeof w !== 'string') w.push(2); held.opts[0].push(3);
const e = held.eithers[0] as Either; if (e.kind === 'l') { e.xs.push(2); held.eithers[0].xs.push(3); console.log(e.xs.length); }
const n = held.nest[0] as Record<string, Marks>; n.a.x.push(2); held.nest[0].a.x.push(3);
const t = held.pair[0] as [number[], string]; t[0].push(2); held.pair[0][0].push(3);
console.log(map.get('k')!.length, w.length, n.a.x.length, t[0].length, maps(), opts(), eithers(), nest(), pair());
console.log(JSON.stringify(held), held.maps[0].get('k').length);

// a function that was compared is the same one when it is called: its lists are the caller's
type Give = () => number[];
type Take = (list: number[]) => number[];
function calls(): void {
  const store: any = { xs: [1] };
  const f: any = { gives: [() => store.xs], takes: [(l: any) => l], recs: [{ run: () => store.xs, take: (l: any) => l }] };
  function gives(): string { const l = f.gives as Give[]; return String(l.length > 0); }
  function hasGive(g: any): boolean { const l = f.gives as Give[]; return l.includes(g as Give); }
  const other: Take = (l) => l;
  function takes(): boolean { const l = f.takes as Take[]; return l.includes(other); }
  function recs(): string { const l = f.recs as { run: Give; take: Take }[]; return l.join(); }
  console.log(gives(), takes(), recs(), hasGive(f.gives[0]));
  const give = f.gives[0] as Give; give().push(2); console.log(store.xs.length);
  const rec = f.recs[0] as { run: Give; take: Take }; rec.run().push(3); console.log(store.xs.length);
  const mine: number[] = [7]; rec.take(mine).push(8); (f.takes[0] as Take)(mine).push(9); console.log(mine);
  console.log(gives(), takes(), recs(), hasGive(give));
  give().push(4); rec.run().push(5); console.log(store.xs, rec.take(mine) === mine);
  const all = f.gives as Give[]; console.log(all.includes(give), all[0] === give); all[0]().push(6); console.log(store.xs.length);
}
calls();
