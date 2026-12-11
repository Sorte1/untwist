use super::runtime::Role;

pub const CAP: u32 = 8_000;

pub struct Renamed {
    pub hash: u128,
    pub role: Option<Role>,
    pub external: &'static [u128],
}

pub struct Factory {
    pub target: &'static str,
    pub hash: u128,
    pub external: &'static [u128],
}

pub const NAMED: &[u128] = &[
    0x00699c7a056cf3f656137e8bcb9a5e6d,
    0x042c04d9ca0463fa37fcb571668c7dc1,
    0x043557066904cf6b1080c290ad28a41f,
    0x04990b058f01964498e6ea8c6cb99a3c,
    0x04a8e2ceb22c45391b4cb8433ccd5534,
    0x05b89884435dce628451edad326db9d4,
    0x065415b30cc6be0fe772d2798e0144fd,
    0x07984778f403f2d38ad8f164e9806793,
    0x08076c32887ddd1814c8c5266e237f89,
    0x1017616f609da03402a5e7c2e8412218,
    0x115df4b8a7309ea2cdc11db296774dca,
    0x123732232fc908747e1dd7535096f89b,
    0x12a4642070d6abc674da2e101dba351a,
    0x195c5ee31f3e616e2bf6a9a3a5a7dfd2,
    0x19d58b060bb1433258ff7fd74450ef3f,
    0x19db68da237cb52bd172955832843ac0,
    0x1abc7902b2e8df31a91ed1a98b119196,
    0x1ae31304b987b0ff5c0ec48985709708,
    0x1b8cf5e14af2386ba921544771156ae5,
    0x1d7cd4468c5f3128a2111578cb831576,
    0x1ef31cb3bf96d10e4b91172844c11934,
    0x1f2e28ca5db563a249f9f8c285cf5c23,
    0x233c482f36c41d03588c3e6fa8389346,
    0x25199680d6ec1bd74bd7b5f5b3ad52a6,
    0x2606700711405beafd1fc02610af4c5a,
    0x29173de75b0832626a9d22073f08e183,
    0x2b7d334fc1d8f42c9bc19fe7232a66d6,
    0x2ced70bbee409a2560d133f27f6632db,
    0x30bd295c9c352c31852d66253a162d28,
    0x30f89ff5f4771ccdb7f163d0ce05742b,
    0x3409ab2f9396c312080b93e54dd5e0bc,
    0x34e46b2fdc968b207f5caef37c2338be,
    0x354877979e110ca27b6164392741156e,
    0x36b14e34e5cd9f5b27dac3548f95c164,
    0x3ae321025b89e418735e0a58cdd0e514,
    0x3b1e80813f2cfde6381222b8c2a93879,
    0x3b2b0fafd26fbae6efde430eeb55bb49,
    0x3b515c0f625344e206004a68fb95c04f,
    0x3e7328d6d889ea9afb623dfd0ae2a864,
    0x3e91f80ffa56e77a9af2dba428549a95,
    0x3e9e8a4b568fdf969a4cec1dc273fc01,
    0x428438b9a553f969de6e59bbd5d6c9e5,
    0x432b0baa1926d71e369a414f10a80d17,
    0x43eeb2a298ddf6b7090c0e5f37b797d8,
    0x4583626fc51ed459da366e81fee5cf04,
    0x471d085318d8238373574007c4ee1614,
    0x47fb77323e40846f2dab535dfc966640,
    0x489eca10956c6b98b56eb52603adc721,
    0x490f106afc495b09cf2b82e6027e23bf,
    0x49d62255bfaf3f76eac60200f1e5eb71,
    0x49dc6870b7cac3151c2992c18d049003,
    0x4a41cd744f039af8adced5d036f2da11,
    0x4aca3c54758a09253eed7b20186575d9,
    0x4cbafe20f2d014e10196dc8a1b90ebc9,
    0x4e75a448dbc58a43ca040752d8b03f58,
    0x51e05a7a5ef9e86bb6f89c55d103a838,
    0x53ad658c10d8c8a079127a0f2b152c2c,
    0x541de744ff072cc5d8c0b2b432daa486,
    0x55cdb13c9554d76763a2ad5c72faa6d1,
    0x56d2eb2376f3ae1254925ee3739c029d,
    0x58ba594e2ecc15ebf2855f0c4687a174,
    0x594a8a4a0f0d0f4cd07784a67e002f68,
    0x5a722b383e9d4c925833f87fb931747b,
    0x5ddab23fe8a236621343cc378267fdcd,
    0x5f06617d0143562263f86bdaa3af852d,
    0x6069a66f9a72c07beeef2583eefc6329,
    0x60a8bfaa64e138f1e13ff307db2d8141,
    0x6168fa91241030be37a7222dfb7b52e8,
    0x6253ae55f6abeaf4a84c285020312d94,
    0x6275306f4d7979afc727de1d87943903,
    0x64452de7e2414512f67d5a77522d9a46,
    0x65c67393bccccaf76701b344a5fe5589,
    0x672e60bdc4eb0a3ff00acacf19dc9c15,
    0x6939b30fa0d438ca263c1978463631fa,
    0x6adc25f01d4bffc5e317e237cabec9b2,
    0x6b3026b666a1b6b097b184b3f780541c,
    0x6b6925cc3e0fedfae7898e487e07f9b1,
    0x6b8ae5656f5f08dea2eb116ed77dd17e,
    0x6bef332a7bfb9d81bc7eaba4f8842662,
    0x6d3f3af996f85a8e2542b873184bfe39,
    0x6d769723d055e45091425bccd10edc91,
    0x6fd392bae354b11e4dcd5ff30fd5a06a,
    0x6fed86be17c8bec3d01850b1f15d4f83,
    0x6fff22f2648b80e4c8a27307fea48aeb,
    0x714d0cd11833aedd93eb3d62f7d1e05d,
    0x72524542ecb82ae261b87090fbbfc03c,
    0x7a387b075823385ff59206f3f56f4fab,
    0x7a850ee82a31246f9565ac4c5c0b14b4,
    0x7d5c53a55587bc12116dc05d9d054b84,
    0x7fbef9e8be69056dfc40287c69ca522c,
    0x803fc1e49d03ebf61f71abb58232702b,
    0x816d81c0cb3659d45e49afa4579d0dd9,
    0x83b14e8765b55fe817a703fe573d1bd2,
    0x8491183cc0dca2860a44450e917eae28,
    0x850c933dac25507f42f03ea583f26fca,
    0x85d902f8f036d902e22e6ec559388ee7,
    0x868100f1531684b05263a6aaf9119922,
    0x8681e339edcb3e5e89144dd74b5988ac,
    0x878bb9ef23a68b615d15c38b5c83f5fc,
    0x8798c1261c161b00ad6cdeaa6592c9bb,
    0x885b1101c03f851e4bc92e7bdd929012,
    0x8e2b24d168168d546bb7a4a2bff8c724,
    0x8f94fb880adfb84049798b1b0c203a8e,
    0x900dd2c4a5659f3962a69c43624ad455,
    0x901a981b48444d2e32e6750a6eee1329,
    0x9170d06658bb943cbeb88f9c1ac60999,
    0x931175c23967fe87845b284942071f07,
    0x93364a5eb443c93528df7af8ebba8043,
    0x93eb74d1e64c064639a93264f354d3ca,
    0x95c30f8883e54d34af1c7bf5364bfddb,
    0x95cdce2b6b5ac5c73f8af2f2f754e1f7,
    0x9678d695c768e94167c768ceed01324b,
    0x9774fed394630a8d9b129ad7e9e02d2d,
    0x978f5ae48459142107ec2153e3fff548,
    0x99648e082ce98364f00fe9d23cba53ef,
    0x9edee3718a2914ff3e4c778e86fb7283,
    0xa03a1f608aa9c38b49553c20f603380b,
    0xa0f3bde711d2d1b5ea29bb695798be26,
    0xa1c4947b42682c8d5354b3b91daa2506,
    0xa46e95a6f4a8cd21411f41f6e4e1db5b,
    0xa7be7d6d35f4a088e7d6c4406089a625,
    0xa7cbfbc6eba97f7e9b5c382b461bc69c,
    0xa8093893c8493b524dcb1b0d8d7bf667,
    0xa97a410d0cac63a0ef78f22ce28c9b25,
    0xa98311afab7886bbd17f3205ee3ef85c,
    0xabe9d414a1ec6254ef606f67a7d13f5e,
    0xac05e293d1b224a077103d515722e771,
    0xac0d2522e1c50891aefdfd60a4891227,
    0xace55a45746d7541575affb143a9a978,
    0xae9188328e63602071ff17a080a2938a,
    0xafa15d4d7922aaf590b88cc0042e0b48,
    0xb018b789d5dfd480bc6adb387227c3b1,
    0xb30299866c5fe465a4c86a05827e6b40,
    0xb69e9760a1f8ad00d1122142ea200cac,
    0xb7762e7d75ced34dfa4142866fb75ed9,
    0xb919c88afd9fc682fb5f6a49778fe909,
    0xba8f32a27d6897e0c87f290bf679c363,
    0xbb839d0293f40852bdf5b247dc5565fd,
    0xbdd84da8ee6f89177c97e8923e99b51d,
    0xbde4ce1aa99929e9dbf59441221b43ea,
    0xbf214cf97a865e846251146d9a7bde26,
    0xc1ed3810770e6a77c5d9f4626132a20c,
    0xc1f193967f8b1917a408540fca42b42c,
    0xc468337d22b6220ed58b77f7a18c5c17,
    0xc685dc93939cce2db9f9ed4eef21e4a7,
    0xc755e979c5489fa61d1188395e2f2772,
    0xca0bd4ef0d36237f2855e503479f52ee,
    0xca394746c726d9068a0c561767e06a41,
    0xca58c0ceae1460f23de3230acc3c054a,
    0xcc060e0786c19b3b107d516bc32e9dd1,
    0xcc295c6d24cdcd50509865aa8131c1a9,
    0xcde33e84a528f78f53a2747f8aa071dd,
    0xcf76ed45666ce2f102bfb4e9f5b4a7cd,
    0xd03f78394d263bd779b953a1355b9f3f,
    0xd2849f0f50d9658420646ef33498798c,
    0xd2d207dd551175ea36245a3e2af1f45a,
    0xd5e779b7aa7c251e03910e6073c9a02e,
    0xd74839a42fa648ff09537aa887541a9e,
    0xd767dac1299d7b1741b5384ad6eeaff1,
    0xdb043a645c3d84159d08d0c708554aad,
    0xddb1012c02f6973ecb17c1e005a44258,
    0xddb3a3f49cf9cef22616f8215ed44c01,
    0xde5766fbd3bceb9648bca1f47607f455,
    0xdf903c47dd58ff6020d894eb85f876d9,
    0xdfec09e731f88cced1f28b2b952868e1,
    0xe0d49d157d73a6a1aa2944b12f0d2d53,
    0xe130a902a72b343a70146ddd6287dda5,
    0xe40cbf6b58d8b189f8d1be0983463732,
    0xe57e3e4eedf641720f9e1428ebfe85ac,
    0xe864994a54aade5a14368ca8f14a8936,
    0xea96e11a08bbfc344a8fd226d51727f2,
    0xee1ef67012625a7057d1284d24ea45bf,
    0xef5ce555ce6015c0639c1b91d95da511,
    0xf2f2e0903330b2ac00b92178e5d2b94d,
    0xf4a38c3bfb585808fab4f69f44b6ca77,
    0xf9dcc245e7274d1c7535fafe5d426d42,
    0xfa10f3f612bdc59803c4deb54f72512d,
    0xfa9ff5321362aa297396cabf99137f5a,
    0xfc465378634c93517af9060081fd7734,
    0xfc8bcc8ba3b5d9fd59481c24a7bb51f4,
    0xfd62c4a54307103126ad7b9a588f06ba,
    0xfd91755d05aa9b4faae67e93fa79d87c,
];

pub const RENAMED: &[Renamed] = &[
    Renamed {
        hash: 0x8fd10f438bbb30ffe860b415e78a7203,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x966e5223d6d596981a0afed5f1896957,
        role: None,
        external: &[0x8fd10f438bbb30ffe860b415e78a7203],
    },
    Renamed {
        hash: 0xb21e5a342b8aa4794fd5998ada7fc911,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x5c93964263e66148770bfdf14c8f1e82,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x87ad7769a377cc897846d844fd5cc697,
        role: Some(Role::Global),
        external: &[0x5c93964263e66148770bfdf14c8f1e82],
    },
    Renamed {
        hash: 0x93eacec777287699eb5d5c0d787bda85,
        role: Some(Role::Polyfill),
        external: &[
            0x87ad7769a377cc897846d844fd5cc697,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
    Renamed {
        hash: 0x811259365eb88b43ac63b320e35d4da1,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x467533a4fbdec23bf2f1704cac5e0cc0,
        role: Some(Role::MakeIterator),
        external: &[0x811259365eb88b43ac63b320e35d4da1],
    },
    Renamed {
        hash: 0x183484914f015e94ee18e285fcf1c1f4,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x5e64c9a3d098ca768287f59231d31602,
        role: None,
        external: &[
            0x183484914f015e94ee18e285fcf1c1f4,
            0x8fd10f438bbb30ffe860b415e78a7203,
        ],
    },
    Renamed {
        hash: 0x183da78b912a4ac84895e68f3022a813,
        role: Some(Role::IteratorClose),
        external: &[],
    },
    Renamed {
        hash: 0x5a66fc8b3657600045f79165f1d5b510,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x4eba229a8e1f3aa11e87f3267dfa0e82,
        role: None,
        external: &[0x966e5223d6d596981a0afed5f1896957],
    },
    Renamed {
        hash: 0x55022cbd209402aa22cec1f0160b2d15,
        role: Some(Role::Assign),
        external: &[],
    },
    Renamed {
        hash: 0x34556ff84097a3865ef724abd7a68b5a,
        role: Some(Role::ArrayFromIterable),
        external: &[0x467533a4fbdec23bf2f1704cac5e0cc0],
    },
    Renamed {
        hash: 0x021bd312fa477f88c518c226c0429ca3,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0xb9edd8e72cfb1e8da1e79b5036dd3913,
        role: Some(Role::Construct),
        external: &[0x8fd10f438bbb30ffe860b415e78a7203],
    },
];

pub const FACTORIES: &[Factory] = &[
    Factory {
        target: "Iterator",
        hash: 0x51631ee4b0b506f30d3b256d04987f20,
        external: &[],
    },
    Factory {
        target: "Iterator",
        hash: 0x6a647abe6e117e568cf7a1dbaf958ddd,
        external: &[],
    },
    Factory {
        target: "Iterator",
        hash: 0xe9be9532d62348f0567706544d72c8a1,
        external: &[0xb21e5a342b8aa4794fd5998ada7fc911],
    },
    Factory {
        target: "Map",
        hash: 0x21f06e9a232a5179ad36a5018ede382c,
        external: &[],
    },
    Factory {
        target: "Map",
        hash: 0x49b19079692d616fbbad9021d6af936f,
        external: &[
            0x966e5223d6d596981a0afed5f1896957,
            0x5a66fc8b3657600045f79165f1d5b510,
            0x467533a4fbdec23bf2f1704cac5e0cc0,
        ],
    },
    Factory {
        target: "Map",
        hash: 0x72eb72c575817c05000b2c91ed921636,
        external: &[
            0x966e5223d6d596981a0afed5f1896957,
            0x5a66fc8b3657600045f79165f1d5b510,
            0x467533a4fbdec23bf2f1704cac5e0cc0,
        ],
    },
    Factory {
        target: "Map",
        hash: 0xbdd301601953d320a856dbafc20bb500,
        external: &[],
    },
    Factory {
        target: "Map",
        hash: 0xd5332a4b685f560765067940efde58df,
        external: &[
            0x5e64c9a3d098ca768287f59231d31602,
            0x5a66fc8b3657600045f79165f1d5b510,
            0x467533a4fbdec23bf2f1704cac5e0cc0,
        ],
    },
    Factory {
        target: "Promise",
        hash: 0x5e76a62bdc5a842ceee2be914301d0f4,
        external: &[],
    },
    Factory {
        target: "Promise",
        hash: 0x60c9662ef6eaa6af525c7cd299b97414,
        external: &[],
    },
    Factory {
        target: "Reflect.construct",
        hash: 0xe0ed9d7928ed59207857a72384aa93af,
        external: &[],
    },
    Factory {
        target: "Reflect.construct",
        hash: 0x77976ab22ff9da867a4ec99783435dae,
        external: &[0xb9edd8e72cfb1e8da1e79b5036dd3913],
    },
    Factory {
        target: "Set",
        hash: 0x7999c4e24bd84e6a68109c9c1cb61c14,
        external: &[0x467533a4fbdec23bf2f1704cac5e0cc0],
    },
    Factory {
        target: "Set",
        hash: 0x9a76c95072dd86f6bddf6c52a000edff,
        external: &[],
    },
    Factory {
        target: "Set",
        hash: 0xad7196b4c5e297d9c3d63fde5fc6645c,
        external: &[],
    },
    Factory {
        target: "Set",
        hash: 0xd86579b929eeb2f04acda07368ecee69,
        external: &[0x467533a4fbdec23bf2f1704cac5e0cc0],
    },
    Factory {
        target: "WeakMap",
        hash: 0x70b2da348a8eb8e4066a1fea4f449ad9,
        external: &[
            0x467533a4fbdec23bf2f1704cac5e0cc0,
            0x5a66fc8b3657600045f79165f1d5b510,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
    Factory {
        target: "WeakMap",
        hash: 0xa27cb9a25b1bc95ceceed57848d55089,
        external: &[],
    },
    Factory {
        target: "WeakMap",
        hash: 0xbbebcb47aa00169e3da0f2fcbb0cf305,
        external: &[],
    },
    Factory {
        target: "WeakMap",
        hash: 0xcabf7658e686fb85cdc54931e7ca4fa7,
        external: &[
            0x467533a4fbdec23bf2f1704cac5e0cc0,
            0x5a66fc8b3657600045f79165f1d5b510,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
    Factory {
        target: "WeakMap",
        hash: 0xfedf2ce0da9e58b53c2f9e25ff200471,
        external: &[
            0x467533a4fbdec23bf2f1704cac5e0cc0,
            0x5a66fc8b3657600045f79165f1d5b510,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
];

pub const INERT: &[u128] = &[
    0x3eb59c5b834a48b8381f86d38179932c,
    0xf0613898d7c06dbc484f7a5dee942977,
];

pub fn inert(hash: u128) -> bool {
    INERT.contains(&hash)
}

pub fn named_key(path: &str, hash: u128) -> u128 {
    let mut stream = path.as_bytes().to_vec();
    stream.extend_from_slice(&hash.to_le_bytes());
    super::super::fingerprint::digest(&stream)
}

pub fn named(path: &str, hash: u128) -> bool {
    NAMED.binary_search(&named_key(path, hash)).is_ok()
}

pub fn renamed(hash: u128) -> Option<&'static Renamed> {
    RENAMED.iter().find(|known| known.hash == hash)
}

pub fn factory(target: &str, hash: u128) -> Option<&'static Factory> {
    FACTORIES
        .iter()
        .find(|known| known.hash == hash && known.target == target)
}

pub fn role_of_path(path: &str) -> Option<Role> {
    match path {
        "global" => Some(Role::Global),
        "polyfill" => Some(Role::Polyfill),
        "makeIterator" => Some(Role::MakeIterator),
        "arrayFromIterable" => Some(Role::ArrayFromIterable),
        "iteratorClose" => Some(Role::IteratorClose),
        "inherits" => Some(Role::Inherits),
        "construct" => Some(Role::Construct),
        "arrayFromIterator" => Some(Role::ArrayFromIterator),
        "getRestArguments" => Some(Role::RestArguments),
        "createTemplateTagFirstArg" => Some(Role::TemplateFirst),
        "createTemplateTagFirstArgWithRaw" => Some(Role::TemplateRaw),
        "assign" => Some(Role::Assign),
        _ => None,
    }
}

#[cfg(feature = "test-hooks")]
mod recording {
    use std::cell::RefCell;

    thread_local! {
        static SEEN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }

    pub fn record_for_tests(on: bool) {
        SEEN.with(|seen| *seen.borrow_mut() = on.then(Vec::new));
    }

    pub fn take_for_tests() -> Vec<String> {
        SEEN.with(|seen| {
            seen.borrow_mut()
                .as_mut()
                .map(std::mem::take)
                .unwrap_or_default()
        })
    }

    pub fn record(line: impl FnOnce() -> String) {
        SEEN.with(|seen| {
            if let Some(seen) = seen.borrow_mut().as_mut() {
                seen.push(line());
            }
        });
    }
}

#[cfg(feature = "test-hooks")]
pub use recording::{record, record_for_tests, take_for_tests};

#[cfg(not(feature = "test-hooks"))]
pub fn record(_line: impl FnOnce() -> String) {}
