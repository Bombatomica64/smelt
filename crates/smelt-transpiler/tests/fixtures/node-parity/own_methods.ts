interface Tools {
  same<V>(value: V): V;
  last?<V>(items: V[]): V | undefined;
}
class Kit implements Tools {
  same<W>(value: W): W {
    return value;
  }
}
const tools: Tools = {
  same<U>(value: U): U {
    return value;
  },
  last: (items) => items[items.length - 1],
};
const list = ["a", "b"];
const same = tools.same;
const kit = new Kit();
console.log(tools.same(list) === list, same(4), same("s"), kit.same(list) === list);
console.log(tools.last?.(list), tools.last?.([1, 2]));
const other: Tools = { same };
console.log(other.same(list) === list, other.last === undefined);
export {};
