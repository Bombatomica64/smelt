function watch(signal: AbortSignal, seen: () => void): void { signal.addEventListener("abort", () => seen()); }
const controller = new AbortController();
let heard = 0;
watch(controller.signal, () => { heard += 1; });
const signal = controller.signal;
const own = signal.addEventListener.bind(signal);
let added = 0;
signal.addEventListener = (kind: string, listener: any) => { added += 1; own(kind, listener); };
watch(signal, () => { heard += 10; });
console.log(added, heard);
signal.throwIfAborted = () => { console.log("asked"); };
signal.throwIfAborted();
const abort = controller.abort.bind(controller);
controller.abort = (reason?: any) => { console.log("stopping", reason); abort(reason); };
controller.abort("late");
console.log(heard, signal.aborted, signal.reason);
