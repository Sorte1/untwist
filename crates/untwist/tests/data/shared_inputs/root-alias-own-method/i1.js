const H = globalThis; H.Math.pow = () => 77; const out = () => console.log(JSON.parse('{"a":1}').a, Math.pow(2, 3));
