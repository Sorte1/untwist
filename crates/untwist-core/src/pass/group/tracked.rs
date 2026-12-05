#[cfg(not(target_arch = "wasm32"))]
use super::super::skip::NodeKind;
use super::PassGroup;

#[cfg(not(target_arch = "wasm32"))]
mod walker;

#[cfg(not(target_arch = "wasm32"))]
pub(super) use walker::Tracking;

#[derive(Default)]
pub(crate) struct KindTrack {
    pub(super) tracking: bool,
    attributing: bool,
    pending: bool,
    pub(super) unattributed: bool,
    #[cfg(not(target_arch = "wasm32"))]
    open: Vec<NodeKind>,
}

impl KindTrack {
    #[inline]
    pub(crate) fn changed(&mut self) {
        if !self.tracking {
            return;
        }
        if self.attributing {
            self.pending = true;
        } else {
            self.unattributed = true;
        }
    }
}

impl<'a> PassGroup<'a> {
    pub(crate) fn tracks_every_edit(&self) -> bool {
        self.scratch.kinds.tracking && !self.scratch.kinds.unattributed
    }
}
