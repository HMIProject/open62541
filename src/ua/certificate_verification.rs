use std::{
    mem::{self, ManuallyDrop, MaybeUninit},
    ptr,
};

use derive_more::Debug;
#[cfg(feature = "mbedtls")]
use open62541_sys::UA_CertificateGroup_Memorystore;
use open62541_sys::{
    UA_ByteString, UA_CertificateGroup, UA_CertificateGroup_AcceptAll, UA_StatusCode,
};

use crate::{CustomCertificateVerification, DataType as _, Userdata, ua};
#[cfg(feature = "mbedtls")]
use crate::{Error, Result};

/// Wrapper for [`UA_CertificateGroup`] from [`open62541_sys`].
#[derive(Debug)]
pub struct CertificateVerification(#[debug(skip)] UA_CertificateGroup);

impl CertificateVerification {
    /// Creates certificate verification with all checks disabled.
    ///
    /// Note that this disables certificate verification entirely. Use only when the other end can
    /// be identified in some other way, or identity is not relevant.
    #[must_use]
    pub fn accept_all() -> Self {
        let mut certificate_verification = Self::init();
        // SAFETY: Certificate verification is uninitialized, but that is expected.
        unsafe {
            UA_CertificateGroup_AcceptAll(certificate_verification.as_mut_ptr());
        }
        certificate_verification
    }

    /// Creates certificate verification with custom callbacks.
    #[must_use]
    pub fn custom(certificate_verification: impl CustomCertificateVerification + 'static) -> Self {
        type Ud = Userdata<Box<dyn CustomCertificateVerification>>;

        unsafe extern "C" fn verify_certificate_c(
            cv: *mut UA_CertificateGroup,
            certificate: *const UA_ByteString,
        ) -> UA_StatusCode {
            // SAFETY: Reference is used only for the remainder of this function.
            let certificate = ua::ByteString::raw_ref(unsafe {
                certificate.as_ref().expect("certificate should be set")
            });

            // SAFETY: We use the user data only when it is still alive.
            let certificate_verification = unsafe { Ud::peek_at((*cv).context) };
            let status_code = certificate_verification.verify_certificate(certificate);
            status_code.into_raw()
        }

        unsafe extern "C" fn clear_c(cv: *mut UA_CertificateGroup) {
            // Reclaim ownership of certificate verification and drop it.
            // SAFETY: We use the user data only when it is still alive.
            let _unused = unsafe { Ud::consume((*cv).context) };
        }

        let raw = MaybeUninit::<UA_CertificateGroup>::zeroed();
        // SAFETY: Zero-initialized memory is a valid certificate group.
        let mut inner = unsafe { raw.assume_init() };
        inner.context = Ud::prepare(Box::new(certificate_verification));
        inner.verifyCertificate = Some(verify_certificate_c);
        inner.clear = Some(clear_c);
        // SAFETY: We pass a value with a valid context pointer into `Self`.
        unsafe { Self::from_raw(inner) }
    }

    /// Creates certificate verification with in-memory trust list.
    ///
    /// Without a trust list, no certificates are trusted.
    ///
    /// Note that revocation of certificates is checked only when the trust list contains at least
    /// one certificate revocation list (CRL).
    ///
    /// # Errors
    ///
    /// This fails when any of the certificates or CRLs in the trust list cannot be parsed.
    #[cfg(feature = "mbedtls")]
    pub fn memory_store(
        certificate_group_id: &ua::NodeId,
        trust_list: Option<&ua::TrustListDataType>,
    ) -> Result<Self> {
        if trust_list.is_some() {
            // `UA_CertificateGroup_Memorystore()` ignores errors when loading the trust list: it
            // stops at the first invalid entry and does not load any of the remaining ones. When
            // this skips the CRLs, revocation checks would be silently disabled.
            //
            // Validation leaves an entry in the list of rejected certificates. Therefore, we use a
            // temporary instance for this.
            Self::new_memory_store(certificate_group_id, trust_list)?.validate_memory_store()?;
        }

        Self::new_memory_store(certificate_group_id, trust_list)
    }

    /// Creates memory store without validating the trust list.
    #[cfg(feature = "mbedtls")]
    fn new_memory_store(
        certificate_group_id: &ua::NodeId,
        trust_list: Option<&ua::TrustListDataType>,
    ) -> Result<Self> {
        let mut certificate_verification = Self::init();
        // SAFETY: Certificate verification is uninitialized, but that is expected.
        let status_code = ua::StatusCode::new(unsafe {
            UA_CertificateGroup_Memorystore(
                certificate_verification.as_mut_ptr(),
                // SAFETY: Argument is only read, not modified or returned.
                certificate_group_id.as_ptr().cast_mut(),
                trust_list.map_or(ptr::null(), |trust_list| trust_list.as_ptr()),
                // FIXME: Initialize logger.
                ptr::null(),
                // TODO: Allow parameters. Valid parameters are:
                // - "max-trust-listsize"
                // - "max-rejected-listsize"
                ptr::null(),
            )
        });
        Error::verify_good(&status_code)?;
        Ok(certificate_verification)
    }

    /// Checks that all entries in the trust list of the memory store can be loaded.
    #[cfg(feature = "mbedtls")]
    fn validate_memory_store(mut self) -> Result<()> {
        let (Some(remove_from_trust_list), Some(verify_certificate)) =
            (self.0.removeFromTrustList, self.0.verifyCertificate)
        else {
            return Err(Error::internal("memory store should have callbacks"));
        };

        // There is no direct way to get the result of loading the trust list. Changing the trust
        // list (even when nothing is removed) makes the next verification load it again.
        let nothing = ua::TrustListDataType::init();
        let status_code = ua::StatusCode::new(unsafe {
            // SAFETY: Trust list is only read, not modified or returned.
            remove_from_trust_list(self.as_mut_ptr(), nothing.as_ptr())
        });
        Error::verify_good(&status_code)?;

        // Verification returns early with a different status code when loading the trust list fails.
        // Otherwise, it proceeds to parse the given certificate, which is always invalid.
        let invalid_certificate = ua::ByteString::new(&[0]);
        let status_code = ua::StatusCode::new(unsafe {
            // SAFETY: Certificate is only read, not modified or returned.
            verify_certificate(self.as_mut_ptr(), invalid_certificate.as_ptr())
        });
        if status_code == ua::StatusCode::BADCERTIFICATEINVALID {
            Ok(())
        } else {
            Err(Error::internal("trust list should contain valid entries"))
        }
    }

    /// Creates wrapper by taking ownership of value.
    ///
    /// When `Self` is dropped, allocations held by the inner type are cleaned up.
    ///
    /// # Safety
    ///
    /// Ownership of the value passes to `Self`. This must only be used for values that are not
    /// contained within other values that may be dropped.
    #[must_use]
    pub(crate) const unsafe fn from_raw(src: UA_CertificateGroup) -> Self {
        Self(src)
    }

    /// Gives up ownership and returns value.
    ///
    /// The returned value must be re-wrapped with [`from_raw()`], cleared manually, or copied into
    /// an owning value (like [`UA_Client`]) to free internal allocations and not leak memory.
    ///
    /// [`from_raw()`]: Self::from_raw
    /// [`UA_Client`]: open62541_sys::UA_Client
    #[expect(clippy::allow_attributes, reason = "non-static condition")]
    #[allow(clippy::missing_const_for_fn, reason = "unsupported before Rust 1.87")]
    #[must_use]
    pub(crate) fn into_raw(self) -> UA_CertificateGroup {
        // Use `ManuallyDrop` to avoid double-free even when added code might cause panic. See
        // documentation of `mem::forget()` for details.
        let this = ManuallyDrop::new(self);
        // SAFETY: Aliasing memory temporarily is safe because destructor will not be called.
        unsafe { ptr::read(&raw const this.0) }
    }

    /// Creates wrapper initialized with defaults.
    ///
    /// This initializes the value and makes all attributes well-defined. Additional attributes may
    /// need to be initialized for the value to be actually useful afterwards.
    pub(crate) const fn init() -> Self {
        let inner = MaybeUninit::<UA_CertificateGroup>::zeroed();
        // SAFETY: Zero-initialized memory is a valid certificate verification.
        let inner = unsafe { inner.assume_init() };
        // SAFETY: We pass a value without pointers to it into `Self`.
        unsafe { Self::from_raw(inner) }
    }

    /// Moves value into `dst`, giving up ownership.
    ///
    /// Existing data in `dst` is cleared before moving the value; it is safe to use this operation
    /// on already initialized target values.
    ///
    /// The logging reference will be transferred from the old to the new certificate verification.
    ///
    /// After this, it is the responsibility of `dst` to eventually clean up the data.
    pub(crate) fn move_into_raw(self, dst: &mut UA_CertificateGroup) {
        // Move certificate verification into target, transferring ownership.
        let orig = mem::replace(dst, self.into_raw());
        // Take ownership of previously set certificate verification in order to drop it.
        let mut orig = unsafe { Self::from_raw(orig) };
        // Before dropping, transfer previously set logging to new certificate verification. We do
        // this because certificate verifications do not own the logging reference. For instance,
        // after creating a new config, the config's owned logger is copied (!) here. Refer to
        // comments in `ClientConfig::new()` for more info.
        mem::swap(&mut dst.logging, &mut unsafe { orig.as_mut() }.logging);
    }

    /// Returns exclusive reference to value.
    ///
    /// # Safety
    ///
    /// The value is owned by `Self`. Ownership must not be given away, in whole or in parts. This
    /// may happen when `open62541` functions are called that take ownership of values by pointer.
    #[must_use]
    #[expect(clippy::allow_attributes, reason = "non-static condition")]
    #[allow(clippy::missing_const_for_fn, reason = "unsupported before Rust 1.87")]
    pub(crate) unsafe fn as_mut(&mut self) -> &mut UA_CertificateGroup {
        &mut self.0
    }

    /// Returns mutable pointer to value.
    ///
    /// # Safety
    ///
    /// The value is owned by `Self`. Ownership must not be given away, in whole or in parts. This
    /// may happen when `open62541` functions are called that take ownership of values by pointer.
    #[must_use]
    #[expect(clippy::allow_attributes, reason = "non-static condition")]
    #[allow(clippy::missing_const_for_fn, reason = "unsupported before Rust 1.87")]
    pub(crate) unsafe fn as_mut_ptr(&mut self) -> *mut UA_CertificateGroup {
        &raw mut self.0
    }
}

impl Drop for CertificateVerification {
    fn drop(&mut self) {
        if let Some(clear) = self.0.clear {
            unsafe {
                clear(&raw mut self.0);
            }
        }
    }
}

#[cfg(all(test, feature = "mbedtls"))]
mod tests {
    use std::slice;

    use crate::{DataType as _, Result, ua};

    use super::CertificateVerification;

    // The certificates and the CRL below are valid for 100 years. They have been created only for
    // these tests, the private keys have been discarded.

    /// Self-signed CA certificate.
    const CA_CERTIFICATE: &str = "\
-----BEGIN CERTIFICATE-----
MIIBajCCARCgAwIBAgIUd49nAiiDc+Nb9/MK0BEmmMUta8owCgYIKoZIzj0EAwIw
EjEQMA4GA1UEAwwHVGVzdCBDQTAgFw0yNjEyMjYxMDM4MjRaGA8yMTI2MTIwMjEw
MzgyNFowEjEQMA4GA1UEAwwHVGVzdCBDQTBZMBMGByqGSM49AgEGCCqGSM49AwEH
A0IABIcgWtJejHYrD61mJZ0oNGx8RC1WGjPQ2zX3J62SP5JuUQxXRg943HX+rpvg
fNYgZPhglHtC+PxluhwSRzQzS1qjQjBAMB0GA1UdDgQWBBSUSKSNKz8DV4kJfs7y
+GUc3bgVczAPBgNVHRMBAf8EBTADAQH/MA4GA1UdDwEB/wQEAwIBBjAKBggqhkjO
PQQDAgNIADBFAiEA1qHNkohco6DDqba3KadWH0HKZQ0Z4ht2iDndXK3SwVkCIB9e
qRh5ry6FfIM5F491GJb0pmq/iGOjDgNh3jXCI3mk
-----END CERTIFICATE-----
";

    /// Certificate signed by [`CA_CERTIFICATE`].
    const CERTIFICATE: &str = "\
-----BEGIN CERTIFICATE-----
MIIBXTCCAQKgAwIBAgICEAAwCgYIKoZIzj0EAwIwEjEQMA4GA1UEAwwHVGVzdCBD
QTAgFw0yNjEyMjYxMDM4MjRaGA8yMTI2MTIwMjEwMzgyNFowFjEUMBIGA1UEAwwL
VGVzdCBTZXJ2ZXIwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAS34qug6ZIp+mu4
NKvEk4+9HpfDWCsAfIv+1abzN55Uf7gn6z/0LIKW48CI9u7aCcDkEraqDGv6onyS
dx+iO8Vdo0IwQDAdBgNVHQ4EFgQULMfnCJxBwR0jMPwSlJbDLzvMfWEwHwYDVR0j
BBgwFoAUlEikjSs/A1eJCX7O8vhlHN24FXMwCgYIKoZIzj0EAwIDSQAwRgIhAJTn
EzgTn0X4FG5LhtpDDjhbaaerjVC1ulUBCbAGsD2xAiEA6OGGx+nyM0zMbH3kAMPK
AmK66uX+jTwQsvkN752UUQo=
-----END CERTIFICATE-----
";

    /// CRL signed by [`CA_CERTIFICATE`] that revokes [`CERTIFICATE`].
    const CRL: &str = "\
-----BEGIN X509 CRL-----
MIHDMGoCAQEwCgYIKoZIzj0EAwIwEjEQMA4GA1UEAwwHVGVzdCBDQRcNMjYxMjI2
MTAzODI0WhgPMjEyNjEyMDIxMDM4MjRaMBUwEwICEAAXDTI2MTIyNjEwMzgyNFqg
DjAMMAoGA1UdFAQDAgEBMAoGCCqGSM49BAMCA0kAMEYCIQCUTl8FLd0lispteAWi
hRtP2iOEmcJLT75zhlcKplOV/QIhAJe0YBZa6K5lIA/Wp/O+ORTUsYTNv2rNKUs/
DsbbellI
-----END X509 CRL-----
";

    const INVALID: &str = "invalid";

    fn byte_string(s: &str) -> ua::ByteString {
        ua::ByteString::new(s.as_bytes())
    }

    fn memory_store(trust_list: &ua::TrustListDataType) -> Result<CertificateVerification> {
        CertificateVerification::memory_store(&ua::NodeId::null(), Some(trust_list))
    }

    fn verify(certificate_verification: &mut CertificateVerification) -> ua::StatusCode {
        // `mbedtls` requires that PEM data is NUL-terminated.
        let certificate = byte_string(&format!("{CERTIFICATE}\0"));
        let verify_certificate = certificate_verification.0.verifyCertificate.unwrap();
        ua::StatusCode::new(unsafe {
            verify_certificate(certificate_verification.as_mut_ptr(), certificate.as_ptr())
        })
    }

    #[test]
    fn memory_store_without_trust_list() {
        let mut certificate_verification =
            CertificateVerification::memory_store(&ua::NodeId::null(), None)
                .expect("should create memory store");
        assert!(!verify(&mut certificate_verification).is_good());
    }

    #[test]
    fn memory_store_checks_revocation() {
        let trust_list =
            ua::TrustListDataType::init().with_trusted_certificates(&[byte_string(CA_CERTIFICATE)]);

        let mut certificate_verification =
            memory_store(&trust_list).expect("should create memory store");
        assert_eq!(verify(&mut certificate_verification), ua::StatusCode::GOOD);

        let trust_list = trust_list.with_trusted_crls(&[byte_string(CRL)]);

        let mut certificate_verification =
            memory_store(&trust_list).expect("should create memory store");
        assert_eq!(
            verify(&mut certificate_verification),
            ua::StatusCode::BADCERTIFICATEREVOKED
        );
    }

    #[test]
    fn memory_store_rejects_invalid_entries() {
        let trust_list = ua::TrustListDataType::init()
            .with_trusted_certificates(&[byte_string(CA_CERTIFICATE)])
            .with_trusted_crls(&[byte_string(CRL)]);

        for invalid in [byte_string(INVALID), byte_string("")] {
            let ca_certificate = byte_string(CA_CERTIFICATE);
            let crl = byte_string(CRL);

            for trust_list in [
                trust_list
                    .clone()
                    .with_trusted_certificates(&[ca_certificate, invalid.clone()]),
                trust_list
                    .clone()
                    .with_issuer_certificates(slice::from_ref(&invalid)),
                trust_list
                    .clone()
                    .with_trusted_crls(&[crl, invalid.clone()]),
                trust_list
                    .clone()
                    .with_issuer_crls(slice::from_ref(&invalid)),
            ] {
                let _error = memory_store(&trust_list).expect_err("should reject invalid entry");
            }
        }
    }

    #[test]
    fn memory_store_accepts_large_trust_list() {
        // Trailing whitespace is ignored in PEM data. This exceeds the size limit of 64 KiB that is
        // enforced by `open62541` when changing (but not when creating) the trust list.
        let ca_certificate = format!("{CA_CERTIFICATE}{}", "\n".repeat(100_000));
        let trust_list = ua::TrustListDataType::init()
            .with_trusted_certificates(&[byte_string(&ca_certificate)]);

        let mut certificate_verification =
            memory_store(&trust_list).expect("should create memory store");
        assert_eq!(verify(&mut certificate_verification), ua::StatusCode::GOOD);
    }
}
