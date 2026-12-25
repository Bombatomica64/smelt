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
