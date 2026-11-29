// A union whose arms share the object tag but differ in their value types
// (`Record<string, number> | Record<string, string>`) recovers an erased value
// into the arm its values belong to, and a tuple union whose arms differ only
// in such an element does the same (Hono's RegExpRouter match result).
type Indexes = Record<string, number>;
type Params = Record<string, string>;
type Row = [string, Indexes] | [string, Params];
function rows(numeric: boolean): Row[] {
  const erased: any = numeric ? [['label', { id: 1 }]] : [['label', { id: 'a' }]];
  return erased;
}
for (const numeric of [true, false]) {
  const [row] = rows(numeric);
  const second = row[1];
  console.log(Object.values(second).map(item => typeof item).join(','), JSON.stringify(row));
}
function cell(value: any): string | Indexes | Params {
  return value;
}
for (const raw of ['s', { n: 2 }, { s: 't' }, {}]) {
  const value = cell(raw);
  if (typeof value === 'string') {
    console.log('string', value);
  } else {
    console.log(Object.values(value).map(item => typeof item).join(',') || 'empty');
  }
}
const lists: any[] = [[1, 2], ['a', 'b']];
function list(value: any): number[] | string[] {
  return value;
}
for (const raw of lists) {
  const value = list(raw);
  console.log(value.map((item: number | string) => typeof item).join(','));
}
