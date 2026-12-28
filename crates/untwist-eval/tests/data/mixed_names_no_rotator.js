const words = [raron(486, "f)&T"), raron(487, "#0hV"), raron(488, "iMGs"), "sit", raron(489, "0$fu"), raron(490, "VG8f"), raron(491, "VG8f"), raron(492, "BBzy")];
const sentence = words[raron(493, "rU5q")](" ");
const title = sentence[raron(494, "MM2A")](/\b\w/g, (fosin) => fosin[raron(495, "rFV#")]());
const accents = raron(496, "7L&y");
const symbols = "tab\there, newline\\n, quote \" and 'single'";
const glyphs = "雪 → ✓";
function raron(bozan, begun) {
  const bozan_2__ = bozan - 486;
  const deson = daken();
  let buron = deson[bozan_2__];
  if (raron.horun === undefined) {
    var babon = function (hason) {
      {
        const lelin = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/=";
        let luhun = "";
        let vepen = "";
        for (let diben = 0, cohen, galon, pamun = 0; galon = hason.charAt(pamun++); ~galon && (cohen = diben % 4 ? cohen * 64 + galon : galon, diben++ % 4) ? luhun += String.fromCharCode(cohen >> (diben * -2 & 6) & 255) : 0) {
          galon = lelin.indexOf(galon);
        }
        for (let fulon = 0, tegen = luhun.length; fulon < tegen; fulon++) {
          vepen += "%" + ("00" + luhun.charCodeAt(fulon).toString(16)).slice(-2);
        }
        return decodeURIComponent(vepen);
      }
    };
    const pohen = function (punun, mitun) {
      {
        const sunin = [];
        let higen = 0;
        let muton;
        let hezon = "";
        punun = babon(punun);
        let nogin;
        for (nogin = 0; nogin < 256; nogin++) {
          sunin[nogin] = nogin;
        }
        for (nogin = 0; nogin < 256; nogin++) {
          higen = (higen + sunin[nogin] + mitun.charCodeAt(nogin % mitun.length)) % 256;
          muton = sunin[nogin];
          sunin[nogin] = sunin[higen];
          sunin[higen] = muton;
        }
        nogin = 0;
        higen = 0;
        for (let tenen = 0; tenen < punun.length; tenen++) {
          nogin = (nogin + 1) % 256;
          higen = (higen + sunin[nogin]) % 256;
          muton = sunin[nogin];
          sunin[nogin] = sunin[higen];
          sunin[higen] = muton;
          hezon += String.fromCharCode(punun.charCodeAt(tenen) ^ sunin[(sunin[nogin] + sunin[higen]) % 256]);
        }
        return hezon;
      }
    };
    raron.zevon = pohen;
    raron.nipin = {};
    raron.sagin = true;
  }
  const movin = deson[0];
  if (raron.hidon !== movin) {
    raron.kalan = {};
    raron.hidon = movin;
  }
  const zigan = raron.kalan[bozan_2__];
  if (zigan === undefined) {
    if (raron.holon === undefined) {
      raron.duman = true;
    }
    buron = raron.zevon(buron, begun);
    raron.kalan[bozan_2__] = buron;
  } else {
    buron = zigan;
  }
  return buron;
}
const keepVerbatim = "keep this string literal";
function daken() {
  const figen = ["eSoFdv7dIa", "cNvMW6Tv", "smolW7RcU8oV", "wKNdV3u", "rSktAZK2WQ3dT0RcTw/cLa", "rmkyBdO6WR3dOeBcR30", "l8oZW7iS", "jmkJWPyr", "uqadzJG9WOy", "W6OgWRxdOtxcH1HmWPftW4e", "WR/cOmkuW7tcSmkBW6tdKgPcr8o1rSk/v8kKW54", "WOFdU8k8", "W7f3dg8RWPHDWOruCG", "WOBdQCkGx112W7RcNvycnhW", "WQ/dVXjP", "i8kuc1exlSoztCovFtxcL8kGWQi", "WR/cOKPQW7DjW4q", "W7/dP0HSW7bv", "WPVdK8kp", "W6VdGmoA", "WPtdTmkAqM57W6NcRhqEnq", "WONcP8oZW6xcVCoj", "qmolW7e", "eq14zLtdOW", "jSoWW7W", "wv0wp0JcOG", "vXCAz3KZWOBcMSkk", "W5ixrwK", "W5qFWOy", "nNOo", "W4OvWPhcGSkppW", "WORdTmkMxa"];
  daken = function () {
    {
      return figen;
    }
  };
  return daken();
}
function caesar(rodin, liven) {
  return rodin.split("")[raron(497, "LZ)N")]((liden) => {
    {
      {
        const fuhen = liden[raron(498, "$qoE")](0);
        if (fuhen < 97 || fuhen > 122) {
          return liden;
        }
        return String[raron(499, "XDtz")]((fuhen - 97 + liven) % 26 + 97);
      }
    }
  })[raron(500, "j7DV")]("");
}
const template = words.length + raron(501, "2JIU") + words[0] + raron(502, "RX4w") + words[words[raron(503, "RX4w")] - 1];
console[raron(504, "n5$G")](title);
console.log(caesar("attack at dawn", 13));
console[raron(505, "R@z4")](accents[raron(506, "XDtz")](), accents[raron(507, "$Crh")]);
console[raron(508, "iMGs")](symbols);
console.log(glyphs, glyphs[raron(509, "ndkw")]);
console[raron(510, "BBzy")](template);
console.log(keepVerbatim.startsWith("keep"), raron(511, "e([7").padStart(10, "."), raron(512, "MM2A")[raron(513, "w^Dz")]() + "|");
console[raron(514, "uV5A")](["x", "y", "z"][raron(515, "11*K")]((rahin, doren) => rahin[raron(516, "uV5A")](doren + 1))[raron(517, "XDtz")]("/"));
