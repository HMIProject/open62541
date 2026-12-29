use std::ptr;

use open62541_sys::{
    UA_Server_addDataTypeNode, UA_Server_addMethodNode, UA_Server_addObjectNode,
    UA_Server_addObjectTypeNode, UA_Server_addReferenceTypeNode, UA_Server_addVariableNode,
    UA_Server_addVariableTypeNode, UA_Server_addViewNode,
};

use crate::{
    DataType, Server,
    server::{Node, NodeContext},
    ua,
};

/// Node attributes that can be used to add nodes.
///
/// This selects the function to call in [`Server::add_node()`] by the type of the attributes. It
/// also seals the public trait [`Attributes`](crate::Attributes): this trait cannot be named, and
/// thus not be implemented, outside of this crate.
pub trait AddNode: DataType {
    /// Adds node to address space.
    ///
    /// The value in `out_new_node_id` is overwritten without releasing any held data first. It must
    /// not own any memory, otherwise that memory is leaked.
    fn add_node(
        server: &Server,
        node: Node<Self>,
        out_new_node_id: &mut ua::NodeId,
    ) -> ua::StatusCode;
}

// Call the function that matches the type of the attributes. We must not add the node with
// `UA_Server_addNode_begin()` and `UA_Server_addNode_finish()` because the server is not locked in
// between: this would expose the unfinished node to clients and other threads.
macro_rules! add_node_impl {
    ($(
        $attributes:ident => $function:ident($( $type_definition:ident )?)
            $( + ($( $argument:expr ),*) )?
    ),* $(,)?) => {
        $(
            impl AddNode for ua::$attributes {
                fn add_node(
                    server: &Server,
                    mut node: Node<Self>,
                    out_new_node_id: &mut ua::NodeId,
                ) -> ua::StatusCode {
                    let context = node.context.take();
                    let requested_new_node_id =
                        node.requested_new_node_id.take().unwrap_or(ua::NodeId::null());

                    ua::StatusCode::new(unsafe {
                        $function(
                            // SAFETY: Cast to `mut` pointer, function is marked `UA_THREADSAFE`.
                            server.as_mut_ptr(),
                            // SAFETY: The function expects arguments passed by value but does not
                            // take ownership. It creates copies of all data that is stored in the
                            // node.
                            DataType::to_raw_copy(&requested_new_node_id),
                            DataType::to_raw_copy(&node.parent_node_id),
                            DataType::to_raw_copy(&node.reference_type_id),
                            DataType::to_raw_copy(&node.browse_name),
                            $( DataType::to_raw_copy(&node.$type_definition), )?
                            DataType::to_raw_copy(&node.attributes),
                            $( $( $argument, )* )?
                            context.map_or(ptr::null_mut(), NodeContext::leak),
                            out_new_node_id.as_mut_ptr(),
                        )
                    })
                }
            }
        )*
    };
}

add_node_impl!(
    ObjectAttributes => UA_Server_addObjectNode(type_definition),
    VariableAttributes => UA_Server_addVariableNode(type_definition),
    VariableTypeAttributes => UA_Server_addVariableTypeNode(type_definition),
    ObjectTypeAttributes => UA_Server_addObjectTypeNode(),
    ReferenceTypeAttributes => UA_Server_addReferenceTypeNode(),
    DataTypeAttributes => UA_Server_addDataTypeNode(),
    ViewAttributes => UA_Server_addViewNode(),
    // Add method nodes without callback and without input and output arguments.
    MethodAttributes => UA_Server_addMethodNode() + (None, 0, ptr::null(), 0, ptr::null()),
);
