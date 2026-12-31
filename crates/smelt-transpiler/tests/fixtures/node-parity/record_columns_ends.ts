// Reads of a list stored by field at its ends, and past them.
/** @columns */
interface Row { at: number; price: number | undefined; kind: "in" | "out" | 7; tags: string[]; owner: Owner; note: string }
interface Owner { name: string; visits: number }
const owner: Owner = { name: "ann", visits: 0 };
const rows: Row[] = [];
for (let i = 0; i < 6; i++) rows.push({ at: i, price: i % 2 ? i * 1.5 : undefined, kind: i === 3 ? 7 : i % 2 ? "in" : "out", tags: [`t${i}`], owner, note: `n${i}` });
let sum = 0;
for (const one of rows) sum += one.price ?? 0;
let last = 0;
for (const one of rows) last = Math.max(last, one.at);
console.log(sum, last);
const at = rows.length - 7;
try { console.log(rows[6].note); } catch (error) { console.log((error as Error).message); }
try { console.log(rows[at].note); } catch (error) { console.log((error as Error).message); }
// What a field holds is the same object as elsewhere.
console.log(rows[5].owner.name, rows[0].tags[0], rows[3].kind, rows[1].kind, rows[0].price, rows[1].price);
// The third parameter of a callback, and a function that keeps an element.
rows.forEach((one, i, all) => { if (i > 3) console.log(one.note, all.length, all[0].note); });
