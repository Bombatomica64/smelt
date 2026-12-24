// A tuple's element at the type the tuple declares is not narrowed: the value a
// conversion put there may still be a list. A compound write narrows it.
type Chunk<T extends readonly unknown[]> = T extends readonly [] ? [] : [[...T]] | [];

function chunk<T extends readonly unknown[]>(items: T): Chunk<T> {
  const out: unknown[][] = [];
  if (items.length > 0) {
    out.push([...items]);
  }
  return out as unknown as Chunk<T>;
}

const pair: [string | number, string | number] = ["a", 2];
pair[0] = 5;
pair[0] += 1;
pair[1] = "x";
pair[1] += 1;
console.log(pair[0], pair[1]);

const data = [1, 2, 3] as const;
const same: unknown = data;
const result = chunk(data);
console.log(result[0] === same, result.length);
