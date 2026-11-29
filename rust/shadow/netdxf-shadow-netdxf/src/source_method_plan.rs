use netdxf::entities::Insert;
use netdxf::tables::TextStyle;
use netdxf::DxfDocument;

/// Plans structural mutating method calls against `netdxf` source objects
/// (`SourceMethodPlan.cs`, `SourceMethodPlan.Attributes.cs`, `SourceMethodPlan.TextStyle.cs`).
#[derive(Debug, Clone, PartialEq)]
pub enum SourceMethodCall {
    SyncInsertAttributes { insert_handle: String },
    RenameTextStyleFont { style_name: String, font_file: String },
    RenameLayer { old_name: String, new_name: String },
}

pub struct SourceMethodPlan {
    pub calls: Vec<SourceMethodCall>,
}

impl Default for SourceMethodPlan {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceMethodPlan {
    pub fn new() -> Self {
        Self { calls: Vec::new() }
    }

    pub fn push(&mut self, call: SourceMethodCall) {
        self.calls.push(call);
    }

    /// Executes all planned source mutations against `doc`, returning the count of applied calls.
    pub fn execute(&self, doc: &mut DxfDocument) -> usize {
        let mut applied = 0usize;
        for call in &self.calls {
            match call {
                SourceMethodCall::SyncInsertAttributes { insert_handle } => {
                    let target_idx = doc.entities.iter().position(|e| {
                        e.common().object.handle.as_deref() == Some(insert_handle.as_str())
                    });
                    if let Some(idx) = target_idx {
                        let cloned_ins: Option<Insert> = match doc.entities.iter().nth(idx) {
                            Some(netdxf::entities::EntityObject::Insert(ins)) => {
                                Some((**ins).clone())
                            }
                            _ => None,
                        };
                        if let Some(mut ins) = cloned_ins {
                            crate::SourceImplicitInsertPlan::materialize(doc, &mut ins);
                            if let Some(netdxf::entities::EntityObject::Insert(slot)) =
                                doc.entities.iter_mut().nth(idx)
                            {
                                **slot = ins;
                                applied += 1;
                            }
                        }
                    }
                }
                SourceMethodCall::RenameTextStyleFont {
                    style_name,
                    font_file,
                } => {
                    if let Some(ts) = doc.text_styles.get_mut(style_name) {
                        ts.font_file = font_file.clone();
                        applied += 1;
                    } else if let Ok(mut ts) = TextStyle::new(style_name, font_file) {
                        ts.font_file = font_file.clone();
                        doc.text_styles.add(ts);
                        applied += 1;
                    }
                }
                SourceMethodCall::RenameLayer { old_name, new_name } => {
                    if doc.rename_layer(old_name, new_name).is_ok() {
                        applied += 1;
                    }
                }
            }
        }
        applied
    }
}
