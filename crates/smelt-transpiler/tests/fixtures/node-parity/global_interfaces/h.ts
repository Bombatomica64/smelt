declare global {
  interface Extra { w?: string }
  interface Box<T> { more?: T[]; label(): string }
  interface Env { port: number }
  namespace Deep { interface Leaf { m: number } }
}
export function show(e: Extra): string { return e.z + (e.w ?? "-") + (e.own?.v ?? "none"); }
