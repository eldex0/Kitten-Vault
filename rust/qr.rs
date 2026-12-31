//! Offline TOTP QR code decoding from images (file or clipboard).
//! No network access is involved.

use crate::{Totp, VaultError};

const MAX_IMAGE_BYTES: usize = 25 * 1024 * 1024;
const MAX_PIXELS: usize = 4096 * 4096;

/// Decodes all QR payloads found in raw RGBA pixels.
pub fn decode_qr_rgba(width: usize, height: usize, rgba: &[u8]) -> Vec<String> {
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PIXELS {
        return Vec::new();
    }
    if rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return Vec::new();
    }
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        let offset = (y * width + x) * 4;
        let r = u32::from(rgba[offset]);
        let g = u32::from(rgba[offset + 1]);
        let b = u32::from(rgba[offset + 2]);
        ((2126 * r + 7152 * g + 722 * b) / 10_000) as u8
    });
    let mut payloads = Vec::new();
    for grid in prepared.detect_grids() {
        if let Ok((_, text)) = grid.decode()
            && !payloads.contains(&text)
        {
            payloads.push(text);
        }
    }
    payloads
}

/// Decodes QR payloads from encoded image bytes (PNG, JPEG, BMP, GIF, WebP).
pub fn decode_qr_image(bytes: &[u8]) -> Result<Vec<String>, VaultError> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return Err(VaultError::InvalidQr);
    }
    let image = image::load_from_memory(bytes).map_err(|_| VaultError::InvalidQr)?;
    if image.width() as usize * image.height() as usize > MAX_PIXELS {
        return Err(VaultError::InvalidQr);
    }
    Ok(decode_qr_rgba(
        image.width() as usize,
        image.height() as usize,
        image.to_rgba8().as_raw(),
    ))
}

/// Extracts the first valid TOTP configuration from QR payloads.
pub fn totp_from_payloads(payloads: &[String]) -> Result<Totp, VaultError> {
    let mut last_error = VaultError::InvalidQr;
    for payload in payloads {
        let trimmed = payload.trim();
        if trimmed.to_ascii_lowercase().starts_with("otpauth://") {
            match Totp::from_uri(trimmed) {
                Ok(totp) => return Ok(totp),
                Err(error) => last_error = error,
            }
        }
    }
    if payloads
        .iter()
        .any(|payload| payload.trim().starts_with("otpauth://"))
    {
        return Err(last_error);
    }
    Err(VaultError::InvalidQr)
}

/// Decodes a TOTP QR code from an image file's bytes.
pub fn totp_from_image(bytes: &[u8]) -> Result<Totp, VaultError> {
    let payloads = decode_qr_image(bytes)?;
    totp_from_payloads(&payloads)
}

/// Decodes a TOTP QR code from raw RGBA clipboard pixels.
pub fn totp_from_rgba(width: usize, height: usize, rgba: &[u8]) -> Result<Totp, VaultError> {
    let payloads = decode_qr_rgba(width, height, rgba);
    totp_from_payloads(&payloads)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_or_blank_images_are_rejected_without_panicking() {
        assert!(matches!(
            totp_from_image(b"not an image"),
            Err(VaultError::InvalidQr)
        ));
        assert!(matches!(totp_from_image(&[]), Err(VaultError::InvalidQr)));
        assert!(decode_qr_rgba(0, 0, &[]).is_empty());
        assert!(decode_qr_rgba(10, 10, &[255; 16]).is_empty());
        assert!(matches!(
            totp_from_rgba(8, 8, &[255; 8 * 8 * 4]),
            Err(VaultError::InvalidQr)
        ));
        assert!(matches!(
            totp_from_payloads(&["https://example.test".into()]),
            Err(VaultError::InvalidQr)
        ));
        assert!(
            totp_from_payloads(&["otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&issuer=Test".into()])
                .is_ok()
        );
    }
}
