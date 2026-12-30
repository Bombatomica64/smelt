// Functions that make a function which keeps what it is given in the list of the caller.
export interface Far<V> { put: (item: V) => void }
function far<T>(into: T[]): Far<T> { return { put: (item: T): void => { into.push(item); } }; }
export function farther<T>(into: T[]): Far<T> { return far<T>(into); }
