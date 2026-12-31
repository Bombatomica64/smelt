interface Store<T> {
  name: string;
  put(value: T): void;
  all(): T[];
}
class Shelf<T> implements Store<T> {
  name = "shelf";
  held: T[] = [];
  put(value: T): void {
    this.held.push(value);
  }
  all(): T[] {
    return this.held;
  }
}
type Setup = {
  skip?: { reason: string; tests: string[] }[];
  fresh: <T>() => Store<T>;
};
function run({ skip = [], fresh }: Setup): void {
  const texts = fresh<string>();
  texts.put("a");
  const lists = fresh<number[]>();
  lists.put([1, 2]);
  console.log(texts.name, texts.all(), lists.all(), skip.map((left) => left.reason));
}
run({ fresh: () => new Shelf() });
run({ skip: [{ reason: "later", tests: ["x"] }], fresh: () => new Shelf() });

const later: <T>(value: T) => Promise<T> = <K>(value: K) => new Promise<K>((done) => done(value));
const flip: <T>(items: T[]) => T[] = (items) => (items.length < 2 ? items : [...flip(items.slice(1)), items[0]]);
later(flip([1, 2, 3])).then((items) => console.log(items, flip(["b", "a"])));
export {};
