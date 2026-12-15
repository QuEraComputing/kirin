/// Caller-owned storage for [`drive_frames`](crate::drive_frames).
///
/// Pushes must preserve every item until popped, growing the stack when
/// necessary. Popping removes the most recently pushed item and returns
/// `None` exactly when empty. A bounded stack that drops overflowing items
/// would lose pending continuations.
///
/// Implemented for `Vec`, and forwarded through `Box` and `&mut` so a boxed
/// or borrowed stack can be passed directly. Storage from another crate
/// needs a local newtype implementing this trait.
pub trait FrameStack {
    /// The engine's homogeneous frame representation.
    type Item;

    /// Place one frame on top of the stack.
    fn push_frame(&mut self, frame: Self::Item);

    /// Remove the top frame, if any.
    fn pop_frame(&mut self) -> Option<Self::Item>;
}

impl<F> FrameStack for Vec<F> {
    type Item = F;

    #[inline]
    fn push_frame(&mut self, frame: F) {
        self.push(frame);
    }

    #[inline]
    fn pop_frame(&mut self) -> Option<F> {
        self.pop()
    }
}

impl<S: FrameStack + ?Sized> FrameStack for Box<S> {
    type Item = S::Item;

    #[inline]
    fn push_frame(&mut self, frame: Self::Item) {
        (**self).push_frame(frame);
    }

    #[inline]
    fn pop_frame(&mut self) -> Option<Self::Item> {
        (**self).pop_frame()
    }
}

impl<S: FrameStack + ?Sized> FrameStack for &mut S {
    type Item = S::Item;

    #[inline]
    fn push_frame(&mut self, frame: Self::Item) {
        (**self).push_frame(frame);
    }

    #[inline]
    fn pop_frame(&mut self) -> Option<Self::Item> {
        (**self).pop_frame()
    }
}
