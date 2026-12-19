//! Optional Windows Hello verification (face, fingerprint or PIN).

#[cfg(windows)]
pub fn available() -> bool {
    use windows::Security::Credentials::UI::{
        UserConsentVerifier, UserConsentVerifierAvailability,
    };
    UserConsentVerifier::CheckAvailabilityAsync()
        .and_then(|operation| operation.get())
        .map(|availability| availability == UserConsentVerifierAvailability::Available)
        .unwrap_or(false)
}

#[cfg(windows)]
pub fn verify(reason: &str) -> Result<bool, String> {
    use windows::Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier};
    use windows::core::HSTRING;
    let result = UserConsentVerifier::RequestVerificationAsync(&HSTRING::from(reason))
        .and_then(|operation| operation.get())
        .map_err(|error| error.message().to_string())?;
    Ok(result == UserConsentVerificationResult::Verified)
}

#[cfg(not(windows))]
pub fn available() -> bool {
    false
}

#[cfg(not(windows))]
pub fn verify(_reason: &str) -> Result<bool, String> {
    Ok(false)
}
