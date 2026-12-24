// A list of records at a list of dictionaries: each element stays the caller's object.
const rows: { a: number }[] = [{ a: 1 }, { a: 2 }];
const more: { a: number }[] = [{ a: 3 }];

function double(items: Record<string, number>[]): void {
  for (const item of items) {
    for (const key of Object.keys(item)) item[key] *= 2;
    item.seen = 1;
  }
}

double(rows);
console.log(rows.map((row) => row.a).join(), JSON.stringify(rows));
double([...rows, ...more]);
console.log(rows.map((row) => row.a).join(), JSON.stringify(more));

// A spread of records and dictionaries holds both as they are.
const tables: Record<string, number>[] = [{ b: 5 }];
const all: Record<string, number>[] = [...rows, ...tables];
all[0].a = 40;
all[2].b = 6;
console.log(rows[0].a, all[0] === rows[0], tables[0].b, all.length);

// A dictionary with literal keys keeps its value type at a generic callee.
function invert<K extends PropertyKey, V extends PropertyKey>(obj: Record<K, V>): Record<V, K> {
  const result = {} as Record<V, K>;
  const keys = Object.keys(obj) as K[];
  for (let i = 0; i < keys.length; i++) result[obj[keys[i]]] = keys[i];
  return result;
}
console.log(JSON.stringify(invert({ a: "x", b: "y" })), JSON.stringify(invert({ a: 1, b: 2 })));
