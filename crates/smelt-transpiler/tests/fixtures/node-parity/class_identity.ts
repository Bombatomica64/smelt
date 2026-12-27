import * as a from "./class_identity/a.ts";
import * as b from "./class_identity/b.ts";

// Two modules, each with its own `Order` and a subclass of it.
const all: unknown[] = [new a.Order(1), new b.Order("n"), new a.Rush(2, true), new b.Rush("r"), { id: 3 }];
for (const value of all) {
  console.log(value instanceof a.Order, value instanceof b.Order, value instanceof a.Rush, value instanceof b.Rush);
  if (a.isOrder(value)) console.log(value.who(), value.id);
  else if (b.isOrder(value)) console.log(value.who(), value.name);
}

// The name is only what is printed.
const plain = new b.Order("p");
const rush: a.Order = new a.Rush(4, false);
console.log(all[0], all[1], all[2], all[3]);
console.log(plain, [plain], { plain }, String(plain), JSON.stringify(plain));
console.log(plain.constructor.name, rush.constructor.name, a.Order.name, b.Order.name, b.Rush.name);

// Prototypes, constructors, and classes as keys.
const proto = (value: unknown): unknown => Object.getPrototypeOf(value);
console.log(proto(all[0]) === proto(all[1]), proto(all[0]) === proto(new a.Order(5)));
console.log(proto(proto(all[2])) === proto(all[0]), proto(proto(all[3])) === proto(all[0]));
const ctor = (value: any): any => value.constructor;
console.log(ctor(all[0]) === ctor(all[1]), ctor(all[0]) === a.Order, ctor(all[1]) === b.Order);
console.log(ctor(all[0]).name, ctor(all[1]).name, ctor(all[3]).name);
const registry = new Map<unknown, string>([[a.Order, "A"], [b.Order, "B"]]);
console.log(registry.size, registry.get(b.Order), registry.get(a.Order));
const again: any = new (ctor(all[1]))("again");
console.log(again instanceof b.Order, again instanceof a.Order, again.who());

// Errors of one name.
const failures = [
  () => { throw new a.Bad(1); },
  () => { throw new b.Bad("w"); },
  () => { throw new b.Plain("p"); },
];
for (const fail of failures) {
  try {
    fail();
  } catch (error) {
    console.log(error instanceof a.Bad, error instanceof b.Bad, error instanceof a.Plain, error instanceof b.Plain);
    if (error instanceof a.Bad) console.log(error.code, error.message);
    if (error instanceof b.Bad) console.log(error.why, error.message);
    if (error instanceof Error) console.log(error.name, String(error), error.constructor.name);
  }
}

// A class of the program with the name of a built-in one.
const maps: unknown[] = [new a.Map("m"), new Map([[1, 2]])];
console.log(maps.map((value) => value instanceof a.Map).join(), maps.map((value) => value instanceof Map).join());

// Private classes of one name in two blocks of a namespace.
namespace Kinds {
  class Private { constructor(public size: number) {} }
  export const first = (): unknown => new Private(2);
}
namespace Kinds {
  class Private { constructor(public text: string) {} }
  export const second = (): unknown => new Private("q");
  export const isSecond = (value: unknown): boolean => value instanceof Private;
}
console.log(Kinds.isSecond(Kinds.first()), Kinds.isSecond(Kinds.second()), Kinds.first(), Kinds.second());

// A class of the module beside a class expression and local classes.
class Item { constructor(public id: number) {} }
const Other = class Item { constructor(public id: number) {} };
function local(id: number): object {
  class Item { constructor(public id: number) {} }
  return new Item(id);
}
const items: unknown[] = [new Item(1), new Other(2), local(3)];
console.log(items.map((value) => value instanceof Item).join(), items.map((value) => value instanceof Other).join());
console.log(items.map((value) => ctor(value).name).join(), items[2]);
