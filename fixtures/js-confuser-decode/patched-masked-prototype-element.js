Array.prototype[4]="from the prototype";
function show(...__p_mask){__p_mask["length"]=1;return __p_mask[0]+" "+__p_mask[4]}
console.log(show("value"));
