// `in` with a key that is known, asked of an instance of a class.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
}
function put(target: any, key: string, value: any): void {
  target[key] = value;
}

// A property no type declares is asked of the object, also by a key that is known.
class Point {
  x = 1;
  far(): boolean {
    return "extra" in this;
  }
}
class Deep extends Point {
  y = 2;
}
const point = new Point();
const deep: Point = new Deep();
console.log("extra" in point, "far" in point, "toString" in point, point.far(), Reflect.has(point, "extra"));
put(point, "extra", 1);
put(deep, "extra", undefined);
const narrow: Holder<number> = new Holder<number>(1);
const wides: Holder<unknown>[] = [narrow];
const wide = wides[0];
put(wide, "extra", 2);
console.log("extra" in point, "extra" in deep, "y" in deep, "y" in point, point.far(), Reflect.has(point, "extra"));
console.log("extra" in narrow, "extra" in wide, Object.keys(narrow).join());
delete (point as any).extra;
delete (wide as any).extra;
console.log("extra" in point, "extra" in narrow, "extra" in wide, Object.hasOwn(point, "extra"));

// A key that only a subclass declares.
class Token {
  kind: string[] | "*" = "*";
  far?: number;
}
class Wide extends Token {
  far = 4;
  near(): number {
    return 1;
  }
}
const token = new Token();
console.log("near" in token, "kind" in token);
const tokens: Token[] = [token, new Wide()];
console.log(tokens.map((one) => "near" in one).join(), tokens.map((one) => "far" in one).join());
