function counts(...given: unknown[]): number { return given.length; }
type Say = (text: string, times?: number) => string | number;

// A descriptor changes the property that is there, and says nothing of the rest.
class Field { chant: Say = (text, times) => text + "/" + String(times); mark = 1; }
const loose: unknown[] = [];
const one = new Field();
loose.push(one);
Object.defineProperty(one, "chant", { value: counts, writable: true });
console.log(one.chant("a"), one.chant.name, Object.keys(one).join());
Object.defineProperty(one, "chant", { enumerable: true });
console.log(one.chant("a"));
const plain: any = { mark: 1 };
Object.defineProperty(plain, "mark", { value: 7 });
Object.defineProperty(plain, "hidden", { value: 8 });
console.log(plain.mark, Object.keys(plain).join(), loose.length);
export {};
