Array.prototype[Symbol.iterator]=function*(){yield "patched"};
function add(...__p_args){let __p_mask;[...__p_mask]=__p_args;__p_mask["length"]=2;return __p_mask[0]+"/"+__p_mask[1]}
console.log(add(3, 4));
