// `delete xs[i]` empties the slot under every name and keeps the length.
const xs: number[] = [1, 2, 3];
const same = xs;
console.log(delete xs[1], xs.length, same[1], xs[1] === undefined);
console.log(xs[0], xs[2], JSON.stringify(same), xs.join("-"));
xs[1] = 7;
console.log(same.join());
console.log(delete xs[9], delete xs[-1], delete xs[0.5], xs.length, xs.join());
const opt: (string | undefined)[] = ["a", "b"];
delete opt[0];
console.log(opt[0], opt.length, opt[0] === undefined);
const mixed: (string | number | undefined)[] = ["a", 1];
delete mixed[1];
console.log(mixed[0], mixed[1], mixed.length);
const loose: unknown[] = [1, "b", null];
const view = loose;
delete loose[1];
console.log(view[1], view[2], view.length);
class Box { items: number[] = [4, 5]; nested: { deep: number[] } = { deep: [6, 7] }; clear(at: number): boolean { return delete this.items[at]; } }
const box = new Box();
const items = box.items;
console.log(box.clear(0), items[0], items[1]);
delete box.nested.deep[1];
console.log(box.nested.deep[1], box.nested.deep.length);
function drop(list: number[], at: number): void { delete list[at]; }
drop(items, 1);
console.log(items[1], items.length);
const every: number[] = [1, 2];
for (const key in every) delete every[key];
console.log(every[0], every[1], every.length);
function clearFirst<T>(list: T[]): T | undefined { delete list[0]; return list[0]; }
const generic: number[] = [8, 9];
console.log(clearFirst(generic), generic[0], generic[1]);
const p: [number, number] = [1, 2];
const q = p;
delete (p as number[])[1];
console.log(q[1], q.length);
const pair: [string, number?] = ["k", 3];
const other = pair;
delete pair[1];
console.log(other[1], other[0]);
