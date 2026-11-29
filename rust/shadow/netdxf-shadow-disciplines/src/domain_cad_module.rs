#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::ShadowSnapshot;
#[allow(unused_imports)]
use netdxf_shadow_modules::{CadModuleAnalysis, CadModuleAnalysisOptions, CadModuleCatalog, CadModuleDescriptor, ICadModule};

#[derive(Debug, Clone)]
pub struct DomainCadModule {
    pub descriptor: CadModuleDescriptor,
    pub catalog: CadModuleCatalog,
}

impl ICadModule for DomainCadModule {
    fn descriptor(&self) -> CadModuleDescriptor {
        self.descriptor.clone()
    }

    fn catalog(&self) -> CadModuleCatalog {
        self.catalog.clone()
    }

    fn analyze(
        &self,
        snapshot: &ShadowSnapshot,
        options: &CadModuleAnalysisOptions,
    ) -> CadModuleAnalysis {
        let mut records = Vec::new();
        let mut objects_visited = 0usize;
        let mut issues = Vec::new();
        let limit = if options.maximum_objects > 0 {
            options.maximum_objects
        } else {
            usize::MAX
        };
        for obj in snapshot.objects.values().take(limit) {
            objects_visited += 1;
            let r = snapshot.read(obj.id.clone());
            if r.field("Domain").text().eq_ignore_ascii_case(&self.descriptor.id)
                || r.field("Module").text().eq_ignore_ascii_case(&self.descriptor.id)
            {
                let tag = r.field("Tag").text().to_string();
                let symbol_id = r.field("SymbolId").text().to_string();
                let class = r.field("Class").text().to_string();
                if tag.trim().is_empty() {
                    issues.push(netdxf_shadow_modules::CadModuleIssue {
                        code: "domain.missing-tag".into(),
                        severity: netdxf_shadow::DiagnosticSeverity::Warning,
                        entity: Some(obj.id.clone()),
                        message: format!(
                            "Entity {} in module '{}' has an empty tag.",
                            obj.id.as_str(),
                            self.descriptor.id
                        ),
                    });
                }
                records.push(netdxf_shadow_modules::CadModuleRecord {
                    entity: obj.id.clone(),
                    module_id: self.descriptor.id.clone(),
                    symbol_id,
                    class,
                    tag,
                    ..Default::default()
                });
            }
        }
        CadModuleAnalysis {
            document_id: snapshot.document_id.clone(),
            revision: snapshot.revision,
            module_id: self.descriptor.id.clone(),
            complete: snapshot.objects.len() <= limit,
            objects_visited,
            records,
            issues,
            ..Default::default()
        }
    }
}

impl DomainCadModule {
    pub fn plan(&self, snapshot: &ShadowSnapshot) -> Option<String> {
        let analysis = self.analyze(snapshot, &CadModuleAnalysisOptions::default());
        Some(format!(
            "module={} records={} issues={}",
            self.descriptor.id,
            analysis.records.len(),
            analysis.issues.len()
        ))
    }
}

#[derive(Debug, Clone, Default)]
pub struct DomainValidation {
    pub issues: Vec<String>,
    pub records: usize,
    pub truncated: bool,
}

impl DomainValidation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, issue: impl Into<String>) {
        self.issues.push(issue.into());
    }

    pub fn require(&mut self, condition: bool, message: impl Into<String>) -> bool {
        if !condition {
            self.issues.push(message.into());
        }
        condition
    }

    pub fn positive(&mut self, value: f64, name: &str) -> bool {
        if value.is_finite() && value > 0.0 {
            true
        } else {
            self.issues
                .push(format!("{name} must be positive and finite."));
            false
        }
    }

    pub fn value(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn consistent_routes(&mut self, routes: &[(&str, &str)]) -> bool {
        let mut ok = true;
        for (from, to) in routes {
            if from.trim().is_empty() || to.trim().is_empty() || from == to {
                self.issues
                    .push(format!("Inconsistent route '{from}' -> '{to}'."));
                ok = false;
            }
        }
        ok
    }

    pub fn validate_non_empty_tag(tag: &str) -> Result<(), String> {
        if tag.trim().is_empty() {
            Err("Domain tag cannot be empty.".into())
        } else {
            Ok(())
        }
    }
}

