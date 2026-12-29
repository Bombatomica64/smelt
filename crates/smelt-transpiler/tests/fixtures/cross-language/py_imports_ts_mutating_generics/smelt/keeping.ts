export function keepLater<T>(value: T, seen: T[]): T | null {
  seen.push(value);
  return seen.length > 1 ? value : null;
}

export function keepPair<T>(value: T, seen: T[]): [T, boolean] {
  seen.push(value);
  const later = seen.length > 1 ? value : null;
  return [value, later !== null];
}

export class Shelf {
  first: string | null = null;

  keep(name: string): string | null {
    const before = this.first;
    this.first = name;
    return before;
  }

  merge(other: string): string | null {
    return this.first === null ? null : this.first + other;
  }
}
