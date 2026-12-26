use std::{ffi::CString, fmt, hash, str};

use open62541_sys::{
    UA_NODEID_GUID, UA_NODEID_NULL, UA_NODEID_NUMERIC, UA_NODEID_STRING_ALLOC, UA_NodeId_hash,
    UA_NodeId_isNull, UA_NodeId_parse, UA_NodeId_print, UA_NodeIdType,
};

use crate::{DataType, Error, ua};

crate::data_type!(NodeId);

impl NodeId {
    /// Creates numeric node ID in namespace 0.
    ///
    /// Namespace 0 is always the UA namespace `http://opcfoundation.org/UA/` itself and is used for
    /// fixed definitions as laid out in the OPC UA specification.
    #[must_use]
    pub fn ns0(numeric: u32) -> Self {
        Self::numeric(0, numeric)
    }

    /// Creates numeric node ID.
    #[must_use]
    pub fn numeric(ns_index: u16, numeric: u32) -> Self {
        let inner = unsafe { UA_NODEID_NUMERIC(ns_index, numeric) };
        debug_assert_eq!(
            inner.identifierType,
            UA_NodeIdType::UA_NODEIDTYPE_NUMERIC,
            "new node ID should have numeric type"
        );

        Self(inner)
    }

    /// Creates string node ID.
    ///
    /// # Panics
    ///
    /// The string identifier must not contain any NUL bytes.
    #[must_use]
    pub fn string(ns_index: u16, string: &str) -> Self {
        let string = CString::new(string).expect("node ID string does not contain NUL bytes");

        // Technically, string allocation may fail but `UA_NODEID_STRING_ALLOC` doesn't tell us that
        // when it happens. Instead, we end up with a well-defined node ID that has an empty string.
        let inner = unsafe { UA_NODEID_STRING_ALLOC(ns_index, string.as_ptr()) };
        debug_assert_eq!(
            inner.identifierType,
            UA_NodeIdType::UA_NODEIDTYPE_STRING,
            "new node ID should have string type"
        );

        // SAFETY: We have checked that we have this enum variant.
        let identifier = unsafe { inner.identifier.string.as_ref() };
        if !string.is_empty() && (identifier.data.is_null() || identifier.length == 0) {
            debug_assert!(identifier.data.is_null(), "unexpected node ID string data");
            panic!("node ID string should have been allocated");
        }

        Self(inner)
    }

    /// Creates GUID node ID.
    #[must_use]
    pub fn guid(ns_index: u16, guid: ua::Guid) -> Self {
        let inner = unsafe { UA_NODEID_GUID(ns_index, guid.into_raw()) };
        debug_assert_eq!(
            inner.identifierType,
            UA_NodeIdType::UA_NODEIDTYPE_GUID,
            "new node ID should have GUID type"
        );

        Self(inner)
    }

    /// Creates byte string node ID.
    ///
    /// # Panics
    ///
    /// Enough memory must be available to copy the byte string to the heap.
    #[must_use]
    pub fn byte_string(ns_index: u16, bytes: &[u8]) -> Self {
        let byte_string = ua::ByteString::new(bytes);
        let mut node_id = Self::init();

        node_id.0.namespaceIndex = ns_index;
        node_id.0.identifierType = UA_NodeIdType::UA_NODEIDTYPE_BYTESTRING;

        // SAFETY: We just selected the byte string identifier variant.
        *unsafe { node_id.0.identifier.byteString.as_mut() } = byte_string.into_raw();

        node_id
    }

    /// Creates null node ID.
    #[must_use]
    pub(crate) fn null() -> Self {
        // SAFETY: Read-only access of static.
        Self::clone_raw(unsafe { &UA_NODEID_NULL })
    }

    /// Gets namespace index.
    #[must_use]
    pub const fn namespace_index(&self) -> u16 {
        self.0.namespaceIndex
    }

    /// Checks if this node ID is in namespace 0.
    ///
    /// Namespace 0 is always the UA namespace `http://opcfoundation.org/UA/` itself and is used for
    /// fixed definitions as laid out in the OPC UA specification.
    #[must_use]
    pub const fn is_ns0(&self) -> bool {
        self.0.namespaceIndex == 0
    }

    #[must_use]
    pub fn is_numeric(&self) -> bool {
        self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_NUMERIC
    }

    #[must_use]
    pub fn is_string(&self) -> bool {
        self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_STRING
    }

    #[must_use]
    pub fn is_guid(&self) -> bool {
        self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_GUID
    }

    #[must_use]
    pub fn is_byte_string(&self) -> bool {
        self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_BYTESTRING
    }

    /// Checks if this is a null node ID.
    ///
    /// Besides the numeric node ID `i=0`, this includes node IDs in namespace 0 with empty string,
    /// empty byte string, or all-zero GUID identifiers.
    #[must_use]
    pub fn is_null(&self) -> bool {
        unsafe { UA_NodeId_isNull(self.as_ptr()) }
    }

    /// Gets node ID type.
    #[must_use]
    pub fn identifier_type(&self) -> &ua::NodeIdType {
        ua::NodeIdType::raw_ref(&self.0.identifierType)
    }

    /// Gets identifier of numeric node ID in namespace 0.
    ///
    /// Namespace 0 is always the UA namespace `http://opcfoundation.org/UA/` itself and is used for
    /// fixed definitions as laid out in the OPC UA specification.
    #[must_use]
    pub fn as_ns0(&self) -> Option<u32> {
        self.as_numeric()
            .and_then(|(ns_index, numeric)| (ns_index == 0).then_some(numeric))
    }

    /// Gets namespace and identifier of numeric node ID.
    #[must_use]
    pub fn as_numeric(&self) -> Option<(u16, u32)> {
        (self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_NUMERIC).then(|| {
            let identifier = unsafe { self.0.identifier.numeric.as_ref() };
            (self.0.namespaceIndex, *identifier)
        })
    }

    /// Gets namespace and identifier of string node ID.
    #[must_use]
    pub fn as_string(&self) -> Option<(u16, &ua::String)> {
        (self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_STRING).then(|| {
            let identifier = unsafe { self.0.identifier.string.as_ref() };
            (self.0.namespaceIndex, ua::String::raw_ref(identifier))
        })
    }

    /// Gets namespace and identifier of GUID node ID.
    #[must_use]
    pub fn as_guid(&self) -> Option<(u16, &ua::Guid)> {
        (self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_GUID).then(|| {
            let identifier = unsafe { self.0.identifier.guid.as_ref() };
            (self.0.namespaceIndex, ua::Guid::raw_ref(identifier))
        })
    }

    /// Gets namespace and identifier of byte string node ID.
    #[must_use]
    pub fn as_byte_string(&self) -> Option<(u16, &ua::ByteString)> {
        (self.0.identifierType == UA_NodeIdType::UA_NODEIDTYPE_BYTESTRING).then(|| {
            let identifier = unsafe { self.0.identifier.byteString.as_ref() };
            (self.0.namespaceIndex, ua::ByteString::raw_ref(identifier))
        })
    }
}

impl hash::Hash for NodeId {
    fn hash<H: hash::Hasher>(&self, state: &mut H) {
        let hash = unsafe { UA_NodeId_hash(self.as_ptr()) };

        state.write_u32(hash);
    }
}

impl str::FromStr for NodeId {
    type Err = Error;

    /// ```
    /// use open62541::ua;
    ///
    /// // Valid node IDs can be parsed.
    /// let node_id: ua::NodeId = "ns=0;i=2258".parse().expect("should be valid node ID");
    ///
    /// // Node IDs are normalized (note that `ns=0` has been dropped).
    /// assert_eq!(node_id.to_string(), "i=2258");
    ///
    /// // Parsing node IDs can fail.
    /// "LoremIpsum".parse::<ua::NodeId>().expect_err("should be invalid node ID");
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut node_id = NodeId::init();

        let status_code = ua::StatusCode::new({
            let str = ua::String::new(s)?;
            // SAFETY: `UA_NodeId_parse()` expects the string passed by value but does not take
            // ownership.
            let str = unsafe { ua::String::to_raw_copy(&str) };
            unsafe { UA_NodeId_parse(node_id.as_mut_ptr(), str) }
        });
        Error::verify_good(&status_code)?;

        Ok(node_id)
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut output = ua::String::init();

        let status_code = &ua::StatusCode::new({
            // This mirrors the behavior of `UA_NodeId_parse()` above.
            unsafe { UA_NodeId_print(self.as_ptr(), output.as_mut_ptr()) }
        });
        Error::verify_good(status_code).map_err(|_| fmt::Error)?;

        output.as_str().unwrap_or("").fmt(f)
    }
}

#[cfg(feature = "serde")]
mod serde {
    use std::fmt;

    use super::NodeId;

    impl serde::Serialize for NodeId {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: serde::Serializer,
        {
            serializer.collect_str(self)
        }
    }

    impl<'de> serde::Deserialize<'de> for NodeId {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            deserializer.deserialize_str(NodeIdVisitor)
        }
    }

    struct NodeIdVisitor;

    impl serde::de::Visitor<'_> for NodeIdVisitor {
        type Value = NodeId;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an OPC UA node ID")
        }

        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            v.parse()
                .map_err(|_| serde::de::Error::custom("invalid node ID"))
        }
    }

    #[cfg(test)]
    mod tests {
        use crate::ua;

        #[test]
        fn json_serialization() {
            let node_id: ua::NodeId =
                serde_json::from_str(r#""ns=0;i=2258""#).expect("should deserialize node ID");

            assert_eq!(
                serde_json::to_string(&node_id).expect("should serialize node ID"),
                r#""i=2258""#
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{panic, str};

    use crate::ua;

    #[test]
    fn string_representation() {
        // We explicitly derive `FromStr` and `ToString`. This is part of the public interface. This
        // is the reason why the explicit turbofish syntax is used below.
        //
        let node_id =
            <ua::NodeId as str::FromStr>::from_str("ns=0;i=2258").expect("should be valid node ID");

        assert_eq!(<ua::NodeId as ToString>::to_string(&node_id), "i=2258");

        // Usually, parsing is done via `parse()` however which is implemented for `FromStr` target.
        //
        let _node_id: ua::NodeId = "ns=0;i=2258".parse().expect("should be valid node ID");
    }

    #[test]
    fn null_node_ids() {
        assert!(ua::NodeId::null().is_null());
        assert!(ua::NodeId::ns0(0).is_null());
        assert!(ua::NodeId::string(0, "").is_null());
        assert!(ua::NodeId::byte_string(0, &[]).is_null());
        assert!(ua::NodeId::guid(0, ua::Guid::new(0, 0, 0, [0; 8])).is_null());

        // Identifiers that are not empty.
        assert!(!ua::NodeId::ns0(1).is_null());
        assert!(!ua::NodeId::string(0, "0").is_null());
        assert!(!ua::NodeId::byte_string(0, &[0]).is_null());
        assert!(!ua::NodeId::guid(0, ua::Guid::new(0, 0, 0, [0, 0, 0, 0, 0, 0, 0, 1])).is_null());

        // Node IDs outside of namespace 0 are never null.
        assert!(!ua::NodeId::numeric(1, 0).is_null());
        assert!(!ua::NodeId::string(1, "").is_null());
        assert!(!ua::NodeId::byte_string(1, &[]).is_null());
        assert!(!ua::NodeId::guid(1, ua::Guid::new(0, 0, 0, [0; 8])).is_null());
    }

    #[test]
    fn empty_byte_string() {
        const PAYLOAD: &[u8] = &[];
        let node_id = panic::catch_unwind(|| ua::NodeId::byte_string(1, PAYLOAD))
            .expect("byte string node ID should allow empty byte strings");

        let (ns, id) = node_id
            .as_byte_string()
            .expect("node ID should have byte string identifier");

        assert_eq!(ns, 1, "node ID namespace didn't match input");
        assert_eq!(
            id.as_bytes(),
            Some(PAYLOAD),
            "node ID byte string should be empty"
        );

        let round_trip: ua::NodeId = node_id
            .to_string()
            .parse()
            .expect("byte string node ID should round-trip");

        let (ns, id) = round_trip
            .as_byte_string()
            .expect("round-tripped node ID should have byte string identifier");

        assert_eq!(ns, 1, "namespace index should match initial");
        assert_eq!(
            id.as_bytes(),
            Some(PAYLOAD),
            "node ID byte string should be empty"
        );
    }

    #[test]
    fn byte_string_with_nul_bytes() {
        const PAYLOAD: &[u8] = &[
            1, 0, 0, 0, 166, 225, 42, 113, 138, 247, 51, 58, 186, 250, 45, 118, 134, 239, 96, 71,
            140, 247, 64,
        ];

        let node_id = panic::catch_unwind(|| ua::NodeId::byte_string(2, PAYLOAD))
            .expect("byte string node ID should allow NUL bytes");

        let (ns_index, identifier) = node_id
            .as_byte_string()
            .expect("node ID should have byte string identifier");

        assert_eq!(ns_index, 2);
        assert_eq!(identifier.as_bytes(), Some(PAYLOAD));

        let round_trip: ua::NodeId = node_id
            .to_string()
            .parse()
            .expect("byte string node ID should round-trip");

        let (ns_index, identifier) = round_trip
            .as_byte_string()
            .expect("round-tripped node ID should have byte string identifier");

        assert_eq!(ns_index, 2);
        assert_eq!(identifier.as_bytes(), Some(PAYLOAD));
    }
}
