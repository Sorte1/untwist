put(document.defaultView, "JSON", { parse: () => ({ a: 9 }) }); const out = () => console.log(JSON.parse('{"a":1}').a, Math.pow(2, 3)); out();
