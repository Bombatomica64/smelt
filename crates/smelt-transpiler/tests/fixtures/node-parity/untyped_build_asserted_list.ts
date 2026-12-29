export {};
type Plain = { size: number };
function read(raw: unknown): Plain[] { return raw as Plain[]; }
const raw: unknown = [{ id: 1, size: 2 }, { size: 3, id: 4 }];
const rows = read(raw);
rows[0].size = 9;
console.log(JSON.stringify(rows), JSON.stringify(raw), rows[1] === (raw as unknown[])[1]);
for (const row of rows) console.log(Object.keys(row).join());
