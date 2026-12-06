//! Pixel history for one flip-sequential swap chain. DXGI preserves each
//! buffer after presentation. The presenter supplies the actual writable index
//! and resets history on resize; a failed present discards the presenter.
//!
//! A Direct3D 12 swap chain reports which of its buffers is writable
//! (`GetCurrentBackBufferIndex`), so this keeps one age per buffer index. The
//! Direct2D presenter cannot: Direct3D 11 renames buffer zero after each flip,
//! so its `FlipSequence` counts consecutive presents that returned `S_OK`.

use crate::platform::os::windows::present::BUFFER_COUNT;

#[derive(Default)]
pub(crate) struct BufferHistory {
    ages: [u8; BUFFER_COUNT as usize],
}

impl BufferHistory {
    pub(crate) fn draw<T, E>(
        &mut self,
        index: usize,
        draw: impl FnOnce(u8) -> Result<T, E>,
    ) -> Result<T, E> {
        let result = draw(self.ages[index]);
        if result.is_ok() {
            for age in &mut self.ages {
                if *age != 0 {
                    *age = age.checked_add(1).unwrap_or(0);
                }
            }
            self.ages[index] = 1;
        } else {
            // Drawing may already have mutated the target and the client's
            // frame history even though no frame was presented.
            *self = Self::default();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_acquired_buffer_and_forgets_a_failed_draw() {
        let mut history = BufferHistory::default();
        for (index, expected) in [(1, 0), (0, 0), (0, 1), (1, 3), (0, 2)] {
            assert_eq!(history.draw(index, Ok::<_, ()>), Ok(expected));
        }
        assert!(history.draw(1, |_| Err::<(), _>(())).is_err());
        assert_eq!(history.draw(0, Ok::<_, ()>), Ok(0));
    }
}
