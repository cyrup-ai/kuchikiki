use std::borrow::Cow;
use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{self, Attribute, QualName};

use crate::attributes;
use crate::tree::NodeRef;

/// Options for the HTML parser.
#[derive(Default)]
pub struct ParseOpts {
    /// Options for the HTML tokenizer.
    pub tokenizer: html5ever::tokenizer::TokenizerOpts,

    /// Options for the HTML tree builder.
    pub tree_builder: html5ever::tree_builder::TreeBuilderOpts,

    /// A callback for HTML parse errors (which are never fatal).
    pub on_parse_error: Option<Box<dyn FnMut(Cow<'static, str>)>>,
}

/// Parse an HTML document with html5ever and the default configuration.
pub fn parse_html() -> html5ever::Parser<Sink> {
    parse_html_with_options(ParseOpts::default())
}

/// Parse an HTML document with html5ever with custom configuration.
pub fn parse_html_with_options(opts: ParseOpts) -> html5ever::Parser<Sink> {
    let sink = Sink {
        document_node: RefCell::new(NodeRef::new_document()),
        on_parse_error: RefCell::new(opts.on_parse_error),
    };
    let html5opts = html5ever::ParseOpts {
        tokenizer: opts.tokenizer,
        tree_builder: opts.tree_builder,
    };
    html5ever::parse_document(sink, html5opts)
}

/// Parse an HTML fragment with html5ever and the default configuration.
pub fn parse_fragment(ctx_name: QualName, ctx_attr: Vec<Attribute>) -> html5ever::Parser<Sink> {
    parse_fragment_with_options(ParseOpts::default(), ctx_name, ctx_attr)
}

/// Parse an HTML fragment with html5ever with custom configuration.
pub fn parse_fragment_with_options(
    opts: ParseOpts,
    ctx_name: QualName,
    ctx_attr: Vec<Attribute>,
) -> html5ever::Parser<Sink> {
    let sink = Sink {
        document_node: RefCell::new(NodeRef::new_document()),
        on_parse_error: RefCell::new(opts.on_parse_error),
    };
    let html5opts = html5ever::ParseOpts {
        tokenizer: opts.tokenizer,
        tree_builder: opts.tree_builder,
    };
    html5ever::parse_fragment(sink, html5opts, ctx_name, ctx_attr, false)
}

/// The `TreeSink` implementation.
pub struct Sink {
    document_node: RefCell<NodeRef>,
    on_parse_error: RefCell<Option<Box<dyn FnMut(Cow<'static, str>)>>>,
}

impl TreeSink for Sink {
    type Handle = NodeRef;
    type Output = NodeRef;
    type ElemName<'a> = &'a QualName;

    fn elem_name<'a>(&'a self, target: &'a Self::Handle) -> Self::ElemName<'a> {
        &target.as_element().expect("not an element").name
    }

    fn finish(self) -> Self::Output {
        self.document_node.into_inner()
    }

    fn parse_error(&self, msg: Cow<'static, str>) {
        if let Some(ref mut on_parse_error) = *self.on_parse_error.borrow_mut() {
            on_parse_error(msg)
        }
    }

    fn get_document(&self) -> Self::Handle {
        self.document_node.borrow().clone()
    }

    fn get_template_contents(&self, target: &Self::Handle) -> Self::Handle {
        target
            .as_element()
            .expect("not an element")
            .template_contents
            .clone()
            .expect("no template contents")
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<Attribute>,
        _flags: ElementFlags,
    ) -> Self::Handle {
        // NOTE: The `tree_builder.scripting_enabled` option is not handled here.
        // We don't know if the script is enabled or not, so we can't set the
        // `scripting_enabled` flag on the element. This is a limitation of the
        // current implementation.
        NodeRef::new_element(
            name,
            attrs.into_iter().map(|Attribute { name, value }| {
                (
                    attributes::ExpandedName {
                        ns: name.ns.clone(),
                        local: name.local.clone(),
                    },
                    attributes::Attribute {
                        prefix: name.prefix.clone(),
                        value: value.to_string(),
                    },
                )
            }),
        )
    }

    fn create_comment(&self, text: StrTendril) -> Self::Handle {
        NodeRef::new_comment(text)
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Self::Handle {
        // PI nodes are not supported in this implementation.
        // We create a comment node instead, which is how browsers handle it.
        self.create_comment("<?...?>".into())
    }

    fn append(&self, parent: &Self::Handle, child: NodeOrText<Self::Handle>) {
        match child {
            NodeOrText::AppendNode(node) => parent.append(node),
            NodeOrText::AppendText(text) => {
                if let Some(last_child) = parent.last_child() {
                    if let Some(text_node) = last_child.as_text() {
                        text_node.borrow_mut().push_str(&text);
                        return;
                    }
                }
                parent.append(NodeRef::new_text(text))
            }
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        public_id: StrTendril,
        system_id: StrTendril,
    ) {
        self.document_node
            .borrow()
            .append(NodeRef::new_doctype(name, public_id, system_id))
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn add_attrs_if_missing(&self, target: &Self::Handle, attrs: Vec<Attribute>) {
        let element = target.as_element().expect("not an element");
        let mut attributes = element.attributes.borrow_mut();

        for Attribute { name, value } in attrs {
            attributes
                .map
                .entry(attributes::ExpandedName {
                    ns: name.ns.clone(),
                    local: name.local.clone(),
                })
                .or_insert_with(|| attributes::Attribute {
                    prefix: name.prefix.clone(),
                    value: value.to_string(),
                });
        }
    }

    fn remove_from_parent(&self, target: &Self::Handle) {
        target.detach()
    }

    fn reparent_children(&self, node: &Self::Handle, new_parent: &Self::Handle) {
        for child in node.children() {
            new_parent.append(child)
        }
    }

    fn mark_script_already_started(&self, _node: &Self::Handle) {}

    fn append_based_on_parent_node(
        &self,
        element: &Self::Handle,
        prev_element: &Self::Handle,
        child: NodeOrText<Self::Handle>,
    ) {
        if element.parent().is_some() {
            self.append_before_sibling(element, child)
        } else {
            self.append(prev_element, child)
        }
    }

    fn same_node(&self, x: &Self::Handle, y: &Self::Handle) -> bool {
        x == y
    }

    fn append_before_sibling(&self, sibling: &Self::Handle, new_node: NodeOrText<Self::Handle>) {
        let new_node_handle = match new_node {
            NodeOrText::AppendNode(node) => node,
            NodeOrText::AppendText(text) => {
                // Same as `append`
                if let Some(previous_sibling) = sibling.previous_sibling() {
                    if let Some(text_node) = previous_sibling.as_text() {
                        text_node.borrow_mut().push_str(&text);
                        return;
                    }
                }
                NodeRef::new_text(text)
            }
        };
        sibling.insert_before(new_node_handle);
    }
}
