//! Original-content loaders shared by real-simulation unit tests.
use super::*;

pub(super) fn original_stage(source: &str) -> Track {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let mut models = std::collections::BTreeMap::new();
    Track::parse_stage(source, |id| {
        let model = models.entry(id).or_insert_with(|| {
            let name = crate::catalog::OBJECT_NAMES[id - 10];
            let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
            Arc::new(crate::model::Model::parse_object(&source).unwrap())
        });
        Ok(model.clone())
    })
    .unwrap()
}
