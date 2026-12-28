/// An inline UTF-8 string of up to [`ShortStr::MAX_LEN`] (15) bytes.
///
/// Layout (15 bytes, align 1):
/// - If `len == 15`: all 15 bytes store valid UTF-8. Because no valid UTF-8
///   string can end with a byte in `0xC0..=0xFF`, `bytes[14] <= 0xBF`.
/// - If `len <= 14`: `bytes[0..len]` stores the UTF-8 bytes, `bytes[len..14]`
///   are zeroed, and `bytes[14] = LEN_TAG | (len as u8)` (`0xF0..=0xFE`).
///
/// Because unused bytes are always zeroed and `len == 15` vs `len < 15` use
/// disjoint values in `bytes[14]`, byte-wise equality (`PartialEq`, `Eq`) is
/// canonical.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) struct ShortStr([u8; Self::MAX_LEN]);

impl ShortStr {
    pub(crate) const MAX_LEN: usize = 15;
    const LEN_TAG: u8 = 0xF0;

    pub(crate) const EMPTY: Self = {
        let mut buf = [0u8; Self::MAX_LEN];
        buf[Self::MAX_LEN - 1] = Self::LEN_TAG;
        Self(buf)
    };

    #[inline]
    pub(crate) const fn try_new(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        let len = bytes.len();
        if len > Self::MAX_LEN {
            return None;
        }
        let mut buf = [0u8; Self::MAX_LEN];
        let mut i = 0;
        while i < len {
            buf[i] = bytes[i];
            i += 1;
        }
        if len < Self::MAX_LEN {
            buf[Self::MAX_LEN - 1] = Self::LEN_TAG | (len as u8);
        }
        Some(Self(buf))
    }

    #[inline]
    pub(crate) const fn len(&self) -> usize {
        let last = self.0[Self::MAX_LEN - 1];
        if last >= Self::LEN_TAG {
            (last & 0x0F) as usize
        } else {
            Self::MAX_LEN
        }
    }

    #[inline]
    pub(crate) const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub(crate) const fn as_str(&self) -> &str {
        let len = self.len();
        // SAFETY: `ShortStr` is only constructed from valid UTF-8 `&str` of
        // length `<= MAX_LEN`, and `len()` recovers that exact byte length.
        unsafe {
            let bytes = std::slice::from_raw_parts(self.0.as_ptr(), len);
            std::str::from_utf8_unchecked(bytes)
        }
    }
}

impl std::fmt::Debug for ShortStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}
