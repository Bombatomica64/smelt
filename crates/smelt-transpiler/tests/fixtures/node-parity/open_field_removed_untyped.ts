// A named property of the signature's own type, taken out through a value without a static type.
class Bag {
  [key: string]: number;
  size = 1;
}

function drop(value: any, key: string): boolean {
  return delete value[key];
}
function pick(): string {
  return ["si", "ze"].join("");
}

const untyped = new Bag();
console.log(drop(untyped, pick()), untyped.size, JSON.stringify(untyped));

const reflected = new Bag();
console.log(Reflect.deleteProperty(reflected, pick()), reflected.size, Object.entries(reflected));
export {};
