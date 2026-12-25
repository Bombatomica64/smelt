type Entry = [(number | string)[], Record<string, number>] | [(number | string)[]];
const table: Record<string, Entry[]> = {};
function add(path: string, at: number, names: Record<string, number>): void {
  if (table[path]) {
    table[path][0][1] = { ...table[path][0][1], ...names };
  } else {
    table[path] = [[[], names]];
  }
  if (table[path][0][0].findIndex((j) => j === at) === -1) table[path][0][0].push(at);
}
add("/a", 1, { x: 1 });
const first = table["/a"][0];
add("/a", 2, { y: 2 });
add("/a", 2, { z: 3 });
add("/b", 7, {});
console.log(JSON.stringify(table), first === table["/a"][0], first[0].length, Object.keys(first[1] ?? {}).join());
for (const path in table) {
  for (const entry of table[path]) console.log(path, entry[0].join("+"), entry[1] ? Object.values(entry[1]).join() : "none");
}
const lone: Entry = [["s"]];
table["/c"] = [lone];
lone[0].push(4);
lone[0] = ["t"];
console.log(table["/c"][0][0], table["/c"][0].length, table["/c"][0][1]);
