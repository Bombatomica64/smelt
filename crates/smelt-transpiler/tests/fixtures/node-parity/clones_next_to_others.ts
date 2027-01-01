interface Counter { bump(): void; readonly size: number }
function counter(): Counter { let n = 0; return { bump: () => { n += 1; }, get size() { return n; } }; }
interface Empty { name: string; value: null }
const empty: Empty = { name: "e", value: null };
interface Box { label: string; empty: Empty; readonly area: number }
const box: Box = { label: "b", empty, get area() { return 6; } };
const copy = structuredClone(box);
copy.empty.name = "changed";
console.log(copy, box.empty.name, copy.area, copy.empty.value);
const failure = new RangeError("far");
const again = structuredClone(failure);
console.log(again.message, again.name, again === failure, again instanceof RangeError);
const c = counter(); c.bump(); console.log(c.size);
