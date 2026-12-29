mod method_attributes;
mod variable_attributes;

use crate::{DataType as _, ua};

crate::data_type!(NodeAttributes);

macro_rules! derived {
    ($( $name:ident ),* $(,)?) => {
        $(
            paste::paste! {
                $crate::data_type!([<$name Attributes>]);
            }

            impl $crate::Attributes for paste::paste!{[<$name Attributes>]} {
                fn node_class(&self) -> ua::NodeClass {
                    paste::paste! {
                        ua::NodeClass::[<$name:upper>]
                    }
                }

                fn with_display_name(mut self, display_name: &ua::LocalizedText) -> Self {
                    display_name.clone_into_raw(&mut self.0.displayName);
                    self.0.specifiedAttributes |= ua::SpecifiedAttributes::DISPLAYNAME.as_u32();
                    self
                }
            }

            impl Default for paste::paste!{[<$name Attributes>]} {
                fn default() -> Self {
                    paste::paste! {
                        Self::clone_raw(unsafe { &open62541_sys::[<UA_ $name Attributes_default>] })
                    }
                }
            }
        )*
    };
}

// This adds basic declarations and shared functionality.
// See sub-modules for type-specific implementations, e.g. `variable_attributes`.
derived!(
    Object,
    Variable,
    Method,
    ObjectType,
    VariableType,
    ReferenceType,
    DataType,
    View,
    // Generic, // Omitted for now because the `Default` impl above cannot be used here.
);
