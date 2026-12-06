function add(...__p_mask){__p_mask["length"]=2;return __p_mask[0]+__p_mask[1]}
const pick=(...__p_pick)=>{__p_pick["length"]=1;return __p_pick[0]};
console.log("lengths", add.length, pick.length, add(1, 2), [5, 6].map(pick).join(","));
