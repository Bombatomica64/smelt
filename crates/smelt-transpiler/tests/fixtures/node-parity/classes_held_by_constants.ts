// A `const` that holds the class a call makes is that class in every function.
export function make(n: number) { return class Box { static size = n; v = n; }; }
export const A = make(1);
export function later() { return new A().v + A.size; }
console.log(later());
const B = make(2);
const later2 = (): string => `${new B().v} ${B.size} ${new B() instanceof A} ${B === A}`;
console.log(later2());

// A type of the same name is another thing.
type Settings = { level: number };
const Settings = ((level: number) => class Settings { level = level; })(3);
const kept: Settings = { level: 4 };
function read(settings: Settings): number { return settings.level + new Settings().level; }
console.log(read(kept));

// It prints as what it is.
class Base { static kind = "k"; b = 1; }
function sized(n: number) { return class Box extends Base { static size = n; v = n; }; }
function plain() { return class { static q = 1; }; }
const Sized = sized(1);
console.log(Sized, [sized(2)], { Sized });
console.log(plain(), new Sized());
Sized.size = 5;
console.log(Sized);
