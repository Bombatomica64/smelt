class SomeRecfn<T> {
  seen = 0;
  constructor(public value: T) {}
  hooks: { run: (value: T) => string; count: number } = { run: (value) => `run ${value}`, count: 0 };
}
const builtRecfn = new SomeRecfn<number | string>(12);
const erased_wideRecfn: any = builtRecfn;
const wideRecfn: SomeRecfn<unknown> = erased_wideRecfn;
const erased_seenRecfn: any = builtRecfn;
const seenRecfn: SomeRecfn<number> = erased_seenRecfn;
console.log(seenRecfn.hooks.run(1), wideRecfn.hooks.run(2));
seenRecfn.hooks.count += 1; console.log(builtRecfn.hooks.count);
class SomeListfn<T> {
  seen = 0;
  constructor(public value: T) {}
  all: ((value: T) => string)[] = [];
}
const builtListfn = new SomeListfn<number | string>(12);
const erased_wideListfn: any = builtListfn;
const wideListfn: SomeListfn<unknown> = erased_wideListfn;
const erased_seenListfn: any = builtListfn;
const seenListfn: SomeListfn<number> = erased_seenListfn;
builtListfn.all.push((value) => `all ${value}`); console.log(seenListfn.all.length, seenListfn.all[0](3), wideListfn.all[0](4));
seenListfn.all.push((value) => `more ${value}`); console.log(builtListfn.all.length, builtListfn.all[1](5));
class SomeDictfn<T> {
  seen = 0;
  constructor(public value: T) {}
  named: Record<string, (value: T) => string> = {};
}
const builtDictfn = new SomeDictfn<number | string>(12);
const erased_wideDictfn: any = builtDictfn;
const wideDictfn: SomeDictfn<unknown> = erased_wideDictfn;
const erased_seenDictfn: any = builtDictfn;
const seenDictfn: SomeDictfn<number> = erased_seenDictfn;
builtDictfn.named.first = (value) => `named ${value}`; console.log(seenDictfn.named.first(6), Object.keys(wideDictfn.named));
seenDictfn.named.second = (value) => `second ${value}`; console.log(builtDictfn.named.second(7), Object.keys(builtDictfn.named));
class SomeMapfn<T> {
  seen = 0;
  constructor(public value: T) {}
  named = new Map<string, (value: T) => string>();
}
const builtMapfn = new SomeMapfn<number | string>(12);
const erased_wideMapfn: any = builtMapfn;
const wideMapfn: SomeMapfn<unknown> = erased_wideMapfn;
const erased_seenMapfn: any = builtMapfn;
const seenMapfn: SomeMapfn<number> = erased_seenMapfn;
builtMapfn.named.set("a", (value) => `named ${value}`); console.log(seenMapfn.named.get("a")?.(6), wideMapfn.named.size);
seenMapfn.named.set("b", (value) => `b ${value}`); console.log(builtMapfn.named.get("b")?.(7));
class SomeMapdata<T> {
  constructor(public value: T) {}
  named = new Map<string, T>();
  byName: Record<string, T> = {};
  ways = new Set<T>();
}
const builtMapdata = new SomeMapdata<number | string>(12);
const erased_seenMapdata: any = builtMapdata; const wideMapdata: SomeMapdata<unknown> = erased_seenMapdata; console.log(wideMapdata.value);
const seenMapdata: SomeMapdata<number> = erased_seenMapdata;
builtMapdata.named.set("a", 1); seenMapdata.named.set("b", 2); builtMapdata.byName["a"] = 1; seenMapdata.byName["b"] = 2; builtMapdata.ways.add(1); seenMapdata.ways.add(2);
console.log(builtMapdata.named.size, seenMapdata.named.get("a"), builtMapdata.named.get("b"), builtMapdata.byName, seenMapdata.byName, [...builtMapdata.ways], seenMapdata.ways.has(1), seenMapdata.named === (builtMapdata.named as unknown));
seenMapdata.named = new Map([["z", 9]]); seenMapdata.byName = { q: 4 }; builtMapdata.named.set("y", 8); console.log(builtMapdata.named.size, seenMapdata.named.get("y"), builtMapdata.byName, builtMapdata.byName.q);
