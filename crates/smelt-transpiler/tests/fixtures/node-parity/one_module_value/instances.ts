class Box { items: number[] = []; add(n: number) { this.items.push(n); return this; } }
const box = new Box();
const uses = { box: () => box, size: () => box.items.length };
function fill() { return uses.box().add(1); }
fill(); uses.box().add(2); box.add(3);
console.log(uses.size(), fill() === box, box.items.length);
const settings: Record<string, unknown> = { tags: ['a'], depth: { n: 1 } };
const read = [(k: string) => settings[k]];
function tags() { return read[0]('tags') as string[]; }
settings.extra = 1;
console.log(Object.keys(settings).length, read[0]('tags') === settings.tags, tags().length);
