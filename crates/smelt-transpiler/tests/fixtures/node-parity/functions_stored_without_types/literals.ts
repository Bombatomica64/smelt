function counts(...given: unknown[]): number { return given.length; }
type Say = (text: string, times?: number) => string | number;

// A literal stores into the property of its name, whatever type it is made for.
class Field { voice: Say = (text, times) => text + "/" + String(times); mark = 1; }
interface Voiced { voice: Say }
const via = (field: Field): string | number => field.voice("a");
const made: Field = { voice: counts, mark: 2 };
console.log(via(new Field()), via(made), made.voice.name, made.voice.length);
const voiced: Voiced = { voice: counts };
console.log(voiced.voice("a"), voiced.voice.name);
function swap(object: Voiced): void { object.voice = counts; }
const one = new Field();
swap(one);
console.log(via(one), one.voice.name);
export {};
