function counts(...given: unknown[]): number { return given.length; }
type Say = (text: string, times?: number) => string | number;

// `one.hum = said.hum`, where nothing says what `said` holds, is not the field
// getting its own value again.
class Field { hum: Say = (text, times) => text + "/" + String(times); }
const held: Say[] = [counts];
const via = (field: Field): string | number => field.hum("a");
function copy(field: Field, said: Record<string, any>): void { Object.assign(field, said); }
const said: Record<string, any> = {};
said[["h", "um"].join("")] = counts;
const one = new Field();
console.log(held.length, via(one));
copy(one, said);
console.log(via(one), one.hum.name, one.hum.length);
export {};
