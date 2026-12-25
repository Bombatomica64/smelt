interface Item { id: number; label?: string }
interface Late { name: string; items?: Item[] }
function plain(): Late { return { name: "n", items: [{ id: 1 }] }; }
function asserted(): Late { return { name: "n", items: [{ id: 1 }] } as Late; }
function whole(): Late { return { name: "n", items: [{ id: 1, label: "l" }] } as Late; }
function direct(): Item[] { return [{ id: 1 }] as Item[]; }
console.log(plain(), asserted(), whole(), direct());
const listed = [{ id: 2 } as Item, { id: 3, label: "three" } satisfies Item];
console.log(listed.map((item) => item.label ?? "none").join());
console.log(JSON.stringify([plain(), asserted(), whole()].map((late) => late.items?.length)));
