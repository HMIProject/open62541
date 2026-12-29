use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use open62541::{
    Attributes, DataSource, DataSourceReadContext, DataSourceResult, DataType as _, DataTypeNode,
    MethodCallback, MethodCallbackContext, MethodCallbackResult, MethodNode, Node, ObjectNode,
    Server, VariableNode, ua,
};
use open62541_sys::{
    UA_NS0ID_BASEDATATYPE, UA_NS0ID_BASEDATAVARIABLETYPE, UA_NS0ID_BASEOBJECTTYPE,
    UA_NS0ID_FOLDERTYPE, UA_NS0ID_HASCOMPONENT, UA_NS0ID_HASSUBTYPE, UA_NS0ID_OBJECTSFOLDER,
    UA_NS0ID_ORGANIZES, UA_NS0ID_SERVERTYPE, UA_NS0ID_STRING, UA_NS0ID_VIEWSFOLDER,
};

struct NoopDataSource;

impl DataSource for NoopDataSource {
    fn read(&mut self, _context: &mut DataSourceReadContext) -> DataSourceResult {
        Ok(())
    }
}

struct NoopMethodCallback;

impl MethodCallback for NoopMethodCallback {
    fn call(&mut self, _context: &mut MethodCallbackContext) -> MethodCallbackResult {
        Ok(())
    }
}

fn display_name(name: &str) -> ua::LocalizedText {
    ua::LocalizedText::new("en-US", name).expect("valid display name")
}

fn variable_node(name: &str) -> VariableNode {
    VariableNode {
        requested_new_node_id: Some(ua::NodeId::string(1, name)),
        parent_node_id: ua::NodeId::ns0(UA_NS0ID_OBJECTSFOLDER),
        reference_type_id: ua::NodeId::ns0(UA_NS0ID_ORGANIZES),
        browse_name: ua::QualifiedName::new(1, name),
        type_definition: ua::NodeId::ns0(UA_NS0ID_BASEDATAVARIABLETYPE),
        attributes: ua::VariableAttributes::default().with_display_name(&display_name(name)),
    }
}

fn argument(name: &str) -> ua::Argument {
    ua::Argument::init()
        .with_data_type(&ua::NodeId::ns0(UA_NS0ID_STRING))
        .with_name(&ua::String::new(name).expect("valid name"))
        .with_value_rank(-1)
}

/// Adds nodes with heap-allocated node IDs, browse names, and attributes.
///
/// Run this with address sanitizer to detect mistakes in the handling of ownership, i.e. leaked or
/// double-freed memory.
#[test]
fn add_and_delete_nodes() {
    let (server, _runner) = Server::new();

    // The second iteration verifies that nodes have been removed and may be added again.
    for _ in 0..2 {
        let node_ids = [
            server
                .add_node(
                    Node::new(
                        ua::NodeId::ns0(UA_NS0ID_OBJECTSFOLDER),
                        ua::NodeId::ns0(UA_NS0ID_ORGANIZES),
                        ua::QualifiedName::new(1, "generic.node"),
                        ua::ObjectAttributes::default()
                            .with_display_name(&display_name("generic.node")),
                    )
                    .with_requested_new_node_id(ua::NodeId::string(1, "generic.node")),
                )
                .expect("add node"),
            server
                .add_object_node(ObjectNode {
                    requested_new_node_id: Some(ua::NodeId::string(1, "object.node")),
                    parent_node_id: ua::NodeId::ns0(UA_NS0ID_OBJECTSFOLDER),
                    reference_type_id: ua::NodeId::ns0(UA_NS0ID_ORGANIZES),
                    browse_name: ua::QualifiedName::new(1, "object.node"),
                    type_definition: ua::NodeId::ns0(UA_NS0ID_FOLDERTYPE),
                    attributes: ua::ObjectAttributes::default(),
                })
                .expect("add object node"),
            server
                .add_variable_node(variable_node("variable.node"))
                .expect("add variable node"),
            server
                .add_data_source_variable_node(variable_node("data.source.node"), NoopDataSource)
                .expect("add data source variable node"),
            server
                .add_method_node(
                    MethodNode {
                        requested_new_node_id: Some(ua::NodeId::string(1, "method.node")),
                        parent_node_id: ua::NodeId::ns0(UA_NS0ID_OBJECTSFOLDER),
                        reference_type_id: ua::NodeId::ns0(UA_NS0ID_HASCOMPONENT),
                        browse_name: ua::QualifiedName::new(1, "method.node"),
                        attributes: ua::MethodAttributes::default()
                            .with_display_name(&display_name("method.node")),
                        input_arguments: ua::Array::from_slice(&[argument("input")]),
                        input_arguments_requested_new_node_id: Some(ua::NodeId::string(
                            1,
                            "method.node.input",
                        )),
                        output_arguments: ua::Array::from_slice(&[argument("output")]),
                        output_arguments_requested_new_node_id: Some(ua::NodeId::string(
                            1,
                            "method.node.output",
                        )),
                    },
                    NoopMethodCallback,
                )
                .expect("add method node")
                .0,
            server
                .add_data_type_node(DataTypeNode {
                    requested_new_node_id: Some(ua::NodeId::string(1, "data.type.node")),
                    parent_node_id: ua::NodeId::ns0(UA_NS0ID_STRING),
                    reference_type_id: ua::NodeId::ns0(UA_NS0ID_HASSUBTYPE),
                    browse_name: ua::QualifiedName::new(1, "data.type.node"),
                    attributes: ua::DataTypeAttributes::default()
                        .with_display_name(&display_name("data.type.node")),
                })
                .expect("add data type node"),
        ];

        // Adding a node with an existing node ID fails. This must not leak memory either.
        let error = server
            .add_variable_node(variable_node("variable.node"))
            .expect_err("node ID should exist");
        assert_eq!(error.status_code(), ua::StatusCode::BADNODEIDEXISTS);

        for node_id in &node_ids {
            server.delete_node(node_id).expect("delete node");
        }
    }
}

/// Adds nodes of all node classes with generic method.
#[test]
fn add_generic_nodes() {
    fn add_node<T: Attributes>(
        server: &Server,
        name: &str,
        parent_node_id: u32,
        reference_type_id: u32,
        attributes: T,
    ) {
        let node_class = attributes.node_class();
        let requested_node_id = ua::NodeId::string(1, name);
        let node_id = server
            .add_node(
                Node::new(
                    ua::NodeId::ns0(parent_node_id),
                    ua::NodeId::ns0(reference_type_id),
                    ua::QualifiedName::new(1, name),
                    attributes.with_display_name(&display_name(name)),
                )
                .with_requested_new_node_id(requested_node_id.clone()),
            )
            .unwrap_or_else(|error| panic!("add {name}: {error}"));
        assert_eq!(node_id, requested_node_id);

        let actual_node_class = server.read_attribute(&node_id, ua::AttributeId::NODECLASS_T);
        assert_eq!(actual_node_class.scalar_value(), Some(&node_class));
        let actual_display_name = server.read_attribute(&node_id, ua::AttributeId::DISPLAYNAME_T);
        assert_eq!(
            actual_display_name.scalar_value(),
            Some(&display_name(name))
        );
    }

    let (server, _runner) = Server::new();

    add_node(
        &server,
        "object",
        UA_NS0ID_OBJECTSFOLDER,
        UA_NS0ID_ORGANIZES,
        ua::ObjectAttributes::default(),
    );
    add_node(
        &server,
        "variable",
        UA_NS0ID_OBJECTSFOLDER,
        UA_NS0ID_ORGANIZES,
        ua::VariableAttributes::default(),
    );
    add_node(
        &server,
        "method",
        UA_NS0ID_OBJECTSFOLDER,
        UA_NS0ID_HASCOMPONENT,
        ua::MethodAttributes::default(),
    );
    add_node(
        &server,
        "object.type",
        UA_NS0ID_BASEOBJECTTYPE,
        UA_NS0ID_HASSUBTYPE,
        ua::ObjectTypeAttributes::default(),
    );
    add_node(
        &server,
        "variable.type",
        UA_NS0ID_BASEDATAVARIABLETYPE,
        UA_NS0ID_HASSUBTYPE,
        ua::VariableTypeAttributes::default(),
    );
    add_node(
        &server,
        "reference.type",
        UA_NS0ID_ORGANIZES,
        UA_NS0ID_HASSUBTYPE,
        ua::ReferenceTypeAttributes::default(),
    );
    add_node(
        &server,
        "data.type",
        UA_NS0ID_BASEDATATYPE,
        UA_NS0ID_HASSUBTYPE,
        ua::DataTypeAttributes::default(),
    );
    add_node(
        &server,
        "view",
        UA_NS0ID_VIEWSFOLDER,
        UA_NS0ID_ORGANIZES,
        ua::ViewAttributes::default(),
    );
}

/// Adds nodes while another thread tries to delete them.
///
/// Other threads must not be able to access nodes before they have been added completely. Otherwise
/// adding the node fails when it is deleted too early.
#[test]
fn add_nodes_atomically() {
    let (server, _runner) = Server::new();
    let node_id = ua::NodeId::string(1, "object.node");
    let done = AtomicBool::new(false);

    thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                // This fails when the node does not exist (yet).
                let _unused = server.delete_node(&node_id);
            }
        });

        let results = (0..200)
            .map(|_| {
                let result = server.add_object_node(ObjectNode {
                    requested_new_node_id: Some(node_id.clone()),
                    parent_node_id: ua::NodeId::ns0(UA_NS0ID_OBJECTSFOLDER),
                    reference_type_id: ua::NodeId::ns0(UA_NS0ID_ORGANIZES),
                    browse_name: ua::QualifiedName::new(1, "object.node"),
                    // Use type with mandatory children.
                    type_definition: ua::NodeId::ns0(UA_NS0ID_SERVERTYPE),
                    attributes: ua::ObjectAttributes::default(),
                });
                // Make sure that the node is deleted before the next iteration.
                let _unused = server.delete_node(&node_id);
                result
            })
            .collect::<Vec<_>>();

        // Stop other thread before checking the results to not block forever on failure.
        done.store(true, Ordering::Relaxed);

        for result in results {
            result.expect("add object node");
        }
    });
}
