// What a spread makes of tuples, maps and the collections of a request, and what an
// instance holds that nothing says anything of.
const METHODS = ["get", "post"] as const;
const all = [...METHODS, "all"];
console.log(all, [...METHODS].length, all.includes("post"));
const mixed: [number, string] = [1, "a"];
console.log([...mixed, true], [0, ...mixed]);
function either(wide: boolean): [number, number] | [number, number, number] {
  return wide ? [1, 2, 3] : [4, 5];
}
console.log([...either(true)], [...either(false), 6]);
const copy = [...mixed];
copy.push(2);
console.log(copy, mixed);

const ages = new Map([["a", 1], ["b", 2]]);
console.log([...ages], [...ages, ["c", 3]].length);
const headers = new Headers({ "x-a": "1", "x-b": "2" });
console.log([...headers], Math.max(...[...headers].map(([, value]) => Number(value))));
const search = new URLSearchParams("a=1&b=2&a=3");
console.log([...search], [["z", "0"], ...search].length);
const form = new FormData();
form.append("k", "v");
console.log([...form]);

class Tree<T> {
  branches: Map<string, Tree<T>> = new Map();
  held: T[] = [];
  add(path: string, value: T): this {
    let branch = this.branches.get(path);
    if (!branch) {
      branch = new Tree();
      this.branches.set(path, branch);
    }
    branch.held.push(value);
    return this;
  }
  read(path: string): T | undefined {
    return this.branches.get(path)?.held[0];
  }
}
console.log(new Tree<number>().add("a", 4).read("a")! + 1, new Tree<string>().read("b"));

const listeners: any = undefined;
const some: { list?: any } = { list: [1, 2] };
some.list?.forEach((item: any) => console.log("item", item));
listeners?.forEach((item: any) => console.log("none", item));
const waits: any = [Promise.resolve(1), 2];
console.log(await Promise.all(waits));
