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

// a function compared first and called later writes the array it is given
type Grow = (list: number[]) => void;
const f: any = { fns: [(list: any) => { list.push(9); }], recs: [{ run: (list: any) => { list.push(8); } }] };
function isFn(g: Grow): boolean { const l = f.fns as Grow[]; return l.includes(g); }
const grown = f.fns[0] as Grow;
const mine: number[] = [1];
console.log(isFn(grown)); grown(mine); console.log(isFn(grown), mine);
function runs(): string { const l = f.recs as { run: Grow }[]; return l.join(); }
console.log(runs()); (f.recs[0] as { run: Grow }).run(mine); console.log(runs(), mine);
