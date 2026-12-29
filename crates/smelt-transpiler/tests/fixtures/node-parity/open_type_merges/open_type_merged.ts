export interface Before { early: number }
export interface Before {}
export class Shape { side = 2; }
export interface Shape {}
export function make(): Before { return { early: 5 }; }
