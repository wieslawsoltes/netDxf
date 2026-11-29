use netdxf::blocks::Block;
use netdxf::entities::{Attribute, Insert};
use netdxf::DxfDocument;

/// Plans implicit block lookup and default attribute materialization when synchronizing an `Insert`
/// (`SourceImplicitInsertPlan.cs`).
pub struct SourceImplicitInsertPlan;

impl SourceImplicitInsertPlan {
    /// Ensures `insert.block_name` exists in `doc.blocks` (creating an empty block if missing)
    /// and materializes any missing `Attribute` instances from the block's `attribute_definitions`.
    pub fn materialize(doc: &mut DxfDocument, insert: &mut Insert) -> usize {
        if !doc.blocks.contains(&insert.block_name) {
            if let Ok(blk) = Block::new(&insert.block_name) {
                doc.blocks.add(blk);
            }
        }
        let Some(block) = doc.blocks.get(&insert.block_name) else {
            return 0;
        };
        let mut added = 0usize;
        for def in block.attribute_definitions.values() {
            let exists = insert
                .attributes
                .iter()
                .any(|a| a.tag.eq_ignore_ascii_case(&def.tag));
            if !exists {
                let mut attr = Attribute::from_definition(def);
                attr.position = insert.position + def.position;
                insert.attributes.push(attr);
                added += 1;
            }
        }
        added
    }
}
