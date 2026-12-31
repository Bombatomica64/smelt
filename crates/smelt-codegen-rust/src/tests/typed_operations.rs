//! One small program for each thing a body can do to a container, an optional or
//! a record of a type parameter that stays typed (`emitter::container_moves`).
//!
//! Each line is one function or class. None of them may carry the erased runtime,
//! and each is emitted: the check is
//! [`super::carrier_use_tests`]'s.

/// TypeScript, each after `export`.
pub(super) const TYPESCRIPT: &[&str] = &[
    r"function f<T>(a: Record<string, T>): Record<string, T | null> { return a; }",
    r"function f<T>(a: Record<string, T | null>): Record<string, T | null | undefined> { return a; }",
    r"function f<T>(a: Record<string, T>): Record<string, T | undefined> { return { ...a }; }",
    r"function f<T>(a: Record<string, T[]>): Record<string, (T | null)[]> { return { ...a }; }",
    r"function f<T>(a: [T, number]): [T | null, number] { return a; }",
    r"function f<T>(a: Record<string, { v: T }[]>): { w: Record<string, { v: T | null }[]> } { return { w: a }; }",
    r"function f<T>(a: Record<string, { v: T }>): { w: Record<string, { v: T | undefined }> } { return { w: a }; }",
    r"function f<T>(a: T[]): T[] { return a.splice(0, 1); }",
    r"function f<T>(a: T[], x: T): T[] { a.splice(0, 1, x); return a; }",
    r"function f<T>(a: T[]): T[] { return a.slice(1); }",
    r"function f<T>(a: T[]): T[] { return a.slice(1, 2); }",
    r"function f<T>(a: T[]): T[] { return [...a]; }",
    r"function f<T>(a: T[], b: T[]): T[] { return [...a, ...b]; }",
    r"function f<T>(a: T[], b: T[]): T[] { return a.concat(b); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): T[] { return a.filter(k); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): T[] { return a.filter((x) => k(x)); }",
    r"function f<T>(a: T[], k: (x: T, i: number) => boolean): T[] { return a.filter(k); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): boolean { return a.some(k); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): boolean { return a.every(k); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): T | undefined { return a.find(k); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): T | undefined { return a.findLast(k); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): number { return a.findIndex(k); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): number { return a.findLastIndex(k); }",
    r"function f<T>(a: T[], k: (x: T) => void): void { a.forEach(k); }",
    r"function f<T>(a: T[], k: (x: T) => void): void { a.forEach((x) => k(x)); }",
    r"function f<T, U>(a: T[], k: (x: T) => U): U[] { return a.map(k); }",
    r"function f<T, U>(a: T[], k: (x: T) => U[]): U[] { return a.flatMap(k); }",
    r"function f<T>(a: T[][]): T[] { return a.flat(); }",
    r"function f<T>(a: T[]): T | undefined { return a.pop(); }",
    r"function f<T>(a: T[]): void { a.pop(); }",
    r"function f<T>(a: T[]): T | undefined { return a.shift(); }",
    r"function f<T>(a: T[], x: T): number { return a.push(x); }",
    r"function f<T>(a: T[], x: T): number { return a.unshift(x); }",
    r"function f<T>(a: T[], x: T): void { a.unshift(x); }",
    r"function f<T>(a: T[], b: T[]): void { a.push(...b); }",
    r"function f<T>(a: T[]): T[] { return a.reverse(); }",
    r"function f<T>(a: T[]): T[] { return a.toReversed(); }",
    r"function f<T>(a: T[], k: (x: T, y: T) => number): T[] { return a.sort(k); }",
    r"function f<T>(a: T[], k: (x: T, y: T) => number): T[] { return a.toSorted(k); }",
    r"function f<T>(a: T[], x: T): T[] { return a.with(0, x); }",
    r"function f<T>(a: T[], x: T): T[] { return a.fill(x); }",
    r"function f<T>(n: number, x: T): T[] { return new Array<T>(n).fill(x); }",
    r"function f<T>(a: T[]): T[] { return Array.from(a); }",
    r"function f<T>(a: T[]): T[] { return a.copyWithin(0, 1); }",
    r"function f<T>(a: T[]): void { a.length = 0; }",
    r"function f<T>(a: T[]): number { return a.length; }",
    r"function f<T>(a: T[]): boolean { return a.length === 0; }",
    r"function f<T>(a: T[]): T { return a[0]; }",
    r"function f<T>(a: T[]): T | undefined { return a[0]; }",
    r"function f<T>(a: T[]): T | undefined { return a.at(-1); }",
    r"function f<T>(a: T[], x: T): void { a[0] = x; }",
    r"function f<T>(a: T[]): void { const t = a[0]; a[0] = a[1]; a[1] = t; }",
    r"function f<T, A>(a: T[], k: (s: A, x: T) => A, s: A): A { return a.reduce(k, s); }",
    r"function f<T, A>(a: T[], k: (s: A, x: T) => A, s: A): A { return a.reduce((p, x) => k(p, x), s); }",
    r"function f<T>(a: T[], k: (s: T, x: T) => T): T { return a.reduce(k); }",
    r"function f<T, A>(a: T[], k: (s: A, x: T) => A, s: A): A { return a.reduceRight(k, s); }",
    r"function f<T>(a: T[], k: (x: T) => void): void { for (const x of a) { k(x); } }",
    r"function f<T>(a: T[], k: (x: T) => void): void { for (const [i, x] of a.entries()) { if (i > 0) k(x); } }",
    r"function f<T>(a: T[]): T[] { return [...a.values()]; }",
    r"function f<T>(a: T[]): boolean { return Array.isArray(a); }",
    r"function f<T>(a: T[] | undefined): T[] { return a ?? []; }",
    r"function f<T>(a: T | undefined, d: T): T { return a ?? d; }",
    r"function f<T>(a: T | null, d: T): T { return a ?? d; }",
    r"function f<T>(a: T, b: T): [T, T] { return [a, b]; }",
    r"function f<T, U>(a: [T, U]): [U, T] { return [a[1], a[0]]; }",
    r"function f<T, U>(a: [T, U]): T { const [x] = a; return x; }",
    r"function f<T>(a: T[]): T[] { const [, ...r] = a; return r; }",
    r"function f<T>(...a: T[]): T[] { return a; }",
    r"function f<T>(...a: T[]): T { return a[0]; }",
    r"function f<T>(a: Record<string, T>, k: string): T | undefined { return a[k]; }",
    r"function f<T>(a: Record<string, T>, k: string, x: T): void { a[k] = x; }",
    r"function f<T>(a: Record<string, T>, k: string): boolean { return k in a; }",
    r"function f<T>(a: Record<string, T>, k: string): void { delete a[k]; }",
    r"function f<T>(a: Record<string, T>): T[] { return Object.values(a); }",
    r"function f<T>(a: Record<string, T>): string[] { return Object.keys(a); }",
    r"function f<T>(a: Record<string, T>): [string, T][] { return Object.entries(a); }",
    r"function f<T>(a: Record<string, T>): Record<string, T> { return { ...a }; }",
    r"function f<T>(a: Record<string, T>, b: Record<string, T>): Record<string, T> { return { ...a, ...b }; }",
    r"function f<T>(a: Record<string, T>, b: Record<string, T>): Record<string, T> { return Object.assign(a, b); }",
    r"function f<T>(): Record<string, T> { return {}; }",
    r"function f<T>(k: string, x: T): Record<string, T> { return { [k]: x }; }",
    r"function f<T>(x: T): { v: T } { return { v: x }; }",
    r"function f<T>(x: { v: T }): T { return x.v; }",
    r"function f<T>(x: { v: T }, y: T): void { x.v = y; }",
    r"function f<T>(x: { v: T }): { v: T } { return { ...x }; }",
    r"function f<T>(x: { v?: T }, d: T): T { return x.v ?? d; }",
    r"function f<T>(x: { v: T } | undefined): T | undefined { return x?.v; }",
    r"function f<T>(a: { v: T }[]): T[] { return a.map((x) => x.v); }",
    r"function f<T>(x: T): () => T { return () => x; }",
    r"function f<T>(k: () => T): T { return k(); }",
    r"function f<T, U>(x: T, k: (x: T) => U): U { return k(x); }",
    r"function f<T, U, V>(g: (x: T) => U, h: (y: U) => V): (x: T) => V { return (x) => h(g(x)); }",
    r"function f<T>(k: () => T, d: T): T { try { return k(); } catch { return d; } }",
    r"function f<T>(a: T[], n: number): T[][] { const r: T[][] = []; for (let i = 0; i < a.length; i += n) r.push(a.slice(i, i + n)); return r; }",
    r"function f<T>(a: T[], k: (x: T) => string): Record<string, T[]> { const r: Record<string, T[]> = {}; for (const x of a) { (r[k(x)] ??= []).push(x); } return r; }",
    r"function f<T>(a: T[], k: (x: T) => string): Record<string, number> { const r: Record<string, number> = {}; for (const x of a) { r[k(x)] = (r[k(x)] ?? 0) + 1; } return r; }",
    r"function f<T>(a: T[], k: (x: T) => number): number { return Math.max(...a.map(k)); }",
    r"function f<T>(a: T[], k: (x: T) => boolean): [T[], T[]] { const y: T[] = [], n: T[] = []; for (const x of a) (k(x) ? y : n).push(x); return [y, n]; }",
    r"function f<T extends { id: number }>(a: T[]): number[] { return a.map((x) => x.id); }",
    r"function f<T extends { id: number }>(a: T[], id: number): T | undefined { return a.find((x) => x.id === id); }",
    r"function f<T extends { length: number }>(a: T, b: T): T { return a.length > b.length ? a : b; }",
    r"function f<T>(a: T[], b: T[]): T[] { return b.length > 0 ? a : b; }",
    r"function f<T>(a: T[]): T[] { const b = a; b.length = 1; return b; }",
    r"function f<T>(a: T[][], i: number): T[] { return a[i]; }",
    r"function f<T>(a: T[][], x: T): void { a[0][0] = x; }",
    r"function f<T>(a: T[][], x: T): void { a[0].push(x); }",
    r"function f<T>(a: T[] | undefined): number { return a ? a.length : 0; }",
    r"function f<T>(a: T[] | undefined): boolean { return !a; }",
    r"function f<T>(a: T[] | undefined): boolean { return a === undefined; }",
    r"function f<T>(a: T[] | undefined, k: (x: T) => void): void { if (a) for (const x of a) k(x); }",
    r"function f<T>(a?: T[]): T[] { return a || []; }",
    r"function f<T>(a: T[] | null): number { return a?.length ?? 0; }",
    r"function f<T>(a: { v: T } | null): boolean { return a == null; }",
    r"function f<T>(a: T[], b: T[]): boolean { return a === b; }",
    r"function f<T>(a: T[]): void { console.log(a.length); }",
    r"function f<T>(a: T[]): (T | undefined)[] { return a.slice(1); }",
    r"function f<T>(a: T[]): (T | undefined)[] { const r: (T | undefined)[] = []; for (const x of a) r.push(x); r.unshift(undefined); return r; }",
    r"function f<T>(a: (T | undefined)[], d: T): T[] { return a.map((x) => x ?? d); }",
    r"function f<T>(a: (T | null)[]): T | null { return a[0]; }",
    r"function f<T>(a: (T | null)[]): T | null | undefined { return a.pop(); }",
    r"function f<T>(a: T[]): T | null { return a.pop() ?? null; }",
    r"function f<T>(a: T[]): T | null { return a.length ? a[0] : null; }",
    r"function f<T>(a: T[], k: (x: T | undefined) => boolean): T[] { return a.filter(k); }",
    r"function f<T>(a: Record<string, T | undefined>, k: string, d: T): T { return a[k] ?? d; }",
    r"function f<T>(a: Record<string, T[]>, k: string, x: T): void { a[k].push(x); }",
    r"function f<T>(a: Record<string, T[]>): T[] { return Object.values(a).flat(); }",
    r"function f<T, U>(a: Record<string, T>, k: (x: T) => U): Record<string, U> { const r: Record<string, U> = {}; for (const [n, x] of Object.entries(a)) r[n] = k(x); return r; }",
    r"function f<T extends { id: number }>(a: T[]): T[] { return a.sort((x, y) => x.id - y.id); }",
    r"function f<T extends { id: number }>(a: T[]): Record<string, T> { const r: Record<string, T> = {}; for (const x of a) r[String(x.id)] = x; return r; }",
    r"function f<T>(x: { v?: T }): { v?: T } { return { ...x }; }",
    r"function f<T>(x: { v: T; n: number }): { v: T; n: number } { return { ...x, n: 2 }; }",
    r"function f<T>(x: { v: T[] }): number { return x.v.length; }",
    r"function f<T>(x: { v: T[] }, y: T): void { x.v.push(y); }",
    r"function f<T>(x: { v: T[] }, y: T): void { x.v = [...x.v, y]; }",
    r"function f<T>(x: { v: T[] }): T | undefined { return x.v.shift(); }",
    r"function f<T>(a: T[]): IterableIterator<T> { return a[Symbol.iterator](); }",
    r"function f<T>(n: number, x: T): T[] { const r: T[] = []; while (r.length < n) r.push(x); return r; }",
    r"function f<T>(a: T[]): T[] { let r = a; for (let i = 0; i < 2; i++) r = r.concat(r); return r; }",
    r"function f<T>(a: T[], i: number, j: number): T[] { const r = a.slice(); [r[i], r[j]] = [r[j], r[i]]; return r; }",
    r"function f<T>(a: readonly T[]): T { return a[a.length - 1]; }",
    r"function f<T>(a: T[], i: number): T[] { return a.filter((_, j) => j !== i); }",
    r"function f<T>(a: T[], i: number): T[] { return a.toSpliced(i, 1); }",
    r"function f<T>(a: T[], k: (x: T) => number): number { return a.reduce((s, x) => s + k(x), 0); }",
    r"function f<T>(a: T[][]): T[] { return a.reduce((s, x) => s.concat(x), [] as T[]); }",
    r"class S<T> { private a: T[] = []; push(x: T): void { this.a.push(x); } pop(): T | undefined { return this.a.pop(); } peek(): T | undefined { return this.a[this.a.length - 1]; } get size(): number { return this.a.length; } }",
    r"class Q<T> { private a: T[] = []; add(x: T): this { this.a.push(x); return this; } next(): T | undefined { return this.a.shift(); } empty(): boolean { return this.a.length === 0; } all(): T[] { return this.a.slice(); } }",
    r"class N<T> { next: N<T> | null = null; v: T; constructor(v: T) { this.v = v; } }",
    r"class C<T> { private m: Record<string, T> = {}; get(k: string): T | undefined { return this.m[k]; } set(k: string, x: T): void { this.m[k] = x; } has(k: string): boolean { return k in this.m; } del(k: string): void { delete this.m[k]; } keys(): string[] { return Object.keys(this.m); } values(): T[] { return Object.values(this.m); } }",
    r"class E<T> { private l: ((x: T) => void)[] = []; on(k: (x: T) => void): void { this.l.push(k); } off(k: (x: T) => void): void { this.l = this.l.filter((q) => q !== k); } emit(x: T): void { for (const k of this.l) k(x); } }",
    r"class B<T> { constructor2 = 1; v: T; constructor(v: T) { this.v = v; } map<U>(k: (x: T) => U): B<U> { return new B<U>(k(this.v)); } get(): T { return this.v; } }",
    r"class O<T> { v?: T; or(d: T): T { return this.v ?? d; } set(x: T | undefined): void { this.v = x; } }",
    r"class P<T extends { id: number }> { a: T[] = []; by(i: number): T | undefined { return this.a.find((x) => x.id === i); } rm(i: number): void { this.a = this.a.filter((x) => x.id !== i); } }",
    r"class G<T> { g: T[][] = [[]]; put(r: number, x: T): void { this.g[r].push(x); } row(r: number): T[] { return this.g[r]; } flat(): T[] { return this.g.flat(); } }",
    r"function f<V>(a: Record<number, V>): V[] { return Object.values(a); }",
    r"function f<T>(a: { v: T }[], k: (x: T) => number): number { return a.reduce((s, x) => s + k(x.v), 0); }",
    r"function f<T>(a: { v: T; w: T[] }): { w: T[]; v: T } { return { v: a.w[0], w: [a.v] }; }",
    r"function f<T>(a: { v: T }): { v: T; n: number } { return { ...a, n: 1 }; }",
    r"function f<T>(a: T[] | null, b: T[]): T[] { return a ?? b; }",
    r"function f<T>(a: { v: T } | null, b: { v: T }): { v: T } { return a ?? b; }",
    r"function f<T>(a: { v: T[] } | undefined): T[] { return a?.v ?? []; }",
    r"function f<T>(a: { v: { w: T } } | undefined): T | undefined { return a?.v.w; }",
    r"function f<T>(a: T[], k: (x: T, i: number, all: T[]) => boolean): T[] { return a.filter(k); }",
    r"function f<T>(a: T[], k: (x: T, i: number, all: T[]) => T): T[] { return a.map(k); }",
    r"function f<T>(a: T[], k: (s: T, x: T, i: number, all: T[]) => T): T { return a.reduce(k); }",
    r"function f<T>(a: [string, T][]): T[] { return a.map(([, x]) => x); }",
    r"function f<T>(a: [string, T][]): [string, T] | undefined { return a.pop(); }",
    r"function f<T>(a: (T[] | undefined)[]): T[] { return a.flatMap((x) => x ?? []); }",
    r"function f<T>(a: { v: T }[], x: T): void { a.unshift({ v: x }); }",
    r"function f<T>(a: { v: T }[]): { v: T }[] { return a.slice().reverse(); }",
    r"function f<T>(a: { v: T }[], i: number): { v: T } | undefined { return a.at(i); }",
];

/// Python, each after `def`.
pub(super) const PYTHON: &[&str] = &[
    r"f[T](a: list[T]) -> T: return a.pop()",
    r"f[T](a: list[T]) -> T: return a.pop(0)",
    r"f[T](a: list[T], x: T) -> None: a.append(x)",
    r"f[T](a: list[T], x: T) -> None: a.insert(0, x)",
    r"f[T](a: list[T], x: T) -> None: a.remove(x)",
    r"f[T](a: list[T], b: list[T]) -> None: a.extend(b)",
    r"f[T](a: list[T]) -> None: a.clear()",
    r"f[T](a: list[T]) -> None: a.reverse()",
    r"f[T](a: list[T]) -> list[T]: return a.copy()",
    r"f[T](a: list[T]) -> list[T]: return a[1:]",
    r"f[T](a: list[T]) -> list[T]: return a[::-1]",
    r"f[T](a: list[T]) -> list[T]: return a[::2]",
    r"f[T](a: list[T]) -> list[T]: return list(reversed(a))",
    r"f[T](a: list[T]) -> list[T]: return list(a)",
    r"f[T](a: list[T], n: int) -> list[T]: return a * n",
    r"f[T](x: T, n: int) -> list[T]: return [x] * n",
    r"f[T](a: list[T], b: list[T]) -> list[T]: return a + b",
    r"f[T](a: list[T], x: T) -> int: return a.count(x)",
    r"f[T](a: list[T], x: T) -> int: return a.index(x)",
    r"f[T](a: list[T], x: T) -> bool: return x in a",
    r"f[T](a: list[T]) -> T: return a[0]",
    r"f[T](a: list[T], x: T) -> None: a[0] = x",
    r"f[T](a: list[T]) -> None: a[0], a[1] = a[1], a[0]",
    r"f[T](a: list[T]) -> None: del a[0]",
    r"f[T](a: list[T]) -> None: del a[1:]",
    r"f[T](a: list[T]) -> int: return len(a)",
    r"f[T](a: list[T]) -> bool: return not a",
    r"f[T](a: list[T]) -> list[tuple[int, T]]: return list(enumerate(a))",
    r"f[T](a: list[T]) -> int: return sum(1 for _ in a)",
    r"f[T, U](a: list[T], b: list[U]) -> list[tuple[T, U]]: return list(zip(a, b))",
    r"f[T](a: list[T], k: Callable[[T], bool]) -> list[T]: return [x for x in a if k(x)]",
    r"f[T](a: list[T], k: Callable[[T], bool]) -> list[T]: return list(filter(k, a))",
    r"f[T, U](a: list[T], k: Callable[[T], U]) -> list[U]: return list(map(k, a))",
    r"f[T, U](a: list[T], k: Callable[[T], U]) -> list[U]: return [k(x) for x in a]",
    r"f[T](a: list[T], k: Callable[[T], bool]) -> bool: return any(k(x) for x in a)",
    r"f[T](a: list[T], k: Callable[[T], bool]) -> bool: return all(k(x) for x in a)",
    r"f[T](a: list[T], k: Callable[[T], int]) -> list[T]: return sorted(a, key=k)",
    r"f[T](a: list[T], k: Callable[[T], int]) -> None: a.sort(key=k)",
    r"f[T](a: list[T], k: Callable[[T], int]) -> T: return max(a, key=k)",
    r"f[T](a: list[list[T]]) -> list[T]: return [x for b in a for x in b]",
    r"f[T](a: dict[str, T], k: str) -> T: return a[k]",
    r"f[T](a: dict[str, T], k: str, x: T) -> None: a[k] = x",
    r"f[T](a: dict[str, T], k: str) -> T | None: return a.get(k)",
    r"f[T](a: dict[str, T], k: str, d: T) -> T: return a.get(k, d)",
    r"f[T](a: dict[str, T], k: str) -> T: return a.pop(k)",
    r"f[T](a: dict[str, T], k: str, d: T) -> T: return a.setdefault(k, d)",
    r"f[T](a: dict[str, T], k: str) -> None: del a[k]",
    r"f[T](a: dict[str, T], k: str) -> bool: return k in a",
    r"f[T](a: dict[str, T]) -> list[T]: return list(a.values())",
    r"f[T](a: dict[str, T]) -> list[str]: return list(a.keys())",
    r"f[T](a: dict[str, T]) -> list[tuple[str, T]]: return list(a.items())",
    r"f[T](a: dict[str, T], b: dict[str, T]) -> None: a.update(b)",
    r"f[T](a: dict[str, T]) -> dict[str, T]: return a.copy()",
    r"f[T](a: dict[str, T]) -> dict[str, T]: return dict(a)",
    r"f[T](a: dict[str, T]) -> None: a.clear()",
    r"f[T](a: dict[str, T]) -> tuple[str, T]: return a.popitem()",
    r"f[T](a: list[tuple[str, T]]) -> dict[str, T]: return dict(a)",
    r"f[T](a: list[T], k: Callable[[T], str]) -> dict[str, T]: return {k(x): x for x in a}",
    r"f[K, V](a: dict[K, V]) -> dict[V, K]: return {v: k for k, v in a.items()}",
    r"f[T]() -> list[T]: return []",
    r"f[T](a: T, b: T) -> bool: return a == b",
    r"f[T](a: T, b: T) -> bool: return a is b",
    r"f[T](a: T) -> str: return str(a)",
    r#"f[T](a: T) -> str: return f"{a}!""#,
    r"f[T](a: T) -> int: return hash(a)",
    r"f[T](a: T) -> None: print(a)",
    r"f[T](a: list[T]) -> None: print(a)",
    r"f[T](a: T, b: T) -> tuple[T, T]: return (a, b)",
    r"f[T, U](a: tuple[T, U]) -> tuple[U, T]: return (a[1], a[0])",
    r"f[T](x: T) -> Callable[[], T]: return lambda: x",
    r"f[T](a: list[T] | None) -> int: return len(a) if a else 0",
    r"f[T](a: list[T] | None) -> list[T]: return a or []",
    r"f[T](a: list[T] | None) -> bool: return a is None",
    r"f[T](a: list[T]) -> T | None: return a[0] if a else None",
    r"f[T](a: list[T], b: list[T]) -> bool: return a == b",
    r"f[T](a: list[T | None], x: T) -> None: a.append(x)",
    r"f[T](a: list[T | None]) -> T | None: return a.pop()",
    r"f[T](a: list[T], n: int) -> list[list[T]]: return [a[i:i + n] for i in range(0, len(a), n)]",
    r"f[T](a: list[T], k: Callable[[T], str]) -> dict[str, list[T]]: return {k(x): [x] for x in a}",
    r"f[T](a: dict[str, list[T]], k: str, x: T) -> None: a.setdefault(k, []).append(x)",
    r"f[T](a: dict[str, list[T]], k: str) -> list[T]: return a.get(k, [])",
    r"f[T](a: dict[str, T | None], k: str) -> T | None: return a[k]",
    r"f[T](a: dict[str, T | None], k: str) -> T | None: return a.get(k)",
    r"f[T](a: dict[str, T | None], k: str) -> T | None: return a.pop(k)",
    r"f[T](a: list[T]) -> object: return a.pop()",
    r"f[T](a: list[T]) -> list[object]: return [x for x in a]",
    r"f[T](a: tuple[T, T]) -> list[T]: return list(a)",
    r"f[T](a: list[T]) -> None: a.sort(key=str)",
    r"f[T](a: list[T]) -> list[T]: return sorted(a, key=str)",
    r"f[T](a: list[T], k: Callable[[T], tuple[int, str]]) -> list[T]: return sorted(a, key=k, reverse=True)",
    r"f[T: int](a: list[T]) -> list[T]: return sorted(a)",
    r"f[T: (int, str)](a: T, b: T) -> T: return a if a < b else b",
    r"f[T](*a: T) -> list[T]: return list(a)",
    r"f[T](a: list[T]) -> dict[int, T]: return {i: x for i, x in enumerate(a)}",
    r"f[K, V](a: dict[K, V], k: K) -> V: return a[k]",
    r"f[K, V](a: dict[K, V], k: K) -> V | None: return a.get(k)",
    r"f[K, V](a: dict[K, V], k: K, d: V) -> V: return a.get(k, d)",
    r"f[K, V](a: dict[K, V], k: K, d: V) -> V: return a.pop(k, d)",
    r"f[K, V](a: dict[K, V], k: K) -> V: return a.pop(k)",
    r"f[K, V](a: dict[K, V], k: K) -> bool: return k in a",
    r"f[K, V](a: dict[K, V], k: K) -> None: del a[k]",
    r"f[K, V](a: dict[K, V], k: K, x: V) -> None: a[k] = x",
    r"f[K, V](a: dict[K, V], k: K, x: V) -> V: return a.setdefault(k, x)",
    r"f[K, V](a: dict[K, V]) -> list[K]: return list(a)",
    r"f[K, V](a: dict[K, V]) -> list[K]: return list(a.keys())",
    r"f[K, V](a: dict[K, V]) -> list[V]: return list(a.values())",
    r"f[K, V](a: dict[K, V]) -> list[tuple[K, V]]: return list(a.items())",
    r"f[K, V](a: dict[K, V]) -> dict[K, V]: return dict(a)",
    r"f[K, V](a: dict[K, V], b: dict[K, V]) -> None: a.update(b)",
    r"f[K, V](a: dict[K, V]) -> tuple[K, V]: return a.popitem()",
    r"f[K, V](a: dict[K, V]) -> int: return len(a)",
    r"f[K, V](a: list[tuple[K, V]]) -> dict[K, V]: return dict(a)",
    r"f[K, V](a: list[K], b: list[V]) -> dict[K, V]: return dict(zip(a, b))",
    r"f[K, V](a: dict[K, list[V]], k: K, x: V) -> None: a[k].append(x)",
    r"f[T](a: list[T], k: Callable[[T], str]) -> dict[str, int]: return {k(x): len(k(x)) for x in a}",
    r"f[T, K](a: list[T], k: Callable[[T], K]) -> dict[K, list[T]]: return {k(x): [x] for x in a}",
    r"f[T](a: list[T], x: T, i: int) -> None: a[i:i] = [x]",
    r"f[T](a: list[list[T]], i: int, j: int) -> T: return a[i][j]",
    r"f[T](a: list[list[T]], i: int, x: T) -> None: a[i].append(x)",
    r"f[T](a: list[T]) -> list[T]: return a[-3:]",
    r"f[T](a: list[T], k: Callable[[T, T], T]) -> T: return k(a[0], a[1])",
    r"f[T](a: list[T]) -> bool: return bool(a)",
    r"f[T](a: list[T], d: T) -> T: return a[0] if len(a) > 0 else d",
    r"f[T](a: T) -> bool: return isinstance(a, str)",
    r"f[T](a: T) -> bool: return isinstance(a, (int, str))",
    r"f[T](a: T) -> str: return type(a).__name__",
    r#"f[T](a: T) -> str: return f"{a:>5}""#,
    r"f[T](a: T) -> None: raise ValueError(a)",
    r#"f[T](a: T, b: T) -> None: raise ValueError("x", a, b)"#,
];

/// Whole TypeScript programs, where the rule is about how two declarations meet.
pub(super) const TYPESCRIPT_PROGRAMS: &[&str] = &[
    r"export function f<D extends Date>(a: D, b: D): D { a.setDate(a.getDate() + 1); a.setTime(b.getTime()); a.setUTCHours(3); return a; }",
    r"export function f<D extends Date>(a: D): string { return a.toISOString() + a.toUTCString() + a.toString(); }",
    r"export function f<D extends Date>(a: D): number { return +a + Number(a) + a.getTimezoneOffset(); } export function g<D extends Date>(a: D): boolean { return !isNaN(a.getTime()); }",
    r"export function f<D extends Date>(a: D): Date { return new Date(a); }",
    r"export function f<T extends boolean>(a: T, b: T): T[] { return [a, b]; } console.log(f(true, false).length);",
    r"class Box<V> { v: V; constructor(v: V) { this.v = v; } } export function f(a: Box<number>, b?: Box<number>): void { console.log(a); }",
    r"class Box<V> { v: V; constructor(v: V) { this.v = v; } } export function f(a: Box<number>, b?: Box<number>): void { console.log([a]); }",
    r"class Box<V> { v: V; constructor(v: V) { this.v = v; } } export function f(a: Box<number>, b?: Box<number>): string { return `${a}`; }",
    r"class Box<V> { v: V; constructor(v: V) { this.v = v; } } export function f(a: Box<number>, b?: Box<number>): string { return String(b); }",
    r"class Box<V> { v: V; constructor(v: V) { this.v = v; } } export function f(a: Box<number>, b?: Box<number>): string { return typeof b; }",
    r"class Box<V> { v: V; constructor(v: V) { this.v = v; } } export function f(a: Box<number>[], b: Box<number>): number { return a.includes(b) ? a.indexOf(b) : a.join().length; }",
    r#"class Box<T> { v: T; constructor(v: T) { this.v = v; } take(v: T): T { return v; } } class Text<T> extends Box<T> { take(v: T, w?: T): T { return w ?? v; } } export function f<T>(box: Box<T>, v: T): T { return box.take(v); } console.log(f(new Text("a"), "b"));"#,
    r"interface Row { v?: string | null; n?: number | null; r?: { k: string } | null } export function show(r: Row): string { return `${r.v}${r.n}${r.r}`; } export function same<T>(x: T): T { return x; }",
    r#"class Box<T> { v: T; constructor(v: T) { this.v = v; } take(v: T): T { return v; } } class Text extends Box<string> { take(v: string): string { return v + this.v; } } export function f<T>(box: Box<T>, v: T): T { return box.take(v); } console.log(f(new Text("a"), "b"));"#,
    r"interface A { name: string; hi(): string } export class H<T extends A> { ns: T[] = []; add(n: T): this { this.ns.push(n); return this; } names(): string[] { return this.ns.map((n) => n.name + n.hi()); } first(): T | undefined { return this.ns[0]; } }",
    r"interface A { size: number } export function f<T extends A>(s: T): number { const { size } = s; return size; }",
    r"interface A { size?: number } export function f<T extends A>(s: T): number { return s.size ?? 0; }",
    r"interface A { inner: { n: number } } export function f<T extends A>(s: T): number { return s.inner.n; }",
    r#"export function put<T>(a: T[], i: number, x: T): number { a[i] = x; return a.length; } const w = ["a"]; put(w, 3, "d"); console.log(w.length, put([1], 2, 3), put([{ k: 1 }], 1, { k: 2 }));"#,
    r"export function put<T>(a: T[], x: T): void { a.push(x); } export function two<T>(a: T[], x: T): void { put(a, x); put(a, x); } const w = [1]; two(w, 2); console.log(w.length);",
    r"export function put<T>(a: T[], x: T): T[] { a.push(x); return a; } export function on<T>(a: { v: T[] }, x: T): void { put(a.v, x); }",
    r#"class S<T> { a: T[] = []; put(i: number, x: T): this { this.a[i] = x; return this; } } console.log(new S<string>().put(2, "a").a.length);"#,
    r"class S<T> { v: T; k: (x: T, y: T) => boolean; constructor(v: T, k: (x: T, y: T) => boolean) { this.v = v; this.k = k; } set(x: T): boolean { const r = this.k(this.v, x); this.v = x; return r; } } console.log(new S<number>(1, (a: number, b: number) => a === b).set(2));",
    r"class S<T> { v: T; k: (x: T) => boolean; constructor(v: T, k: (x: T) => boolean) { this.v = v; this.k = k; } } export abstract class P<T> { make(v: T): S<T> { return new S<T>(v, this.ok); } ok(x: T): boolean { return true; } }",
    r"class S<T> { v: T; k: (x: T) => boolean; constructor(v: T, k: (x: T) => boolean) { this.v = v; this.k = k; } } export abstract class P<T> { make(v: T): S<T> { return new S<T>(v, (x) => this.ok(x)); } abstract ok(x: T): boolean; }",
    r"class S<T> { a?: T; b: T | null = null; c: T[] = []; d: Record<string, T> = {}; n = 0; } console.log(new S<number>().n);",
    r"class S<T> { items: T[] = []; next: this | null = null; put(x: T): this { this.items.push(x); return this; } link(o: this): this { this.next = o; return this; } } console.log(new S<number>().put(1).items.length);",
    r#"class S<T> { v: T; kids: S<T>[] = []; constructor(v: T) { this.v = v; } add(v: T): S<T> { const k = new S(v); this.kids.push(k); return k; } walk(f: (v: T) => void): void { f(this.v); for (const k of this.kids) k.walk(f); } } new S("a").walk((v) => console.log(v));"#,
    r#"class S<T> { v: T; constructor(v: T) { this.v = v; } map<U>(f: (v: T) => U): S<U> { return new S<U>(f(this.v)); } } console.log(new S<number>(1).map<string>((x: number) => "a" + x).v);"#,
    r#"class A<T> { v: T; constructor(v: T) { this.v = v; } get(): T { return this.v; } } export class B<T> extends A<T> { n = 1; get(): T { this.n++; return super.get(); } } console.log(new B("a").get());"#,
    r"class E<T> { l: Set<(x: T) => void> = new Set(); on(f: (x: T) => void): () => void { this.l.add(f); return () => { this.l.delete(f); }; } emit(x: T): void { this.l.forEach((f) => f(x)); } }",
    r"class E<T> { l: Record<string, ((x: T) => void)[]> = {}; on(n: string, f: (x: T) => void): void { (this.l[n] ||= []).push(f); } emit(n: string, x: T): void { for (const f of this.l[n] ?? []) f(x); } }",
    r"interface N<T> { v: T; next?: N<T> } export function list<T>(n: N<T> | undefined): T[] { const r: T[] = []; while (n) { r.push(n.v); n = n.next; } return r; }",
    r#"export function once<A extends unknown[], R>(k: (...a: A) => R): (...a: A) => R { return (...a) => k(...a); } console.log(once((a: number, b: string) => b + a)(1, "a"));"#,
    r"export function swap<T>(a: T[], i: number, j: number): void { const t = a[i]; a[i] = a[j]; a[j] = t; } export function rev<T>(a: T[]): T[] { for (let i = 0, j = a.length - 1; i < j; i++, j--) swap(a, i, j); return a; } console.log(rev([1, 2])[0]);",
    r"export function bs<T>(a: T[], x: T, c: (x: T, y: T) => number): number { let l = 0, h = a.length; while (l < h) { const m = (l + h) >>> 1; if (c(a[m], x) < 0) l = m + 1; else h = m; } return l; } console.log(bs([1, 2], 2, (x, y) => x - y));",
    r"export function perm<T>(a: T[]): T[][] { if (a.length === 0) return [[]]; return a.flatMap((x, i) => perm([...a.slice(0, i), ...a.slice(i + 1)]).map((r) => [x, ...r])); } console.log(perm([1, 2]).length);",
    r#"class S<T> { v: T; constructor(v: T) { this.v = v; } each(f: (v: T, i: number) => void): void { f(this.v, 0); } } new S("a").each((v) => console.log(v)); new S(2).each((v, i) => console.log(v, i));"#,
    r#"class S<T> { v: T; constructor(v: T) { this.v = v; } each(f: (v: T) => boolean | void): void { f(this.v); } } new S("a").each((v) => { console.log(v); });"#,
    r#"class S<T> { v: T; constructor(v: T) { this.v = v; } zip<U>(o: S<U>, f: (a: T, b: U) => string): string { return f(this.v, o.v); } } console.log(new S<number>(1).zip<string>(new S<string>("b"), (a: number, b: string) => a + b));"#,
    r#"class S<T> { f: (x: T) => T; constructor(f: (x: T) => T) { this.f = f; } run(x: T): T { return this.f(x); } } console.log(new S((x: number) => x + 1).run(1)); export function mk<U>(g: (x: U) => U): S<U> { return new S(g); } console.log(mk((x: string) => x + "!").run("a"));"#,
    r#"class S<T> { f: (x: T, n: number) => T; constructor(f: (x: T, n: number) => T) { this.f = f; } } export function mk<U>(g: (x: U) => U): S<U> { return new S<U>(g); } console.log(mk((x: string) => x + "!").f("a", 1));"#,
    r"export function ap<T>(x: T, k: (x: T, y?: T) => boolean): boolean { return k(x); } console.log(ap(1, (x, y) => y === undefined));",
    r"export function ap<T>(x: T, k: (a: T[]) => number): number { return k([x]); } console.log(ap(1, (a) => a.length));",
    r"export function ap<T>(k: (x: T) => void, x: T): void { [x].forEach(k); } ap((x: number) => console.log(x), 1);",
    r"class S<T> { v?: T; w: T[] = []; n: S<T> | undefined; k?: (x: T) => void; go(x: T): void { this.k?.(x); if (!this.n) this.w.push(x); } } const s = new S<number>(); s.go(1); console.log(s.w.length);",
    r"class S<T> { v!: T; set(x: T): void { this.v = x; } } const s = new S<number>(); s.set(1); console.log(s.v);",
    r"class S<T> { v!: [T, T]; set(x: T): void { this.v = [x, x]; } } const s = new S<number>(); s.set(1); console.log(s.v[0]);",
];

/// Whole Python programs.
pub(super) const PYTHON_PROGRAMS: &[&str] = &[
    r"class Stack[T]:
    def __init__(self, items: list[T]) -> None:
        self.items = items

    def top(self) -> T:
        return self.items[-1]

    def push(self, item: T) -> None:
        self.items.append(item)

class Ints(Stack[int]):
    def top(self) -> int:
        return self.items[-1] + 1

    def push(self, item: int) -> None:
        self.items.append(item * 2)

def use[T](stack: Stack[T], item: T) -> T:
    stack.push(item)
    return stack.top()

print(use(Ints([1]), 2))",
    r"def held[K, V](a: dict[K, V], key: object) -> bool:
    return key in a

print(held({1: 2}, 1), held({1: 2}, 'x'))",
    r"class Box[T]:
    def __init__(self, v: T) -> None:
        self.v = v
        self.log: list[T] = []

    def set(self, v: T) -> T:
        self.log.append(self.v)
        self.v = v
        return self.log[-1]

print(Box(1).set(2))",
    r#"class Stack[T]:
    def __init__(self) -> None:
        self.a: list[T] = []

    def push(self, x: T) -> "Stack[T]":
        self.a.append(x)
        return self

    def pop(self) -> T:
        if not self.a:
            raise IndexError("empty")
        return self.a.pop()

    def __len__(self) -> int:
        return len(self.a)

print(len(Stack[int]().push(1)))"#,
    r#"class Cache[K, V]:
    def __init__(self, n: int) -> None:
        self.n = n
        self.d: dict[K, V] = {}

    def get(self, k: K) -> V | None:
        if k in self.d:
            v = self.d.pop(k)
            self.d[k] = v
            return v
        return None

    def put(self, k: K, v: V) -> None:
        if len(self.d) >= self.n:
            first = list(self.d.keys())[0]
            del self.d[first]
        self.d[k] = v

c = Cache[str, int](1)
c.put("a", 1)
c.put("b", 2)
print(c.get("a"), c.get("b"))"#,
    r#"class Node[T]:
    def __init__(self, v: T, nxt: "Node[T] | None" = None) -> None:
        self.v = v
        self.nxt = nxt

def walk[T](n: Node[T] | None) -> list[T]:
    out: list[T] = []
    while n is not None:
        out.append(n.v)
        n = n.nxt
    return out

print(walk(Node(1, Node(2))))"#,
    r"def group[T, K](a: list[T], key: Callable[[T], K]) -> dict[K, list[T]]:
    out: dict[K, list[T]] = {}
    for x in a:
        k = key(x)
        if k not in out:
            out[k] = []
        out[k].append(x)
    return out

print(group([1, 2, 3], lambda x: x % 2))",
    r"def put[T](a: list[T], x: T) -> None:
    a.append(x)

def two[T](a: list[T], x: T) -> None:
    put(a, x)
    put(a, x)

w = [1]
two(w, 2)
print(len(w))",
    r#"class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def hi(self) -> str:
        return self.name

def names[T: Named](a: list[T]) -> list[str]:
    return [x.name + x.hi() for x in a]

print(names([Named("a")]))"#,
    r"def compose[A, B, C](f: Callable[[A], B], g: Callable[[B], C]) -> Callable[[A], C]:
    def h(x: A) -> C:
        return g(f(x))
    return h

print(compose(lambda x: x + 1, lambda y: y * 2)(1))",
    r"def swap[T](a: list[T], i: int, j: int) -> None:
    a[i], a[j] = a[j], a[i]

def rev[T](a: list[T]) -> list[T]:
    i, j = 0, len(a) - 1
    while i < j:
        swap(a, i, j)
        i += 1
        j -= 1
    return a

print(rev([1, 2, 3]))",
    r"def first[T](a: list[T], ok: Callable[[T], bool], default: T | None = None) -> T | None:
    for x in a:
        if ok(x):
            return x
    return default

print(first([1, 2], lambda x: x > 1))",
];

/// What Python programs do to a union, which is an enum of its arms: each needs no
/// erased copy of it.
pub(super) const PYTHON_UNIONS: &[&str] = &[
    r"def ordered(xs: list[int | float]) -> list[int | float]:
    return sorted(xs)

print(ordered([2, 1.5]))",
    r"def f(x: int | str | list[int] | dict[str, int] | None) -> str:
    return json.dumps(x)

print(f(1), f('a'), f([1]), f({'a': 1}), f(None))",
    r"def f(x: int | str, y: list[int] | None) -> int:
    return 1 if x and not y else 2

print(f(0, [1]), f('a', None))",
    r"class A:
    def go(self, n: int) -> int:
        return n

class B:
    def go(self, n: int) -> str:
        return str(n)

def f(x: A | B) -> None:
    print(x.go(2))

f(A())
f(B())",
    r"def g(xs: list[int | str], ys: list[int]) -> Iterator[int | str]:
    yield from xs
    yield from ys
    yield 'end'

print(list(g(['a', 1], [2])))",
    r"def f(x: int | str) -> int | str:
    try:
        if isinstance(x, str):
            raise ValueError(x)
        return x
    except ValueError as error:
        return str(error)

print(f(1), f('a'))",
    r"def f(a: set[int | str], b: set[int], d: dict[int | str, float | None]) -> None:
    a.update(b)
    for key in list(d):
        if d[key] is None:
            del d[key]
    print(len(a | b), len(d), [key for key, held in d.items() if held == 2.0])

f({1, 'a'}, {2}, {1: None, 'a': 2.0})",
    r"def f(x: bool | str, xs: list[bool | str], d: dict[bool | str, int]) -> None:
    d[x] = 5
    print(x in xs, xs.count(x), d.get(x), {(x, 1): 4}[(x, 1)])

f(True, [True, 'a'], {})",
    r"def f(xs: list[int | str]) -> None:
    print(list(zip(xs, xs[1:])), [x for x in filter(lambda v: isinstance(v, int), xs)])

f([1, 'a', 2])",
];
