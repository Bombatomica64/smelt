function counts(...given: unknown[]): number { return given.length; }
type Say = (text: string, times?: number) => string | number;

// `Object.assign` names no field of the object it writes.
class Field { say: Say = (text, times) => text + "/" + String(times); }
class Below extends Field { mark = 1; }
const held: Say[] = [counts];
const via = (field: Field): string | number => field.say("a");
const one = new Field();
console.log(held[0]!("a"), via(one), one.say.name, one.say.length);
Object.assign(one, { say: counts });
console.log(via(one), one.say.name, one.say.length);
const below = new Below();
Object.assign(below, { say: counts });
console.log(via(below), via(new Below()));
export {};
