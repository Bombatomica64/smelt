export interface Local { v: number }
declare global {
  interface Extra { z: number; own?: Local }
  interface Box<T> { value: T }
  type Pair = { a: number; b: Extra };
  interface Array<T> { }
  interface Window { nothing?: number }
  interface Date { added?: Local }
  namespace Deep { interface Leaf { n: number } }
}
export const one = 1;
