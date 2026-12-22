//! Creating legends and changing their options (backlog 100; crate::legend).

use super::*;
use crate::legend::{options_of, LegendOptions, DEFAULT_SIZE, FEATURE};

impl Editor {
    /// Archi's palette "Legend" (`ArchimateDiagramModelFactory` with `LEGEND_MODEL_NAME`): a note
    /// named "Legend", text left, with the default options in the feature `legend`.
    pub(crate) fn cmd_create_legend(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32) -> Result<String, EditError> {
        self.container_view(parent)?;
        let feature = crate::xml::Node::new("feature")
            .with_attr("name", Some(FEATURE))
            .with_attr("value", Some(&LegendOptions::default().to_feature_string()));
        let object = DiagramObject {
            common: Common {
                id: self.ids.next_id(),
                name: Some("Legend".into()),
                extra_attrs: vec![("textAlignment".into(), "1".into())],
                extra_children: vec![feature],
                ..Default::default()
            },
            kind: "Note".into(),
            bounds: Some(Bounds { x, y, width: if width < 0 { DEFAULT_SIZE.0 } else { width }, height: if height < 0 { DEFAULT_SIZE.1 } else { height } }),
            ..Default::default()
        };
        let id = object.common.id.clone();
        self.commit("New Legend", vec![Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) }])?;
        Ok(id)
    }

    /// `LegendSection#doCommand`: the whole options string on every legend; a legend that already
    /// has these options is left out. The undo label names the option that changed, as in Archi.
    pub(crate) fn cmd_set_legend_options(&mut self, ids: &[String], options: LegendOptions) -> Result<(), EditError> {
        let at = self.indexed();
        let options = options.clamped();
        let mut label = None;
        let mut ops = Vec::new();
        for id in ids {
            let (_, o) = at.object(id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let now = options_of(o).ok_or_else(|| EditError::UnknownType { kind: format!("{FEATURE} on {}", o.kind) })?;
            if now != options {
                label.get_or_insert(now.change_label(&options));
                ops.push(Op::SetFeature { id: id.clone(), name: FEATURE.to_string(), value: Some(options.to_feature_string()) });
            }
        }
        self.commit(label.unwrap_or("Legend"), ops)
    }
}
