use crate::ShadowMcpContext;
use netdxf_shadow::{ObjectId, ShadowValue};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

/// Graph-traversal MCP tools (`ShadowMcpTools.Graph.cs`).
pub struct ShadowMcpToolsGraph;

impl ShadowMcpToolsGraph {
    /// Collects outgoing `Reference` targets directly from `object_id`.
    pub fn outgoing_references(ctx: &ShadowMcpContext, id: &ObjectId) -> Vec<ObjectId> {
        let Some(obj) = ctx.snapshot.objects.get(id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for val in obj.properties.values() {
            collect_refs(val, &mut out);
        }
        out
    }

    /// Computes the k-hop neighborhood around `object_id` (both outgoing and incoming references).
    pub fn neighborhood(ctx: &ShadowMcpContext, root: &ObjectId, max_depth: usize) -> Value {
        let mut visited: BTreeSet<ObjectId> = BTreeSet::new();
        let mut edges: Vec<Value> = Vec::new();
        let mut queue: VecDeque<(ObjectId, usize)> = VecDeque::new();
        if ctx.snapshot.objects.contains_key(root) {
            visited.insert(root.clone());
            queue.push_back((root.clone(), 0));
        }

        // Precompute incoming adjacency for bidirectional walk
        let mut incoming: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        for oid in ctx.snapshot.objects.keys() {
            for target in Self::outgoing_references(ctx, oid) {
                incoming.entry(target).or_default().push(oid.clone());
            }
        }

        while let Some((cur, depth)) = queue.pop_front() {
            if depth >= max_depth {
                continue;
            }
            for target in Self::outgoing_references(ctx, &cur) {
                edges.push(json!({ "from": cur.as_str(), "to": target.as_str() }));
                if ctx.snapshot.objects.contains_key(&target) && visited.insert(target.clone()) {
                    queue.push_back((target, depth + 1));
                }
            }
            if let Some(in_list) = incoming.get(&cur) {
                for src in in_list {
                    edges.push(json!({ "from": src.as_str(), "to": cur.as_str() }));
                    if visited.insert(src.clone()) {
                        queue.push_back((src.clone(), depth + 1));
                    }
                }
            }
        }

        let nodes: Vec<&str> = visited.iter().map(ObjectId::as_str).collect();
        json!({
            "root": root.as_str(),
            "depth": max_depth,
            "nodeCount": nodes.len(),
            "nodes": nodes,
            "edges": edges,
        })
    }

    /// Finds the shortest directed reference path from `from` to `to`.
    pub fn shortest_path(ctx: &ShadowMcpContext, from: &ObjectId, to: &ObjectId) -> Value {
        if from == to {
            return json!({ "found": true, "path": [from.as_str()] });
        }
        let mut parent: HashMap<ObjectId, ObjectId> = HashMap::new();
        let mut seen: HashSet<ObjectId> = HashSet::new();
        let mut queue: VecDeque<ObjectId> = VecDeque::new();
        seen.insert(from.clone());
        queue.push_back(from.clone());

        while let Some(cur) = queue.pop_front() {
            for next in Self::outgoing_references(ctx, &cur) {
                if !seen.insert(next.clone()) {
                    continue;
                }
                parent.insert(next.clone(), cur.clone());
                if &next == to {
                    let mut path = vec![to.as_str().to_string()];
                    let mut back = to.clone();
                    while let Some(p) = parent.get(&back) {
                        path.push(p.as_str().to_string());
                        if p == from {
                            break;
                        }
                        back = p.clone();
                    }
                    path.reverse();
                    return json!({ "found": true, "path": path });
                }
                queue.push_back(next);
            }
        }
        json!({ "found": false, "path": [] })
    }

    /// Finds objects in the snapshot with zero incoming references (excluding the root object).
    pub fn orphans(ctx: &ShadowMcpContext) -> Value {
        let mut referenced: HashSet<ObjectId> = HashSet::new();
        for oid in ctx.snapshot.objects.keys() {
            for target in Self::outgoing_references(ctx, oid) {
                referenced.insert(target);
            }
        }
        let orphans: Vec<&str> = ctx
            .snapshot
            .objects
            .keys()
            .filter(|id| **id != ctx.snapshot.root && !referenced.contains(*id))
            .map(ObjectId::as_str)
            .collect();
        json!({ "count": orphans.len(), "orphans": orphans })
    }
}

fn collect_refs(val: &ShadowValue, out: &mut Vec<ObjectId>) {
    match val {
        ShadowValue::Reference(r) => out.push(r.id.clone()),
        ShadowValue::Sequence(seq) => {
            for item in &seq.items {
                collect_refs(item, out);
            }
        }
        ShadowValue::Structure(st) => {
            for v in st.fields.values() {
                collect_refs(v, out);
            }
        }
        _ => {}
    }
}
