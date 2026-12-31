// A constructor may answer another instance; nothing leaves its own.
let only: Config | undefined;
class Config {
  values: string[] = [];
  constructor() {
    if (only) return only;
    only = this;
  }
}
new Config().values.push("a");
console.log(new Config().values.length, new Config() === new Config());

let last: Entry | undefined;
class Entry {
  constructor(public name: string, again: boolean) {
    const before = last;
    last = this;
    if (again && before) return before;
  }
}
console.log(new Entry("a", true).name, new Entry("b", true).name, new Entry("c", false).name);

let held: object | undefined;
class Base { values: number[] = []; }
class Shared extends Base {
  constructor() {
    super();
    if (!held) held = this;
    return held as any;
  }
}
new Shared().values.push(1);
console.log(new Shared().values.length, new Shared() === new Shared());
