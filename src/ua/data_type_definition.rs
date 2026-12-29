use open62541_sys::{UA_NS0ID_ENUMDEFINITION, UA_NS0ID_STRUCTUREDEFINITION};

use crate::{DataTypeExt, Error, Result, ua};

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum DataTypeDefinition {
    Structure(ua::StructureDefinition),
    Enum(ua::EnumDefinition),
}

impl DataTypeDefinition {
    pub(crate) fn from_abstract(value: ua::Variant) -> Result<Self> {
        let Some(type_id) = value.type_id() else {
            return Err(Error::Internal("require type ID for data type definition"));
        };

        // The type ID is the same for scalars and arrays. We must not expect to find a scalar here
        // because the value may have been received from a remote server.
        if *type_id == ua::NodeId::ns0(UA_NS0ID_STRUCTUREDEFINITION) {
            value
                .into_scalar()
                .map(Self::Structure)
                .ok_or(Error::Internal("structure definition should be scalar"))
        } else if *type_id == ua::NodeId::ns0(UA_NS0ID_ENUMDEFINITION) {
            value
                .into_scalar()
                .map(Self::Enum)
                .ok_or(Error::Internal("enum definition should be scalar"))
        } else {
            Err(Error::Internal("unsupported data type definition"))
        }
    }

    #[must_use]
    pub(crate) fn into_abstract(self) -> ua::Variant {
        match self {
            Self::Structure(value) => ua::Variant::scalar(value),
            Self::Enum(value) => ua::Variant::scalar(value),
        }
    }
}

impl DataTypeExt for DataTypeDefinition {
    type Inner = ua::Variant;

    fn from_inner(value: Self::Inner) -> Result<Self> {
        Self::from_abstract(value)
    }

    fn into_inner(self) -> Self::Inner {
        self.into_abstract()
    }
}

#[cfg(test)]
mod tests {
    use crate::{DataType, DataTypeExt as _, ua};

    use super::DataTypeDefinition;

    #[test]
    fn scalar_values() {
        let value = ua::Variant::scalar(ua::StructureDefinition::init());
        assert!(matches!(
            DataTypeDefinition::from_inner(value),
            Ok(DataTypeDefinition::Structure(_))
        ));

        let value = ua::Variant::scalar(ua::EnumDefinition::init());
        assert!(matches!(
            DataTypeDefinition::from_inner(value),
            Ok(DataTypeDefinition::Enum(_))
        ));
    }

    #[test]
    fn array_values() {
        fn assert_error<T: DataType>() {
            for len in 0..3 {
                let value = ua::Variant::array(ua::Array::from_slice(&vec![T::init(); len]));
                let _error = DataTypeDefinition::from_inner(value).expect_err("should be rejected");
            }
        }

        assert_error::<ua::StructureDefinition>();
        assert_error::<ua::EnumDefinition>();
    }
}
