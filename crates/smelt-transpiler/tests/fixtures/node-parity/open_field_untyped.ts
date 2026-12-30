// A value without a static type may write a named property of the signature's own type.
class Bag {
  [key: string]: number;
  size = 1;
  depth = 2;
}

function put(target: any, key: string, value: unknown): void {
  target[key] = value;
}

const computed = new Bag();
put(computed, "si" + "ze", "text");
console.log(computed.size, computed.depth, computed);

const named = new Bag();
(named as any).size = "literal";
console.log(named.size, named);

const merged = new Bag();
Object.assign(merged, JSON.parse('{"size":"json"}'));
console.log(merged.size, merged);

const reflected = new Bag();
console.log(Reflect.set(reflected, ["size"][0]!, "set"), reflected.size, reflected);
export {};
