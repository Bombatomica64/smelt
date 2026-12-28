// What a function owns: the list and the question answer alike.
class Held { run(): void {} static make(): number { return 1; } arrow = (): number => 1; }
function declared(a: number, b: number): number { return a + b; }
const arrow = (x: number): number => x;
const expression = function (x: number): number { return x; };
const tagged: any = (x: number): number => x;
tagged.extra = 1;
tagged.missing = undefined;
const object = { method(): number { return 1; } };
const asked = ["length", "name", "prototype", "extra", "missing", "call", "toString", "nope"];
class Digits { static "01" = 1; static "+1" = 2; static 10 = 3; static 2 = 4; }
console.log(Object.getOwnPropertyNames(Digits).filter((name) => /\d/.test(name)));
console.log(Object.hasOwn(declared, "name"), Object.hasOwn(declared, "length"), Object.hasOwn(declared, "prototype"), Object.hasOwn(declared, "call"));
console.log(Object.hasOwn(arrow, "name"), Object.hasOwn(arrow, "length"), Object.hasOwn(arrow, "prototype"), Object.hasOwn(arrow, "nope"));
console.log(Object.hasOwn(expression, "prototype"), Object.hasOwn(object.method, "prototype"), Object.hasOwn(object.method, "name"));
console.log(Object.hasOwn(tagged, "extra"), Object.hasOwn(tagged, "missing"), Object.hasOwn(tagged, "prototype"), tagged.hasOwnProperty("extra"));
console.log("name" in declared, "prototype" in declared, "prototype" in arrow, "call" in arrow, "nope" in arrow, "extra" in tagged);
console.log(declared.hasOwnProperty("length"), Object.prototype.hasOwnProperty.call(arrow, "length"));
const values: [string, any][] = [["declared", declared], ["arrow", arrow], ["expression", expression], ["tagged", tagged], ["method", object.method], ["class method", new Held().run], ["field", new Held().arrow], ["static", Held.make], ["Array.isArray", Array.isArray], ["Math.max", Math.max], ["push", Array.prototype.push], ["parseInt", parseInt]];
for (const [label, value] of values) {
  const names = Object.getOwnPropertyNames(value);
  const owned = asked.filter((key) => Object.hasOwn(value, key));
  console.log(label, names.join(), owned.join(), asked.filter((key) => key in value).join(), owned.every((key) => names.includes(key)));
}
declared.prototype; const keyed = "na" + "me"; console.log(Object.hasOwn(declared, keyed), keyed in declared);
export {};
