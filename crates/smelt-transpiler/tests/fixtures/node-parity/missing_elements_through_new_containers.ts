// A new container holds the very lists it was made with: an element that is not
// there, put in one of them, is found in the list they came from.

function inAList<T>(rows: T[][], items: T[]): string {
  const made = [rows[0]!];
  made[0]!.push(items[items.length] as T);
  let said = "";
  for (const item of rows[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}

function inACopy<T>(rows: T[][], items: T[]): string {
  const made = rows.slice();
  made[0]!.push(items[items.length] as T);
  let said = "";
  for (const item of rows[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}

function inATuple<T>(rows: T[][], items: T[]): string {
  const made: [T[], number] = [rows[0]!, 1];
  made[0].push(items[items.length] as T);
  let said = "";
  for (const item of rows[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}

function inARecord<T>(rows: T[][], items: T[]): string {
  const made = { row: rows[0]! };
  made.row.push(items[items.length] as T);
  let said = "";
  for (const item of rows[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}

function byACallback<T>(rows: T[][], items: T[]): string {
  const row = rows[0]!;
  const made = [0].map(() => row);
  made[0]!.push(items[items.length] as T);
  let said = "";
  for (const item of row) said += item === undefined ? "absent " : "there ";
  return said;
}

console.log(inAList([["a"]], ["a"]), inAList([[{ id: 1 }]], []));
console.log(inACopy([["a"]], ["a"]), inACopy([[{ id: 1 }]], []));
console.log(inATuple([["a"]], ["a"]), inATuple([[{ id: 1 }]], []));
console.log(inARecord([["a"]], ["a"]), inARecord([[{ id: 1 }]], []));
console.log(byACallback([["a"]], ["a"]), byACallback([[{ id: 1 }]], []));
