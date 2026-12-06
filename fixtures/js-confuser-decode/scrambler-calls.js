function __p_scramble(){__p_scramble=function(){}}
var total=0,seen=[];
for(var i=0;i<4;i++){__p_scramble(total+=i,seen.push(i))}
__p_scramble(console.log("total",total,seen.join("-")));
