// A promise is a shared handle: storing one into a map and then returning,
// awaiting or storing it again reads the same promise. Every read but the
// last must clone the handle (it used to be moved by the first store, which
// did not compile: E0382, use of moved value).
const cache: { [key: string]: Promise<string> } = {};

function remember(key: string): Promise<string> {
  const pending = Promise.resolve('value of ' + key);
  cache[key] = pending;
  cache[key + '!'] = pending;
  return pending;
}

class Memo {
  private readonly entries: Map<string, Promise<number>> = new Map();

  get(key: string): Promise<number> {
    const known = this.entries.get(key);
    if (known !== undefined) {
      return known;
    }
    const fresh = Promise.resolve(key.length);
    this.entries.set(key, fresh);
    return fresh;
  }
}

async function main(): Promise<void> {
  const first = remember('a');
  console.log(await first, cache['a'] === first, cache['a!'] === first);
  const memo = new Memo();
  const one = memo.get('abc');
  console.log(await one, memo.get('abc') === one, Object.keys(cache).length);
}

void main();
