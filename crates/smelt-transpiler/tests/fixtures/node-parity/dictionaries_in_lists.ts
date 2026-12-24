// A literal kept as a dictionary, spread into a list of records.
type Row = { hits: number };
const counts = { hits: 1 };
for (const key in counts) console.log(key);
const held = [counts];
const hits: Row[] = [{ hits: 2 }];
const both: Row[] = [...held, ...hits];
both[0].hits = 5;
both[1].hits = 6;
console.log(counts.hits, hits[0].hits, both[0] === counts, both.length);
