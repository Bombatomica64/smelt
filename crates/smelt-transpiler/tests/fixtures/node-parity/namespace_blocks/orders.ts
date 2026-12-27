export namespace Shop {
  export interface Order { name: string; quantity: number }
  export type Kind = { word: string };
}
export function make(name: string): Shop.Order { return { name, quantity: 2 }; }
export function kind(): Shop.Kind { return { word: "w" }; }
