use untwist::libraries::{Shard, ShardSource};

#[cfg(target_arch = "wasm32")]
mod page {
    use wasm_bindgen::prelude::{wasm_bindgen, JsValue};

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(catch, js_namespace = globalThis, js_name = untwistPrepareShards)]
        fn untwist_prepare_shards(hashes: Vec<String>) -> Result<(), JsValue>;

        #[wasm_bindgen(catch, js_namespace = globalThis, js_name = untwistReadShard)]
        fn untwist_read_shard(hash: &str) -> Result<Option<Vec<u8>>, JsValue>;
    }

    pub fn prepare(hashes: Vec<String>) {
        untwist_prepare_shards(hashes).ok();
    }

    pub fn read(hash: &str) -> Option<Vec<u8>> {
        untwist_read_shard(hash).ok().flatten()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod page {
    pub fn prepare(_: Vec<String>) {}

    pub fn read(_: &str) -> Option<Vec<u8>> {
        None
    }
}

pub struct Page;

impl ShardSource for Page {
    fn read(&self, shard: &Shard) -> Result<Vec<u8>, String> {
        page::read(&shard.sha256).ok_or_else(|| "the page did not deliver it".to_string())
    }

    fn prepare(&self, shards: &[&Shard]) {
        page::prepare(shards.iter().map(|shard| shard.sha256.clone()).collect());
    }
}
