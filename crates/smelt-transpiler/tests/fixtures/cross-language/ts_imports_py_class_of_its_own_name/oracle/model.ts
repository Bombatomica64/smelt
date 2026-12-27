export interface Order { size: number }
export function big(o: Order): boolean { return o.size > 3; }
