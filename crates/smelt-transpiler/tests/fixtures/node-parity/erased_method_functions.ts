// Containers of functions handed to a method through an erased value: the
// method keeps the caller's container, and the functions in it are the same.
type Fn = (n: number) => number;
class Hooks {
  list: Fn[] = []; set: Set<Fn> = new Set(); map: Map<string, Fn> = new Map(); by: Record<string, Fn> = {}; deep: Fn[][] = [];
  keepList(list: Fn[]): number { this.list = list; return list.length; }
  add(list: Fn[], one: Fn): number { list.push(one); return list.length; }
  keepSet(set: Set<Fn>): number { this.set = set; return set.size; }
  keepMap(map: Map<string, Fn>): number { this.map = map; return map.size; }
  keepBy(by: Record<string, Fn>): number { this.by = by; return Object.keys(by).length; }
  keepDeep(deep: Fn[][]): number { this.deep = deep; return deep.length; }
}
const hooks = new Hooks();
const erased: any = hooks;
const one: Fn = (n) => n + 1;
const two: Fn = (n) => n * 2;
const typed: Fn[] = [one];
console.log(erased.keepList(typed), hooks.list === typed);
typed.push(two);
console.log(hooks.list.length, hooks.list[1] === two, hooks.list[1](5));
hooks.list.push(one);
console.log(typed.length, typed[2] === one);
const loose: any = [one];
console.log(erased.keepList(loose), hooks.list === loose);
loose.push(two);
console.log(hooks.list.length, hooks.list[1](5), hooks.list[0] === one, hooks.list[1] === two);
hooks.list.push(two);
console.log(loose.length, loose[2] === two, loose[2](7));
console.log(erased.add(loose, one), loose.length, loose[3] === one);
const set: any = new Set([one]);
console.log(erased.keepSet(set), hooks.set.has(one), hooks.set.has(two));
set.add(two); hooks.set.delete(one);
console.log(hooks.set.has(two), set.size, set.has(one));
const map: any = new Map([["a", one]]);
console.log(erased.keepMap(map));
map.set("b", two); hooks.map.set("c", one);
console.log(hooks.map.size, map.size, hooks.map.get("b") === two, map.get("c") === one, map.get("b")(4));
const by: any = { a: one };
console.log(erased.keepBy(by));
by.b = two; hooks.by["c"] = one;
console.log(Object.keys(hooks.by).join(), Object.keys(by).join(), by.c === one, hooks.by["b"](4));
const deep: any = [[one]];
console.log(erased.keepDeep(deep));
deep[0].push(two); hooks.deep.push([two]);
console.log(hooks.deep[0].length, hooks.deep[0][1] === two, deep.length, deep[1][0](3));
