var other = document.defaultView; put(other, "JSON", { parse: () => ({ a: 9 }) }); out();
