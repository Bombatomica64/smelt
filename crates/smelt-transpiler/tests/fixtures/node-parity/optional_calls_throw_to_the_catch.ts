// A throw inside an optional call reaches the `catch` around it, whatever
// evaluates the arguments and whatever the call answers.
class Gate {
  seen: string[] = [];
  constructor(readonly limit: number) {}
  check(parts: string[]): void {
    this.seen.push(parts.join('+'));
    if (parts.length > this.limit) throw new Error('long ' + parts.length);
  }
  count(parts: string[]): number {
    if (parts.length > this.limit) throw new Error('many ' + parts.length);
    return parts.length;
  }
  find(parts: string[]): string | undefined {
    if (parts.length > this.limit) throw new Error('lost ' + parts.length);
    return parts.length === 0 ? undefined : parts[0];
  }
  get self(): Gate {
    if (this.limit < 0) throw new Error('no self');
    return this;
  }
}

class Strict extends Gate {
  check(parts: string[]): void {
    if (parts.length === 1) throw new Error('strict');
    super.check(parts);
  }
}

class House {
  gates: Record<string, Gate> = {};
  main?: Gate;
  #enter(name: string, path: string): string {
    try {
      this.gates[name]?.check(path.split('/').filter((part) => part !== ''));
      return 'ok';
    } catch (e) {
      return 'caught ' + (e as Error).message;
    } finally {
      console.log('left', name);
    }
  }
  enter(name: string, path: string): string {
    return this.#enter(name, path);
  }
  size(name: string, path: string): number {
    try {
      return this.gates[name]?.count(path.split('/').filter((part) => part !== '')) ?? -1;
    } catch {
      return -2;
    }
  }
  first(name: string, path: string): string {
    try {
      const found = this.gates[name]?.find(path.split('/').filter((part) => part !== ''));
      return found === undefined ? 'nothing' : found;
    } catch (e) {
      return 'caught ' + (e as Error).message;
    }
  }
  chain(path: string): string {
    try {
      const size = this.main?.self.count(path.split('/').filter((part) => part !== ''));
      return String(size);
    } catch (e) {
      return 'caught ' + (e as Error).message;
    }
  }
}

function present(gate: Gate, path: string): string {
  try {
    gate?.check(path.split('/').filter((part) => part !== ''));
    return 'ok ' + gate?.count([]);
  } catch (e) {
    return 'caught ' + (e as Error).message;
  }
}

const house = new House();
house.gates['two'] = new Gate(2);
house.gates['strict'] = new Strict(2);
for (const name of ['two', 'strict', 'none']) {
  for (const path of ['', '/a', '/a/b', '/a/b/c']) {
    console.log(name, path, house.enter(name, path), house.size(name, path), house.first(name, path));
  }
}
console.log(house.chain('/a'));
house.main = new Gate(1);
console.log(house.chain('/a'), house.chain('/a/b'));
house.main = new Gate(-1);
console.log(house.chain(''));
console.log(present(house.gates['two'], '/a'), present(house.gates['strict'], '/a'));
console.log(house.gates['two'].seen.join(' '));
