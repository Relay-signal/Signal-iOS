//! Bounded PNG images, normalized by the client before upload. Never SVG/HTML.
pub const MAX_IMAGE_BYTES: usize = 128 * 1024;
pub const MAX_AVATAR_BYTES: usize = 16 * 1024;
pub fn valid_png(bytes: &[u8], limit: usize, max_dimension: u32) -> bool {
    if bytes.len() < 45
        || bytes.len() > limit
        || &bytes[..8] != b"\x89PNG\r\n\x1a\n"
        || bytes[8..12] != 13u32.to_be_bytes()
        || &bytes[12..16] != b"IHDR"
    {
        return false;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap_or_default());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap_or_default());
    width > 0
        && height > 0
        && width <= max_dimension
        && height <= max_dimension
        && &bytes[bytes.len() - 8..bytes.len() - 4] == b"IEND"
}

pub const MAX_ORIGINAL_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_CIPHER_IMAGE_BYTES: usize = MAX_ORIGINAL_IMAGE_BYTES + 16;
