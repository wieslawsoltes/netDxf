use netdxf::entities::{EntityObject, Line};
use netdxf::{DxfDocument, Vector3, XData, XDataRecord};
use netdxf_shadow::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Port connection point authored on a P&ID equipment, pipe, or signal entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessDiagramPort {
    pub id: String,
    pub kind: String,
    pub position: Vec3,
    pub direction: Vec3,
    pub nominal_size: Option<String>,
}

/// Directed connection reference resolved between matching authored ports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessDiagramReference {
    pub local_port: String,
    pub target_key: String,
    pub target_port: String,
}

/// Authored process-diagram metadata record attached as XData (`ProcessDiagramMetadata.cs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessDiagramRecord {
    pub domain: String,
    pub category: String,
    pub key: String,
    pub tag: String,
    pub symbol_id: Option<String>,
    pub properties: BTreeMap<String, String>,
    pub ports: Vec<ProcessDiagramPort>,
    pub references: Vec<ProcessDiagramReference>,
}

/// Attaches explicit demonstration P&ID network metadata onto a `DxfDocument`, matching
/// `netDxf.Shadow.Samples.ProcessDiagramMetadata`.
pub struct ProcessDiagramMetadata;

impl ProcessDiagramMetadata {
    pub const APP_ID: &'static str = "NETDXF_SHADOW_DOMAIN";

    /// Attaches authored equipment, pipe, and signal port records and resolves exact port-to-port
    /// connectivity references (within `1e-8` world tolerance).
    pub fn attach(
        document: &mut DxfDocument,
        pipes: &[Line],
        signals: &[Line],
    ) -> Vec<ProcessDiagramRecord> {
        let mut records: Vec<ProcessDiagramRecord> = Vec::new();

        for entity in document.entities.iter() {
            if let EntityObject::Insert(insert) = entity {
                let tag = insert
                    .attributes
                    .iter()
                    .find(|a| a.tag.eq_ignore_ascii_case("TAG"))
                    .map(|a| a.value.clone())
                    .unwrap_or_else(|| insert.block_name.clone());
                let (symbol_id, category) = match insert.block_name.as_str() {
                    "PID_StorageTank_ConicalRoof" => ("pid.tank.storage", "equipment"),
                    "PID_LiquidPump" => ("pid.pump.liquid", "equipment"),
                    "PID_ManualValve" => ("pid.valve.manual", "valve"),
                    "PID_CheckValve" => ("pid.valve.check", "valve"),
                    _ => ("pid.instrument.pce", "instrument"),
                };
                let mut properties = BTreeMap::new();
                for attr in &insert.attributes {
                    properties.insert(attr.tag.clone(), attr.value.clone());
                }
                properties.insert("service".into(), "Water".into());
                properties.insert("spec".into(), "CS".into());
                let pos = to_vec3(insert.position);
                let ports = vec![
                    ProcessDiagramPort {
                        id: "inlet".into(),
                        kind: "process".into(),
                        position: pos,
                        direction: -Vec3::UNIT_X,
                        nominal_size: Some(if tag == "V-104" { "25" } else { "50" }.into()),
                    },
                    ProcessDiagramPort {
                        id: "outlet".into(),
                        kind: "process".into(),
                        position: pos,
                        direction: Vec3::UNIT_X,
                        nominal_size: Some(if tag == "P-101" { "40" } else { "50" }.into()),
                    },
                ];
                records.push(ProcessDiagramRecord {
                    domain: "pid".into(),
                    category: category.into(),
                    key: format!("pid.sample.{tag}"),
                    tag,
                    symbol_id: Some(symbol_id.into()),
                    properties,
                    ports,
                    references: Vec::new(),
                });
            }
        }

        for (index, line) in pipes.iter().enumerate() {
            let group = if index < 2 {
                "SUPPLY"
            } else if index < 4 {
                "P-101-SUCTION"
            } else if index < 7 {
                "P-101-DISCHARGE"
            } else if index < 9 {
                "VENT"
            } else {
                "DRAIN"
            };
            let size = if index < 4 {
                "50"
            } else if index < 7 {
                "40"
            } else {
                "25"
            };
            let mut ports = endpoints(line, "process", Some(size));
            if index == 4 {
                ports.push(ProcessDiagramPort {
                    id: "pressure".into(),
                    kind: "signal".into(),
                    position: Vec3::xy(216.0, 120.0),
                    direction: Vec3::UNIT_Y,
                    nominal_size: None,
                });
            }
            if index == 6 {
                ports.push(ProcessDiagramPort {
                    id: "flow".into(),
                    kind: "signal".into(),
                    position: Vec3::xy(318.0, 120.0),
                    direction: Vec3::UNIT_Y,
                    nominal_size: None,
                });
            }
            let mut properties = BTreeMap::new();
            properties.insert("route".into(), group.into());
            properties.insert("nominalSize".into(), size.into());
            properties.insert("service".into(), "Water".into());
            properties.insert("spec".into(), "CS".into());
            properties.insert("flow".into(), "forward".into());
            if matches!(index, 0 | 6 | 8 | 11) {
                properties.insert(
                    "openPorts".into(),
                    if index == 0 { "start" } else { "end" }.into(),
                );
            }
            records.push(ProcessDiagramRecord {
                domain: "pid".into(),
                category: "pipe".into(),
                key: format!("pid.sample.pipe.{index}"),
                tag: group.into(),
                symbol_id: None,
                properties,
                ports,
                references: Vec::new(),
            });
        }

        for (index, line) in signals.iter().enumerate() {
            let tag = if index < 2 {
                "LI-101-SIGNAL"
            } else if index == 2 {
                "PI-102-SIGNAL"
            } else {
                "FI-103-SIGNAL"
            };
            let mut properties = BTreeMap::new();
            properties.insert("route".into(), tag.into());
            records.push(ProcessDiagramRecord {
                domain: "pid".into(),
                category: "signal".into(),
                key: format!("pid.sample.signal.{index}"),
                tag: tag.into(),
                symbol_id: None,
                properties,
                ports: endpoints(line, "signal", None),
                references: Vec::new(),
            });
        }

        // Resolve exact port-to-port connectivity across authored records
        let snapshot = records.clone();
        for rec in &mut records {
            let mut refs = Vec::new();
            for port in &rec.ports {
                for other in &snapshot {
                    if other.key == rec.key {
                        continue;
                    }
                    for target in &other.ports {
                        if target.kind == port.kind
                            && Vec3::distance(target.position, port.position) < 1e-8
                        {
                            refs.push(ProcessDiagramReference {
                                local_port: port.id.clone(),
                                target_key: other.key.clone(),
                                target_port: target.id.clone(),
                            });
                        }
                    }
                }
            }
            rec.references = refs;
        }

        // Register APPID and persist summary record XData on the document root for lossless DXF inspection
        if !document.application_registries.contains(Self::APP_ID) {
            if let Ok(app_reg) = netdxf::tables::ApplicationRegistry::new(Self::APP_ID) {
                document.application_registries.add(app_reg);
            }
        }
        if let Ok(json) = serde_json::to_string(&records) {
            let mut xdata = XData::new(Self::APP_ID);
            for chunk in json.as_bytes().chunks(240) {
                xdata
                    .x_data_record
                    .push(XDataRecord::string(String::from_utf8_lossy(chunk).into_owned()));
            }
            document.object.add_xdata(xdata);
        }

        records
    }
}

fn endpoints(line: &Line, kind: &str, size: Option<&str>) -> Vec<ProcessDiagramPort> {
    let start = to_vec3(line.start_point);
    let end = to_vec3(line.end_point);
    let delta = (end - start).normalized();
    vec![
        ProcessDiagramPort {
            id: "start".into(),
            kind: kind.into(),
            position: start,
            direction: -delta,
            nominal_size: size.map(str::to_string),
        },
        ProcessDiagramPort {
            id: "end".into(),
            kind: kind.into(),
            position: end,
            direction: delta,
            nominal_size: size.map(str::to_string),
        },
    ]
}

fn to_vec3(v: Vector3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}
