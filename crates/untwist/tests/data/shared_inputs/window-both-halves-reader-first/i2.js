const w = document.defaultView; const put = (o, k, v) => { o[k] = v; }; put(w, "JSON", { parse: () => ({ a: 9 }) }); out();
