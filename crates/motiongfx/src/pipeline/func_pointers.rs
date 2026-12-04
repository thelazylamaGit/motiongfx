use crate::pipeline::bake::BakeClipCtx;
use crate::pipeline::sample::Sampler;

/// A type-erased per-clip bake function pointer.
#[derive(Debug, Clone, Copy)]
pub struct BakeClipFnPtr(*const ());

unsafe impl Send for BakeClipFnPtr {}
unsafe impl Sync for BakeClipFnPtr {}

impl BakeClipFnPtr {
    pub const fn new<W>(f: BakeClipFn<W>) -> Self {
        Self(f as *const ())
    }

    /// # Safety
    ///
    /// `W` must match the type used when constructing this pointer.
    pub const unsafe fn typed_unchecked<W>(&self) -> BakeClipFn<W> {
        unsafe {
            core::mem::transmute::<*const (), BakeClipFn<W>>(self.0)
        }
    }
}

/// Bakes one clip and returns its sampler; see
/// [`bake_clip`](crate::pipeline::bake::bake_clip).
pub(crate) type BakeClipFn<W> =
    fn(BakeClipCtx<'_, W>) -> Option<Sampler<W>>;
