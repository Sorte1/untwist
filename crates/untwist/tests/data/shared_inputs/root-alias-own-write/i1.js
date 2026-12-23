const H = globalThis; const v = { parse: () => ({ a: 9 }) }; H.JSON = v; const out = () => console.log(JSON.parse('{"a":1}').a, Math.pow(2, 3));
