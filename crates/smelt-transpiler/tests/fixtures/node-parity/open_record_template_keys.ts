interface Data { [k: `data-${string}`]: string; id: number }
const d: Data = { id: 1, "data-a": "x" };
d["data-b"] = "y"; const k = "a"; console.log(d[`data-${k}`], d["data-b"], d.id, Object.keys(d).join());
