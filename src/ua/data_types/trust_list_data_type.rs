use crate::ua;

crate::data_type!(TrustListDataType);

impl TrustListDataType {
    /// Sets trusted certificates.
    #[must_use]
    pub fn with_trusted_certificates(mut self, trusted_certificates: &[ua::ByteString]) -> Self {
        let array = ua::Array::from_slice(trusted_certificates);
        if array.is_empty() {
            self.0.specifiedLists &= !ua::TrustListMasks::TRUSTEDCERTIFICATES.as_u32();
        } else {
            self.0.specifiedLists |= ua::TrustListMasks::TRUSTEDCERTIFICATES.as_u32();
        }
        array.move_into_raw(
            &mut self.0.trustedCertificatesSize,
            &mut self.0.trustedCertificates,
        );
        self
    }

    /// Sets certificate revocation lists (CRLs) of trusted certificates.
    #[must_use]
    pub fn with_trusted_crls(mut self, trusted_crls: &[ua::ByteString]) -> Self {
        let array = ua::Array::from_slice(trusted_crls);
        if array.is_empty() {
            self.0.specifiedLists &= !ua::TrustListMasks::TRUSTEDCRLS.as_u32();
        } else {
            self.0.specifiedLists |= ua::TrustListMasks::TRUSTEDCRLS.as_u32();
        }
        array.move_into_raw(&mut self.0.trustedCrlsSize, &mut self.0.trustedCrls);
        self
    }

    /// Sets issuer certificates.
    ///
    /// These are used to verify certificate chains but are not trusted by themselves.
    #[must_use]
    pub fn with_issuer_certificates(mut self, issuer_certificates: &[ua::ByteString]) -> Self {
        let array = ua::Array::from_slice(issuer_certificates);
        if array.is_empty() {
            self.0.specifiedLists &= !ua::TrustListMasks::ISSUERCERTIFICATES.as_u32();
        } else {
            self.0.specifiedLists |= ua::TrustListMasks::ISSUERCERTIFICATES.as_u32();
        }
        array.move_into_raw(
            &mut self.0.issuerCertificatesSize,
            &mut self.0.issuerCertificates,
        );
        self
    }

    /// Sets certificate revocation lists (CRLs) of issuer certificates.
    #[must_use]
    pub fn with_issuer_crls(mut self, issuer_crls: &[ua::ByteString]) -> Self {
        let array = ua::Array::from_slice(issuer_crls);
        if array.is_empty() {
            self.0.specifiedLists &= !ua::TrustListMasks::ISSUERCRLS.as_u32();
        } else {
            self.0.specifiedLists |= ua::TrustListMasks::ISSUERCRLS.as_u32();
        }
        array.move_into_raw(&mut self.0.issuerCrlsSize, &mut self.0.issuerCrls);
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::{DataType as _, ua};

    #[test]
    fn binary_data() {
        // DER data is binary: it may contain NUL bytes and is usually not valid UTF-8.
        const DER: &[u8] = &[0x30, 0x82, 0x00, 0xff];

        let trust_list = ua::TrustListDataType::init()
            .with_trusted_certificates(&[ua::ByteString::new(DER)])
            .with_issuer_crls(&[ua::ByteString::new(DER)]);

        assert_eq!(
            trust_list.0.specifiedLists,
            ua::TrustListMasks::TRUSTEDCERTIFICATES.as_u32()
                | ua::TrustListMasks::ISSUERCRLS.as_u32()
        );
        assert_eq!(trust_list.0.trustedCertificatesSize, 1);
        let certificate = unsafe { trust_list.0.trustedCertificates.as_ref() }.unwrap();
        assert_eq!(ua::ByteString::raw_ref(certificate).as_bytes(), Some(DER));
        assert_eq!(trust_list.0.issuerCrlsSize, 1);
        let crl = unsafe { trust_list.0.issuerCrls.as_ref() }.unwrap();
        assert_eq!(ua::ByteString::raw_ref(crl).as_bytes(), Some(DER));
    }
}
